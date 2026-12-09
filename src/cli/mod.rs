//! Command-line interface: argument parsing, mode dispatch and exit codes.
//!
//! Exit codes: 0 healthy/OK, 2 at least one warning, 3 at least one critical,
//! 1 usage or runtime error.

pub mod output;

use crate::config::{self, Config};
use crate::device::{detect_devices, DetectOptions, DeviceInfo};
use crate::health;
use crate::history::{History, Sample, StoredDevice};
use crate::smart::{SmartReader, SystemRunner};
use crate::util::{format_timestamp, now_unix};
use clap::{Parser, Subcommand};
use output::{
    emit, emit_line, render_comparison, render_detail, render_health, render_history_samples,
    render_list, render_stored_alerts, render_temperatures, DeviceView, JsonDevice, JsonEnvelope,
    Painter,
};
use serde::Serialize;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::thread::sleep;
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(
    name = "diskscope",
    version,
    about = "Terminal-first Linux disk health monitor (SMART, history, alerts)",
    long_about = "DiskScope inspects disk health through SMART (smartmontools / nvme-cli), \
                  keeps a local SQLite history and raises contextual alerts. It never writes \
                  to disks and never elevates privileges by itself."
)]
pub struct Cli {
    /// Emit machine-readable JSON.
    #[arg(long, global = true)]
    pub json: bool,
    /// Configuration file (default: XDG config path).
    #[arg(long, global = true, value_name = "FILE")]
    pub config: Option<PathBuf>,
    /// Disable ANSI colors.
    #[arg(long, global = true)]
    pub no_color: bool,
    /// Fast hardware inventory without SMART access.
    #[arg(long)]
    pub list: bool,
    /// Inspect a single device (/dev/sda, sda or serial number).
    #[arg(long, value_name = "DEVICE")]
    pub device: Option<String>,
    /// Include the complete SMART attribute table (with --device/--all).
    #[arg(long)]
    pub smart: bool,
    /// Inspect every device with full SMART data.
    #[arg(long)]
    pub all: bool,
    /// Show temperatures only.
    #[arg(long)]
    pub temperature: bool,
    /// Show health summary only.
    #[arg(long)]
    pub health: bool,
    /// Refresh continuously (default interval from config, or SECONDS).
    #[arg(long, value_name = "SECONDS", num_args = 0..=1, default_missing_value = "0")]
    pub watch: Option<u64>,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Clone, Subcommand)]
pub enum Command {
    /// Show recorded history (all devices, or one device).
    History {
        #[arg(long, value_name = "DEVICE")]
        device: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        /// Compare the two most recent samples.
        #[arg(long)]
        compare: bool,
    },
    /// Show recorded alerts.
    Alerts {
        #[arg(long, value_name = "DEVICE")]
        device: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Inspect, print or initialize the configuration.
    Config {
        /// Create the configuration file with defaults.
        #[arg(long)]
        init: bool,
        /// Print effective configuration as TOML.
        #[arg(long)]
        show: bool,
        /// Print the configuration file path.
        #[arg(long)]
        path: bool,
        /// Overwrite an existing file with --init.
        #[arg(long)]
        force: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Mode {
    Tui,
    List,
    Health,
    Temperature,
    Device { query: String, full: bool },
    All { full: bool },
}

impl Mode {
    fn name(&self) -> &'static str {
        match self {
            Mode::Tui => "tui",
            Mode::List => "list",
            Mode::Health => "health",
            Mode::Temperature => "temperature",
            Mode::Device { .. } => "device",
            Mode::All { .. } => "all",
        }
    }
}

/// Entry point used by `main`.
pub fn run(cli: Cli) -> i32 {
    match try_run(cli) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("diskscope: {err:#}");
            1
        }
    }
}

fn try_run(cli: Cli) -> anyhow::Result<i32> {
    let config = Config::load(cli.config.as_deref())?;
    let painter = Painter::new(cli.no_color || !config.ui.color);
    if let Some(command) = cli.command.clone() {
        return run_subcommand(command, &cli, &config, &painter);
    }
    let mode = resolve_mode(&cli);
    if let Some(interval) = cli.watch {
        return watch_mode(interval, mode, config, painter, cli.json);
    }
    run_mode(&mode, &config, &painter, cli.json)
}

fn resolve_mode(cli: &Cli) -> Mode {
    if let Some(query) = &cli.device {
        return Mode::Device {
            query: query.clone(),
            full: cli.smart,
        };
    }
    if cli.all {
        return Mode::All { full: true };
    }
    if cli.temperature {
        return Mode::Temperature;
    }
    if cli.health {
        return Mode::Health;
    }
    if cli.list {
        return Mode::List;
    }
    if cli.watch.is_some() {
        return Mode::Health;
    }
    if cli.json {
        return Mode::List;
    }
    if std::io::stdout().is_terminal() && std::io::stdin().is_terminal() {
        Mode::Tui
    } else {
        Mode::List
    }
}

fn run_mode(mode: &Mode, config: &Config, painter: &Painter, json: bool) -> anyhow::Result<i32> {
    match mode {
        Mode::Tui => {
            crate::tui::run(config.clone())?;
            Ok(0)
        }
        Mode::List => {
            let devices = detect_devices(&DetectOptions::default());
            output_list(&devices, painter, json)?;
            Ok(0)
        }
        _ => {
            let devices = detect_devices(&DetectOptions::default());
            let views = load_views(mode, config, &devices)?;
            render_views(mode, &views, painter, json)
        }
    }
}

fn output_list(devices: &[DeviceInfo], painter: &Painter, json: bool) -> anyhow::Result<()> {
    if json {
        let envelope = JsonEnvelope::new(
            "list",
            devices.iter().map(JsonDevice::hardware_only).collect(),
        );
        emit_json(&envelope, false)?;
    } else {
        emit(&render_list(devices, painter));
    }
    Ok(())
}

fn device_matches(d: &DeviceInfo, query: &str) -> bool {
    d.path.to_string_lossy() == query
        || d.name == query
        || d.serial.as_deref() == Some(query)
        || d.model.as_deref() == Some(query)
        || d.path
            .file_name()
            .map(|n| n.to_string_lossy() == query)
            .unwrap_or(false)
}

/// Detect + read SMART + assess for the requested devices.
fn load_views(
    mode: &Mode,
    config: &Config,
    devices: &[DeviceInfo],
) -> anyhow::Result<Vec<DeviceView>> {
    let reader = SmartReader::new(SystemRunner);
    let selected: Vec<&DeviceInfo> = match mode {
        Mode::Device { query, .. } => {
            let found: Vec<&DeviceInfo> = devices
                .iter()
                .filter(|d| device_matches(d, query))
                .collect();
            if found.is_empty() {
                // Serial numbers often only come from SMART: read
                // identification for each disk as a slow-path fallback.
                for dev in devices {
                    let smart = reader.read(dev);
                    let mut device = dev.clone();
                    crate::smart::enrich_device(&mut device, &smart);
                    if device_matches(&device, query) || device.key() == *query {
                        let health = health::assess(&smart, &config.thresholds);
                        return Ok(vec![DeviceView {
                            device,
                            smart,
                            health,
                            alerts: Vec::new(),
                        }]);
                    }
                }
                anyhow::bail!(
                    "device '{query}' not found. Detected devices: {}",
                    if devices.is_empty() {
                        "none".to_string()
                    } else {
                        devices
                            .iter()
                            .map(|d| d.path.display().to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    }
                );
            }
            found
        }
        _ => devices.iter().collect(),
    };

    let mut views = Vec::with_capacity(selected.len());
    for dev in selected {
        let smart = reader.read(dev);
        let mut device = dev.clone();
        crate::smart::enrich_device(&mut device, &smart);
        let health = health::assess(&smart, &config.thresholds);
        views.push(DeviceView {
            device,
            smart,
            health,
            alerts: Vec::new(),
        });
    }
    Ok(views)
}

fn render_views(
    mode: &Mode,
    views: &[DeviceView],
    painter: &Painter,
    json: bool,
) -> anyhow::Result<i32> {
    if json {
        let envelope = JsonEnvelope::new(
            mode.name(),
            views.iter().map(JsonDevice::from_view).collect(),
        );
        emit_json(&envelope, false)?;
    } else {
        match mode {
            Mode::Health => emit(&render_health(views, painter)),
            Mode::Temperature => emit(&render_temperatures(views)),
            Mode::All { .. } => {
                for (i, view) in views.iter().enumerate() {
                    if i > 0 {
                        emit_line("");
                    }
                    emit(&render_detail(view, true, painter));
                }
                if views.is_empty() {
                    emit_line("No disks detected.");
                }
            }
            Mode::Device { full, .. } => {
                for view in views {
                    emit(&render_detail(view, *full, painter));
                }
            }
            _ => {}
        }
    }
    Ok(output::health_exit_code(views))
}

fn emit_json<T: Serialize>(value: &T, compact: bool) -> anyhow::Result<()> {
    let text = if compact {
        serde_json::to_string(value)?
    } else {
        serde_json::to_string_pretty(value)?
    };
    emit_line(&text);
    Ok(())
}

fn watch_mode(
    interval: u64,
    mode: Mode,
    config: Config,
    painter: Painter,
    json: bool,
) -> anyhow::Result<i32> {
    let interval = if interval > 0 {
        interval
    } else {
        config.refresh_interval_secs.max(1)
    };
    let mut history = History::open_default(&config)?;
    if let Some(h) = history.as_mut() {
        h.prune(config.history.retention_days, now_unix())?;
    }
    let tty = std::io::stdout().is_terminal();

    loop {
        let devices = detect_devices(&DetectOptions::default());
        let mut views = if mode == Mode::List {
            Vec::new()
        } else {
            load_views(&mode, &config, &devices)?
        };

        if let Some(h) = history.as_mut() {
            for view in &mut views {
                match h.record_throttled(
                    &view.device,
                    &view.smart,
                    &view.health,
                    &config.thresholds,
                    now_unix(),
                    config.history.min_interval_secs,
                ) {
                    Ok(Some(outcome)) => view.alerts = outcome.alerts,
                    Ok(None) => {}
                    Err(e) => eprintln!("diskscope: history error: {e}"),
                }
            }
        }

        if json {
            let devices_json: Vec<JsonDevice> = if mode == Mode::List {
                devices.iter().map(JsonDevice::hardware_only).collect()
            } else {
                views.iter().map(JsonDevice::from_view).collect()
            };
            let mut envelope = JsonEnvelope::new("watch", devices_json);
            envelope.command = format!("watch:{}", mode.name());
            emit_json(&envelope, true)?;
        } else {
            if tty {
                emit("\x1b[2J\x1b[H");
            }
            emit_line(&format!(
                "DiskScope {} - {} - refresh {}s - Ctrl+C to quit",
                crate::VERSION,
                format_timestamp(now_unix()),
                interval
            ));
            emit_line("");
            match &mode {
                Mode::List => emit(&render_list(&devices, &painter)),
                Mode::Temperature => emit(&render_temperatures(&views)),
                Mode::All { .. } | Mode::Device { .. } => {
                    for view in &views {
                        let full =
                            matches!(mode, Mode::All { .. } | Mode::Device { full: true, .. });
                        emit(&render_detail(view, full, &painter));
                        emit_line("");
                    }
                }
                _ => {
                    emit(&render_health(&views, &painter));
                    emit(&render_inline_alerts(&views));
                }
            }
        }
        sleep(Duration::from_secs(interval));
    }
}

fn render_inline_alerts(views: &[DeviceView]) -> String {
    let mut out = String::new();
    for view in views {
        for alert in &view.alerts {
            out.push_str(&format!(
                "ALERT [{}] {}: {}\n",
                alert.severity.as_str().to_uppercase(),
                view.device.path.display(),
                alert.message
            ));
        }
    }
    if out.is_empty() {
        String::new()
    } else {
        format!("\n{out}")
    }
}

// ---------------------------------------------------------------------------
// Subcommands
// ---------------------------------------------------------------------------

fn run_subcommand(
    command: Command,
    cli: &Cli,
    config: &Config,
    painter: &Painter,
) -> anyhow::Result<i32> {
    match command {
        Command::History {
            device,
            limit,
            compare,
        } => cmd_history(device.as_deref(), limit, compare, cli.json),
        Command::Alerts { device, limit } => cmd_alerts(device.as_deref(), limit, cli.json),
        Command::Config {
            init,
            show,
            path,
            force,
        } => cmd_config(init, show, path, force, cli, config, painter),
    }
}

fn resolve_history_key(history: &History, query: &str) -> anyhow::Result<String> {
    let devices = history.devices()?;
    if let Some(d) = devices
        .iter()
        .find(|d| d.device_key == query || d.serial.as_deref() == Some(query))
    {
        return Ok(d.device_key.clone());
    }
    if let Some(d) = devices.iter().find(|d| {
        d.device_key.contains(query)
            || d.serial
                .as_deref()
                .map(|s| s.contains(query))
                .unwrap_or(false)
    }) {
        return Ok(d.device_key.clone());
    }
    // Map a live /dev/xxx to its SMART serial, which is the history key.
    let live = detect_devices(&DetectOptions::default());
    if let Some(dev) = live.iter().find(|d| device_matches(d, query)) {
        let reader = SmartReader::new(SystemRunner);
        let smart = reader.read(dev);
        let effective = crate::smart::effective_device(dev, &smart);
        let key = effective.key();
        if devices.iter().any(|d| d.device_key == key) {
            return Ok(key);
        }
    }
    anyhow::bail!(
        "no history found for '{query}'. Known devices: {}",
        if devices.is_empty() {
            "none".to_string()
        } else {
            devices
                .iter()
                .map(|d| d.device_key.clone())
                .collect::<Vec<_>>()
                .join(", ")
        }
    )
}

fn cmd_history(
    device: Option<&str>,
    limit: usize,
    compare: bool,
    json: bool,
) -> anyhow::Result<i32> {
    let history = History::open(&config::database_path())?;
    match device {
        Some(query) => {
            let key = resolve_history_key(&history, query)?;
            let samples = history.samples(&key, limit)?;
            let comparison = if compare {
                history.compare_latest(&key)?
            } else {
                None
            };
            if json {
                emit_json(
                    &serde_json::json!({
                        "device_key": key,
                        "samples": samples,
                        "comparison": comparison,
                    }),
                    false,
                )?;
            } else {
                emit_line(&format!("History for {key} ({} sample(s))", samples.len()));
                emit(&render_history_samples(&samples));
                if let Some(cmp) = &comparison {
                    emit_line("");
                    emit(&render_comparison(cmp));
                } else if compare {
                    emit_line("Not enough samples to compare (need at least 2).");
                }
            }
        }
        None => {
            let devices = history.devices()?;
            let mut entries: Vec<(StoredDevice, Option<Sample>)> = Vec::new();
            for d in devices {
                let latest = history.latest(&d.device_key)?;
                entries.push((d, latest));
            }
            if json {
                let payload: Vec<serde_json::Value> = entries
                    .iter()
                    .map(|(d, l)| serde_json::json!({"device": d, "latest": l}))
                    .collect();
                emit_json(&serde_json::json!({"devices": payload}), false)?;
            } else if entries.is_empty() {
                emit_line(
                    "No history recorded yet. Run the TUI or `diskscope --watch` to collect samples.",
                );
            } else {
                use output::table;
                let rows: Vec<Vec<String>> = entries
                    .iter()
                    .map(|(d, l)| {
                        vec![
                            d.device_key.clone(),
                            d.model.clone().unwrap_or_else(|| "n/a".into()),
                            l.as_ref()
                                .map(|s| s.health.marker().to_string())
                                .unwrap_or_else(|| "n/a".into()),
                            l.as_ref()
                                .and_then(|s| s.temperature_c)
                                .map(|t| format!("{t}°C"))
                                .unwrap_or_else(|| "n/a".into()),
                            format_timestamp(d.last_seen),
                        ]
                    })
                    .collect();
                emit(&table(
                    &["DEVICE KEY", "MODEL", "HEALTH", "TEMP", "LAST SEEN"],
                    &rows,
                ));
            }
        }
    }
    Ok(0)
}

fn cmd_alerts(device: Option<&str>, limit: usize, json: bool) -> anyhow::Result<i32> {
    let history = History::open(&config::database_path())?;
    let key = match device {
        Some(query) => Some(resolve_history_key(&history, query)?),
        None => None,
    };
    let alerts = history.alerts_for(key.as_deref(), limit)?;
    if json {
        emit_json(&serde_json::json!({ "alerts": alerts }), false)?;
    } else {
        emit(&render_stored_alerts(&alerts));
    }
    Ok(0)
}

fn cmd_config(
    init: bool,
    show: bool,
    path_only: bool,
    force: bool,
    cli: &Cli,
    config: &Config,
    _painter: &Painter,
) -> anyhow::Result<i32> {
    let path = cli.config.clone().unwrap_or_else(config::config_path);
    if init {
        if path.exists() && !force {
            anyhow::bail!(
                "{} already exists (use --force to overwrite)",
                path.display()
            );
        }
        Config::write_default(&path)?;
        if cli.json {
            emit_json(&serde_json::json!({"path": path, "written": true}), false)?;
        } else {
            emit_line(&format!(
                "Wrote default configuration to {}",
                path.display()
            ));
        }
        return Ok(0);
    }
    if path_only {
        if cli.json {
            emit_json(
                &serde_json::json!({"path": path, "exists": path.exists()}),
                false,
            )?;
        } else {
            emit_line(&path.display().to_string());
        }
        return Ok(0);
    }
    if show {
        if cli.json {
            emit_json(
                &serde_json::json!({"path": path, "exists": path.exists(), "config": config}),
                false,
            )?;
        } else {
            emit(&config.to_toml());
        }
        return Ok(0);
    }
    if cli.json {
        emit_json(
            &serde_json::json!({"path": path, "exists": path.exists(), "config": config}),
            false,
        )?;
    } else {
        emit_line(&format!(
            "Configuration file: {} ({})",
            path.display(),
            if path.exists() {
                "exists"
            } else {
                "not created, defaults in use"
            }
        ));
        emit_line("Use --show to print effective values, --init to create the file.");
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_requested_examples() {
        let cases = [
            vec!["diskscope"],
            vec!["diskscope", "--list"],
            vec!["diskscope", "--device", "/dev/sda"],
            vec!["diskscope", "--device", "/dev/nvme0n1", "--smart"],
            vec!["diskscope", "--all"],
            vec!["diskscope", "--temperature"],
            vec!["diskscope", "--health"],
            vec!["diskscope", "--json"],
            vec!["diskscope", "--watch"],
            vec!["diskscope", "--watch", "10"],
            vec!["diskscope", "--watch=10", "--health", "--json"],
        ];
        for case in cases {
            Cli::try_parse_from(case.clone()).unwrap_or_else(|e| panic!("{case:?}: {e}"));
        }
        // --version is handled by clap as a DisplayVersion "error".
        assert!(Cli::command().render_version().contains("diskscope"));
    }

    #[test]
    fn watch_optional_value_defaults_to_zero() {
        let cli = Cli::try_parse_from(["diskscope", "--watch"]).unwrap();
        assert_eq!(cli.watch, Some(0));
        let cli = Cli::try_parse_from(["diskscope", "--watch", "7"]).unwrap();
        assert_eq!(cli.watch, Some(7));
    }

    #[test]
    fn parses_subcommands_with_global_json() {
        let cli = Cli::try_parse_from([
            "diskscope",
            "--json",
            "history",
            "--device",
            "/dev/sda",
            "--compare",
        ])
        .unwrap();
        assert!(cli.json);
        match cli.command.unwrap() {
            Command::History {
                device,
                compare,
                limit,
            } => {
                assert_eq!(device.as_deref(), Some("/dev/sda"));
                assert!(compare);
                assert_eq!(limit, 20);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn mode_resolution_prefers_device_then_all() {
        let cli = Cli::try_parse_from(["diskscope", "--all", "--health"]).unwrap();
        assert_eq!(resolve_mode(&cli), Mode::All { full: true });
        let cli = Cli::try_parse_from(["diskscope", "--device", "sda", "--smart"]).unwrap();
        assert_eq!(
            resolve_mode(&cli),
            Mode::Device {
                query: "sda".into(),
                full: true
            }
        );
        let cli = Cli::try_parse_from(["diskscope", "--json"]).unwrap();
        assert_eq!(resolve_mode(&cli), Mode::List);
    }
}
