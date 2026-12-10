//! Text and JSON rendering for the non-interactive CLI. No business logic.

use crate::alerts::Alert;
use crate::device::DeviceInfo;
use crate::health::{HealthAssessment, HealthStatus, Severity};
use crate::history::{Comparison, Sample, StoredAlert};
use crate::smart::{AttributeKind, SmartAttribute, SmartData};
use crate::util::{format_bytes, format_hours, format_timestamp, truncate};
use serde::Serialize;
use std::io::{IsTerminal, Write};

/// One fully-inspected device.
#[derive(Debug, Clone)]
pub struct DeviceView {
    pub device: DeviceInfo,
    pub smart: SmartData,
    pub health: HealthAssessment,
    pub alerts: Vec<Alert>,
}

/// ANSI painter that disables itself for pipes, `NO_COLOR` and `--no-color`.
#[derive(Debug, Clone)]
pub struct Painter {
    enabled: bool,
}

impl Painter {
    pub fn new(no_color: bool) -> Self {
        let enabled =
            !no_color && std::env::var_os("NO_COLOR").is_none() && std::io::stdout().is_terminal();
        Self { enabled }
    }

    pub fn disabled() -> Self {
        Self { enabled: false }
    }

    pub fn paint(&self, code: &str, text: &str) -> String {
        if self.enabled && !text.is_empty() {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn bold(&self, text: &str) -> String {
        self.paint("1", text)
    }

    pub fn gray(&self, text: &str) -> String {
        self.paint("90", text)
    }

    pub fn health_code(status: HealthStatus) -> &'static str {
        match status {
            HealthStatus::Good => "32",
            HealthStatus::Warning => "33",
            HealthStatus::Critical => "31;1",
            HealthStatus::Unknown => "90",
        }
    }

    pub fn health(&self, status: HealthStatus) -> String {
        let code = Self::health_code(status);
        self.paint(code, &format!("{} {}", status.symbol(), status.marker()))
    }

    pub fn severity_code(severity: Severity) -> &'static str {
        match severity {
            Severity::Info => "36",
            Severity::Warning => "33",
            Severity::Critical => "31;1",
        }
    }

    pub fn severity_label(&self, severity: Severity) -> String {
        let label = match severity {
            Severity::Info => "INFO",
            Severity::Warning => "WARN",
            Severity::Critical => "CRIT",
        };
        self.paint(Self::severity_code(severity), label)
    }
}

/// Print to stdout, tolerating a closed pipe (`diskscope --list | head`).
pub fn emit(text: &str) {
    let mut stdout = std::io::stdout().lock();
    if let Err(e) = stdout
        .write_all(text.as_bytes())
        .and_then(|_| stdout.flush())
    {
        if e.kind() != std::io::ErrorKind::BrokenPipe {
            eprintln!("diskscope: write error: {e}");
        }
    }
}

pub fn emit_line(text: &str) {
    let mut s = String::with_capacity(text.len() + 1);
    s.push_str(text);
    s.push('\n');
    emit(&s);
}

fn pad(s: &str, width: usize) -> String {
    let mut out = s.to_string();
    let visible = s.chars().count();
    if visible < width {
        out.push_str(&" ".repeat(width - visible));
    }
    out
}

/// Render a simple aligned table.
pub fn table(headers: &[&str], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if i < widths.len() {
                widths[i] = widths[i].max(cell.chars().count());
            }
        }
    }
    let mut out = String::new();
    let header: Vec<String> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| pad(h, widths[i]))
        .collect();
    out.push_str(header.join("  ").trim_end());
    out.push('\n');
    let sep: Vec<String> = widths.iter().map(|w| "-".repeat(*w)).collect();
    out.push_str(&sep.join("  "));
    out.push('\n');
    for row in rows {
        let line: Vec<String> = row
            .iter()
            .enumerate()
            .map(|(i, c)| pad(c, widths.get(i).copied().unwrap_or(0)))
            .collect();
        out.push_str(line.join("  ").trim_end());
        out.push('\n');
    }
    out
}

fn opt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map(|x| x.to_string())
        .unwrap_or_else(|| "n/a".to_string())
}

fn opt_human<T: Into<u64>>(v: Option<T>) -> String {
    v.map(|x| x.into().to_string())
        .unwrap_or_else(|| "n/a".to_string())
}

/// Fast hardware inventory (no SMART access).
pub fn render_list(devices: &[DeviceInfo], p: &Painter) -> String {
    if devices.is_empty() {
        return "No disks detected. Check /sys/class/block, /dev permissions, or container device filtering.\n".to_string();
    }
    let rows: Vec<Vec<String>> = devices
        .iter()
        .map(|d| {
            vec![
                d.path.display().to_string(),
                d.disk_type.label().to_string(),
                d.interface.label().to_string(),
                truncate(&d.display_name(), 42),
                d.serial.clone().unwrap_or_else(|| "n/a".to_string()),
                d.capacity_human(),
                if d.removable {
                    "yes".into()
                } else {
                    String::new()
                },
            ]
        })
        .collect();
    table(
        &[
            "DEVICE",
            "TYPE",
            "IFACE",
            "MODEL",
            "SERIAL",
            "CAPACITY",
            "REMOVABLE",
        ],
        &rows,
    ) + &p.gray("(use --health/--all for SMART data)\n")
}

/// Health overview for inspected devices.
pub fn render_health(views: &[DeviceView], p: &Painter) -> String {
    if views.is_empty() {
        return "No disks detected.\n".to_string();
    }
    let rows: Vec<Vec<String>> = views
        .iter()
        .map(|v| {
            let temp = v
                .smart
                .temperature_c
                .map(|t| format!("{t}°C"))
                .unwrap_or_else(|| "n/a".into());
            let wear = v
                .health
                .wear
                .wear_consumed
                .map(|w| format!("{w}% used"))
                .unwrap_or_else(|| "n/a".into());
            let issue = v
                .health
                .findings
                .iter()
                .filter(|f| f.severity != Severity::Info)
                .map(|f| f.code.clone())
                .next()
                .or_else(|| v.health.findings.first().map(|f| f.code.clone()))
                .unwrap_or_else(|| "-".into());
            vec![
                v.device.path.display().to_string(),
                format!("{} {}", v.health.status.symbol(), v.health.status.marker()),
                temp,
                wear,
                truncate(&v.device.display_name(), 34),
                issue,
            ]
        })
        .collect();
    let mut out = table(
        &["DEVICE", "HEALTH", "TEMP", "WEAR", "MODEL", "ISSUE"],
        &rows,
    );
    let counts = health_counts(views);
    out.push_str(&format!(
        "\n{} good, {} warning, {} critical, {} unknown\n",
        counts.0, counts.1, counts.2, counts.3
    ));
    let _ = p;
    out
}

pub fn render_temperatures(views: &[DeviceView]) -> String {
    if views.is_empty() {
        return "No disks detected.\n".to_string();
    }
    let rows: Vec<Vec<String>> = views
        .iter()
        .map(|v| {
            vec![
                v.device.path.display().to_string(),
                v.smart
                    .temperature_c
                    .map(|t| format!("{t}°C"))
                    .unwrap_or_else(|| "n/a".into()),
                truncate(&v.device.display_name(), 42),
            ]
        })
        .collect();
    table(&["DEVICE", "TEMP", "MODEL"], &rows)
}

fn attribute_raw(a: &SmartAttribute) -> String {
    a.raw_string
        .clone()
        .or_else(|| a.raw_value.map(|v| v.to_string()))
        .unwrap_or_else(|| "n/a".to_string())
}

fn kv_lines(pairs: &[(&str, String)]) -> String {
    let width = pairs
        .iter()
        .map(|(k, _)| k.chars().count())
        .max()
        .unwrap_or(0);
    pairs
        .iter()
        .map(|(k, v)| format!("    {}  {}\n", pad(&format!("{k}:"), width + 1), v))
        .collect()
}

fn render_nvme(smart: &SmartData) -> String {
    let Some(n) = &smart.nvme else {
        return String::new();
    };
    let critical = match n.critical_warning {
        Some(bits) => {
            let warnings = n.critical_warnings();
            format!(
                "0x{bits:02x} ({})",
                if warnings.is_empty() {
                    "none".to_string()
                } else {
                    warnings.join(", ")
                }
            )
        }
        None => "n/a".to_string(),
    };
    let mut pairs: Vec<(&str, String)> = vec![
        ("Critical warning", critical),
        (
            "Composite temperature",
            n.temperature_c
                .map(|t| format!("{t} °C"))
                .unwrap_or_else(|| "n/a".into()),
        ),
        (
            "Available spare",
            match (n.available_spare, n.available_spare_threshold) {
                (Some(s), Some(t)) => format!("{s}% (threshold {t}%)"),
                (Some(s), None) => format!("{s}%"),
                _ => "n/a".into(),
            },
        ),
        (
            "Percentage used",
            n.percentage_used
                .map(|v| format!("{v}%"))
                .unwrap_or_else(|| "n/a".into()),
        ),
        ("Data units read", opt_human(n.data_units_read)),
        (
            "Data read",
            n.data_read_bytes()
                .map(format_bytes)
                .unwrap_or_else(|| "n/a".into()),
        ),
        ("Data units written", opt_human(n.data_units_written)),
        (
            "Data written",
            n.data_written_bytes()
                .map(format_bytes)
                .unwrap_or_else(|| "n/a".into()),
        ),
        ("Host read commands", opt_human(n.host_read_commands)),
        ("Host write commands", opt_human(n.host_write_commands)),
        (
            "Controller busy",
            n.controller_busy_minutes
                .map(|v| format!("{v} min"))
                .unwrap_or_else(|| "n/a".into()),
        ),
        ("Power cycles", opt_human(n.power_cycles)),
        (
            "Power-on hours",
            n.power_on_hours
                .map(|h| format!("{h} h ({})", format_hours(h)))
                .unwrap_or_else(|| "n/a".into()),
        ),
        ("Unsafe shutdowns", opt_human(n.unsafe_shutdowns)),
        ("Media errors", opt_human(n.media_errors)),
        ("Error log entries", opt_human(n.num_err_log_entries)),
        (
            "Warning temp time",
            n.warning_temp_minutes
                .map(|v| format!("{v} min"))
                .unwrap_or_else(|| "n/a".into()),
        ),
        (
            "Critical comp. time",
            n.critical_comp_minutes
                .map(|v| format!("{v} min"))
                .unwrap_or_else(|| "n/a".into()),
        ),
    ];
    pairs.retain(|(_, v)| v != "n/a");
    let body = kv_lines(&pairs);
    if body.is_empty() {
        String::new()
    } else {
        format!("  NVMe SMART\n{body}")
    }
}

fn render_attributes(smart: &SmartData) -> String {
    if smart.attributes.is_empty() {
        return String::new();
    }
    let rows: Vec<Vec<String>> = smart
        .attributes
        .iter()
        .map(|a| {
            let flags = match (a.prefailure, a.failing) {
                (_, true) => "FAILING",
                (true, false) => "prefail",
                _ => "",
            };
            vec![
                a.id.to_string(),
                truncate(&a.name, 28),
                opt(a.value),
                opt(a.worst),
                opt(a.threshold),
                attribute_raw(a),
                flags.to_string(),
            ]
        })
        .collect();
    format!(
        "  SATA attributes\n{}",
        indent(
            &table(
                &["ID", "NAME", "VALUE", "WORST", "THRESH", "RAW", "FLAGS"],
                &rows
            ),
            "  "
        )
    )
}

fn indent(text: &str, prefix: &str) -> String {
    text.lines()
        .map(|l| format!("{prefix}{l}\n"))
        .collect::<String>()
}

fn render_scsi(smart: &SmartData) -> String {
    let Some(s) = &smart.scsi else {
        return String::new();
    };
    let mut pairs: Vec<(&str, String)> = Vec::new();
    if let Some(v) = s.grown_defect_list {
        pairs.push(("Grown defect list", v.to_string()));
    }
    if let Some(v) = s.read_uncorrected_errors {
        pairs.push(("Uncorrected read", v.to_string()));
    }
    if let Some(v) = s.write_uncorrected_errors {
        pairs.push(("Uncorrected write", v.to_string()));
    }
    if let Some(v) = s.verify_uncorrected_errors {
        pairs.push(("Uncorrected verify", v.to_string()));
    }
    if let Some(v) = s.non_medium_errors {
        pairs.push(("Non-medium errors", v.to_string()));
    }
    if pairs.is_empty() {
        return String::new();
    }
    format!("  SCSI/SAS error counters\n{}", kv_lines(&pairs))
}

fn key_smart_summary(view: &DeviceView) -> Vec<(&'static str, String)> {
    let smart = &view.smart;
    let wear = &view.health.wear;
    let mut out: Vec<(&'static str, String)> = Vec::new();
    if let Some(t) = smart.temperature_c {
        out.push(("Temperature", format!("{t} °C")));
    }
    if let Some(h) = smart.power_on_hours {
        out.push(("Power-on hours", format!("{h} h ({})", format_hours(h))));
    }
    if let Some(c) = smart.power_cycles {
        out.push(("Power cycles", c.to_string()));
    }
    if let Some(c) = smart.attribute_raw(AttributeKind::StartStopCount) {
        out.push(("Start/stop count", c.to_string()));
    }
    match smart.overall_passed {
        Some(true) => out.push(("SMART overall", "PASSED".into())),
        Some(false) => out.push(("SMART overall", "FAILED".into())),
        None => {}
    }
    if let Some(v) = smart.reallocated_sectors() {
        out.push(("Reallocated sectors", v.to_string()));
    }
    if let Some(v) = smart.pending_sectors() {
        out.push(("Pending sectors", v.to_string()));
    }
    if let Some(v) = smart.offline_uncorrectable() {
        out.push(("Offline uncorrectable", v.to_string()));
    }
    if let Some(v) = smart.udma_crc_errors() {
        out.push(("UDMA CRC errors", v.to_string()));
    }
    if let Some(v) = wear.percentage_used {
        out.push(("NVMe Percentage Used", format!("{v}%")));
    }
    out.push(("SSD Lifetime Remaining", wear.lifetime_label()));
    out.push(("SSD Wear Consumed", wear.wear_label()));
    out.push(("Wear Source", wear.source.label().to_string()));
    if let Some(v) = smart.error_log_entries {
        out.push(("Error log entries", v.to_string()));
    }
    if let Some(v) = smart.self_test_failures {
        out.push(("Failed self-tests", v.to_string()));
    }
    if let Some(scsi) = &smart.scsi {
        if let Some(v) = scsi.grown_defect_list {
            out.push(("Grown defects", v.to_string()));
        }
        if let Some(v) = scsi.read_uncorrected_errors {
            out.push(("Uncorrected read", v.to_string()));
        }
        if let Some(v) = scsi.write_uncorrected_errors {
            out.push(("Uncorrected write", v.to_string()));
        }
        if let Some(v) = scsi.verify_uncorrected_errors {
            out.push(("Uncorrected verify", v.to_string()));
        }
    }
    out
}

/// Detailed per-device card. `full_smart` adds the complete attribute table.
pub fn render_detail(v: &DeviceView, full_smart: bool, p: &Painter) -> String {
    let d = &v.device;
    let s = &v.smart;
    let mut out = String::new();
    out.push_str(&format!(
        "{}  {}\n",
        p.bold(&d.path.display().to_string()),
        p.bold(&d.display_name())
    ));
    let mut pairs: Vec<(&str, String)> = vec![
        ("Vendor", opt(d.vendor.as_deref())),
        ("Model", opt(d.model.as_deref())),
        ("Serial", opt(d.serial.as_deref())),
        ("Firmware", opt(d.firmware.as_deref())),
        ("Capacity", d.capacity_human()),
        ("Type", d.disk_type.label().to_string()),
        ("Interface", d.interface.label().to_string()),
    ];
    if let Some(proto) = &s.protocol {
        pairs.push(("Protocol", proto.clone()));
    }
    if d.removable {
        pairs.push(("Removable", "yes".into()));
    }
    if let Some(rate) = s.rotation_rate {
        if rate > 0 {
            pairs.push(("Rotation", format!("{rate} rpm")));
        }
    }
    out.push_str(&kv_lines(&pairs));

    out.push_str(&format!("\n  Health: {}\n", p.health(v.health.status)));
    for finding in &v.health.findings {
        out.push_str(&format!(
            "    {} {}\n",
            p.severity_label(finding.severity),
            finding.message
        ));
    }

    let summary = key_smart_summary(v);
    if !summary.is_empty() {
        out.push_str("\n  SMART summary\n");
        out.push_str(&kv_lines(&summary));
    }
    if full_smart {
        let nvme = render_nvme(s);
        if !nvme.is_empty() {
            out.push('\n');
            out.push_str(&nvme);
        }
        let attrs = render_attributes(s);
        if !attrs.is_empty() {
            out.push('\n');
            out.push_str(&attrs);
        }
        let scsi = render_scsi(s);
        if !scsi.is_empty() {
            out.push('\n');
            out.push_str(&scsi);
        }
    }
    if !s.messages.is_empty() {
        out.push_str("\n  Messages\n");
        for m in &s.messages {
            let label = match m.severity.as_str() {
                "error" => p.paint("31", "error"),
                "warning" => p.paint("33", "warning"),
                "hint" => p.paint("36", "hint"),
                _ => p.paint("90", &m.severity),
            };
            out.push_str(&format!("    [{label}] {}\n", m.text));
        }
    }
    if !v.alerts.is_empty() {
        out.push_str("\n  Alerts\n");
        for a in &v.alerts {
            out.push_str(&format!(
                "    {} {}\n",
                p.severity_label(a.severity),
                a.message
            ));
        }
    }
    out
}

pub fn health_counts(views: &[DeviceView]) -> (usize, usize, usize, usize) {
    let mut counts = (0, 0, 0, 0);
    for v in views {
        match v.health.status {
            HealthStatus::Good => counts.0 += 1,
            HealthStatus::Warning => counts.1 += 1,
            HealthStatus::Critical => counts.2 += 1,
            HealthStatus::Unknown => counts.3 += 1,
        }
    }
    counts
}

/// Exit code derived from health: 0 OK, 2 warning, 3 critical.
pub fn health_exit_code(views: &[DeviceView]) -> i32 {
    if views
        .iter()
        .any(|v| v.health.status == HealthStatus::Critical)
    {
        3
    } else if views
        .iter()
        .any(|v| v.health.status == HealthStatus::Warning)
    {
        2
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// JSON output
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct JsonDevice {
    #[serde(flatten)]
    pub device: DeviceInfo,
    pub smart: Option<SmartData>,
    pub health: Option<HealthAssessment>,
    pub alerts: Vec<Alert>,
}

impl JsonDevice {
    pub fn from_view(v: &DeviceView) -> Self {
        Self {
            device: v.device.clone(),
            smart: Some(v.smart.clone()),
            health: Some(v.health.clone()),
            alerts: v.alerts.clone(),
        }
    }

    pub fn hardware_only(d: &DeviceInfo) -> Self {
        Self {
            device: d.clone(),
            smart: None,
            health: None,
            alerts: Vec::new(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct JsonEnvelope {
    pub version: &'static str,
    pub generated_at: i64,
    pub generated_at_human: String,
    pub command: String,
    pub devices: Vec<JsonDevice>,
}

impl JsonEnvelope {
    pub fn new(command: &str, devices: Vec<JsonDevice>) -> Self {
        let now = crate::util::now_unix();
        Self {
            version: crate::VERSION,
            generated_at: now,
            generated_at_human: format_timestamp(now),
            command: command.to_string(),
            devices,
        }
    }
}

pub fn render_history_samples(samples: &[Sample]) -> String {
    if samples.is_empty() {
        return "No history recorded for this device yet.\n".to_string();
    }
    let rows: Vec<Vec<String>> = samples
        .iter()
        .map(|s| {
            vec![
                format_timestamp(s.ts),
                s.health.marker().to_string(),
                opt(s.temperature_c),
                opt(s.reallocated_sectors),
                opt(s.pending_sectors),
                opt(s.offline_uncorrectable),
                opt(s.effective_wear_consumed()),
                opt(s.effective_lifetime_remaining()),
                opt(s.nvme_available_spare),
                opt(s.nvme_media_errors),
            ]
        })
        .collect();
    table(
        &[
            "TIMESTAMP",
            "HEALTH",
            "TEMP",
            "REALLOC",
            "PENDING",
            "UNC",
            "WEAR%",
            "LIFE%",
            "SPARE",
            "MEDIA",
        ],
        &rows,
    )
}

pub fn render_comparison(cmp: &Comparison) -> String {
    let mut out = format!(
        "Comparison for {}: {} → {}\n",
        cmp.device_key,
        format_timestamp(cmp.older.ts),
        format_timestamp(cmp.newer.ts)
    );
    if cmp.diffs.is_empty() {
        out.push_str("  No tracked value changed.\n");
    } else {
        let rows: Vec<Vec<String>> = cmp
            .diffs
            .iter()
            .map(|d| vec![d.field.clone(), d.old.clone(), d.new.clone()])
            .collect();
        out.push_str(&indent(&table(&["FIELD", "OLD", "NEW"], &rows), "  "));
    }
    out
}

pub fn render_stored_alerts(alerts: &[StoredAlert]) -> String {
    if alerts.is_empty() {
        return "No alerts recorded.\n".to_string();
    }
    let mut out = String::new();
    for a in alerts {
        out.push_str(&format!(
            "{} [{}] {}: {}\n",
            format_timestamp(a.ts),
            a.severity.as_str().to_uppercase(),
            a.device_key,
            a.message
        ));
    }
    out
}

/// Key/value display of the SMART semantic kinds, used by tests and the TUI.
pub fn kind_label(kind: AttributeKind) -> &'static str {
    kind.label()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{DiskType, Interface};

    fn device() -> DeviceInfo {
        DeviceInfo {
            path: "/dev/sda".into(),
            name: "sda".into(),
            vendor: Some("Samsung".into()),
            model: Some("SSD 860".into()),
            serial: Some("S1".into()),
            firmware: Some("FW".into()),
            capacity_bytes: Some(500_107_862_016),
            disk_type: DiskType::Ssd,
            interface: Interface::Sata,
            removable: false,
            rotational: Some(false),
            sysfs_path: None,
            smart_type: None,
        }
    }

    #[test]
    fn list_table_contains_devices() {
        let text = render_list(&[device()], &Painter::disabled());
        assert!(text.contains("/dev/sda"));
        assert!(text.contains("Samsung SSD 860"));
        assert!(text.contains("500 GB"));
    }

    #[test]
    fn empty_list_is_explicit() {
        assert!(render_list(&[], &Painter::disabled()).contains("No disks"));
    }

    #[test]
    fn painter_disabled_has_no_escapes() {
        let p = Painter::disabled();
        assert_eq!(p.health(HealthStatus::Critical), "✖ CRIT");
        assert!(!p.bold("x").contains('\x1b'));
    }

    #[test]
    fn attribute_raw_prefers_string() {
        let a = SmartAttribute {
            id: 9,
            name: "Power_On_Hours".into(),
            kind: AttributeKind::PowerOnHours,
            value: Some(90),
            worst: Some(90),
            threshold: Some(0),
            raw_value: Some(123),
            raw_string: Some("123h+45m".into()),
            prefailure: false,
            failing: false,
        };
        assert_eq!(attribute_raw(&a), "123h+45m");
    }
}
