//! ratatui rendering. Pure view code: reads `App`, never mutates it.

use super::app::{App, DetailTab, DiskEntry};
use super::theme::{theme_for, Theme};
use crate::health::{HealthStatus, Severity};
use crate::util::{format_hours, format_timestamp, truncate};
use ratatui::{
    layout::{Alignment, Constraint, Flex, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{
        Block, Borders, Cell, Clear, Paragraph, Row, Sparkline, Table, TableState, Tabs, Wrap,
    },
    Frame,
};

fn bold() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
}

fn dim() -> Style {
    Style::default().fg(Color::DarkGray)
}

fn accent_style(theme: &Theme, color: bool) -> Style {
    if color {
        Style::default().fg(theme.accent)
    } else {
        bold()
    }
}

fn border_style(theme: &Theme, color: bool) -> Style {
    if color {
        Style::default().fg(theme.border)
    } else {
        Style::default()
    }
}

fn status_style(status: HealthStatus, color: bool) -> Style {
    let base = Style::default().add_modifier(Modifier::BOLD);
    if !color {
        return base;
    }
    base.fg(match status {
        HealthStatus::Good => Color::Green,
        HealthStatus::Warning => Color::Yellow,
        HealthStatus::Critical => Color::Red,
        HealthStatus::Unknown => Color::DarkGray,
    })
}

fn severity_style(severity: Severity, color: bool) -> Style {
    if !color {
        return bold();
    }
    Style::default().fg(match severity {
        Severity::Info => Color::Cyan,
        Severity::Warning => Color::Yellow,
        Severity::Critical => Color::Red,
    })
}

fn temp_style(temp: Option<i64>, warn: i64, critical: i64, color: bool) -> Style {
    if !color {
        return Style::default();
    }
    match temp {
        Some(t) if t >= critical => Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        Some(t) if t >= warn => Style::default().fg(Color::Yellow),
        Some(_) => Style::default().fg(Color::Green),
        None => dim(),
    }
}

fn display_opt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map(|v| v.to_string())
        .unwrap_or_else(|| "n/a".to_string())
}

fn value_span(value: String) -> Span<'static> {
    if value == "n/a" {
        Span::styled(value, dim())
    } else {
        Span::raw(value)
    }
}

fn kv_line(key: &str, value: impl Into<String>) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{:<14}", format!("{key}:")), dim()),
        value_span(value.into()),
    ])
}

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let theme = theme_for(app.theme);
    let color = app.config.ui.color;

    // Themed background (kept behind every widget).
    if color && app.background_enabled && theme.background != Color::Reset {
        frame.render_widget(
            Block::default().style(Style::default().fg(theme.foreground).bg(theme.background)),
            area,
        );
    }

    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(1),
    ])
    .split(area);

    render_header(frame, chunks[0], app);
    render_main(frame, chunks[1], app);
    render_footer(frame, chunks[2], app);

    if app.mascot_visible {
        render_mascot(frame, area, app);
    } else if app.help_visible {
        render_help(frame, area, app);
    }
}

fn render_header(frame: &mut Frame, area: Rect, app: &App) {
    let color = app.config.ui.color;
    let theme = theme_for(app.theme);
    let mut warn = 0;
    let mut critical = 0;
    for entry in &app.entries {
        match entry.health.status {
            HealthStatus::Warning => warn += 1,
            HealthStatus::Critical => critical += 1,
            _ => {}
        }
    }
    let mut spans = vec![
        Span::styled(
            " DiskScope ",
            Style::default()
                .fg(if color { theme.accent } else { Color::Reset })
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("v{} · {}", crate::VERSION, app.theme.label()),
            dim(),
        ),
        Span::raw("  "),
        Span::styled(format!("{} disk(s)", app.entries.len()), bold()),
    ];
    if warn > 0 {
        spans.push(Span::styled(
            format!("  ▲ {warn} warning"),
            status_style(HealthStatus::Warning, color),
        ));
    }
    if critical > 0 {
        spans.push(Span::styled(
            format!("  ✖ {critical} critical"),
            status_style(HealthStatus::Critical, color),
        ));
    }
    spans.push(Span::styled(
        format!("   updated {}", format_timestamp(app.last_refresh_wall)),
        dim(),
    ));
    spans.push(Span::styled(
        format!(
            "   {} {}s",
            if app.auto_refresh { "auto" } else { "paused" },
            app.interval.as_secs()
        ),
        dim(),
    ));
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_main(frame: &mut Frame, area: Rect, app: &App) {
    if area.height < 8 {
        render_disk_list(frame, area, app);
        return;
    }
    let compact = app.config.ui.compact || area.width < 100 || area.height < 24;
    if compact {
        let chunks = Layout::vertical([Constraint::Percentage(38), Constraint::Min(6)]).split(area);
        render_disk_list(frame, chunks[0], app);
        render_details(frame, chunks[1], app);
    } else {
        let chunks = Layout::horizontal([Constraint::Percentage(42), Constraint::Percentage(58)])
            .split(area);
        render_disk_list(frame, chunks[0], app);
        render_details(frame, chunks[1], app);
    }
}

fn render_disk_list(frame: &mut Frame, area: Rect, app: &App) {
    let color = app.config.ui.color;
    let theme = theme_for(app.theme);
    let visible = app.visible_entries();
    let title = format!(
        " Disks {}/{} · filter: {} ",
        visible.len(),
        app.entries.len(),
        app.filter.label()
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(border_style(&theme, color))
        .title(title);
    if visible.is_empty() {
        let message = if app.entries.is_empty() {
            "No disks detected. Press r to refresh."
        } else {
            "No matching disk."
        };
        frame.render_widget(Paragraph::new(message).style(dim()).block(block), area);
        return;
    }
    let narrow = area.width < 68;
    let rows: Vec<Row> = visible
        .iter()
        .map(|e| {
            let status = format!("{} {}", e.health.status.symbol(), e.health.status.marker());
            let temp = e
                .smart
                .temperature_c
                .map(|t| format!("{t}°C"))
                .unwrap_or_else(|| "n/a".into());
            let mut cells = vec![
                Cell::from(Span::styled(status, status_style(e.health.status, color))),
                Cell::from(e.device.path.display().to_string()),
                Cell::from(Span::styled(
                    temp,
                    temp_style(
                        e.smart.temperature_c,
                        app.config.thresholds.temperature_warning_c,
                        app.config.thresholds.temperature_critical_c,
                        color,
                    ),
                )),
            ];
            if !narrow {
                cells.push(Cell::from(e.device.display_name()));
            }
            Row::new(cells)
        })
        .collect();
    let widths = if narrow {
        vec![
            Constraint::Length(10),
            Constraint::Length(10),
            Constraint::Length(5),
        ]
    } else {
        vec![
            Constraint::Length(10),
            Constraint::Length(10),
            Constraint::Length(5),
            Constraint::Min(8),
        ]
    };
    let header_row = if narrow {
        Row::new(["STATUS", "DEVICE", "TEMP"])
    } else {
        Row::new(["STATUS", "DEVICE", "TEMP", "MODEL"])
    }
    .style(Style::default().add_modifier(Modifier::BOLD));
    let table = Table::new(rows, widths)
        .header(header_row)
        .block(block)
        .row_highlight_style(Style::default().add_modifier(Modifier::REVERSED))
        .highlight_symbol("▶ ");
    let mut state = TableState::default().with_selected(Some(app.selected.min(visible.len() - 1)));
    frame.render_stateful_widget(table, area, &mut state);
}

fn render_details(frame: &mut Frame, area: Rect, app: &App) {
    let color = app.config.ui.color;
    let theme = theme_for(app.theme);
    let title = match app.selected_entry() {
        Some(e) => format!(" {} ", e.device.path.display()),
        None => " Details ".to_string(),
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(border_style(&theme, color))
        .title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 2 || inner.width == 0 {
        return;
    }
    let chunks = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).split(inner);
    render_tabs(frame, chunks[0], app);
    if app.selected_entry().is_none() && app.tab != DetailTab::Appearance {
        frame.render_widget(Paragraph::new("No disk selected.").style(dim()), chunks[1]);
        return;
    }
    match app.tab {
        DetailTab::Overview => {
            let lines = overview_lines(app.selected_entry().unwrap(), app);
            frame.render_widget(
                Paragraph::new(Text::from(lines))
                    .scroll((app.detail_scroll, 0))
                    .wrap(Wrap { trim: false }),
                chunks[1],
            );
        }
        DetailTab::Attributes => {
            let lines = attribute_lines(app.selected_entry().unwrap(), chunks[1].width, app);
            frame.render_widget(
                Paragraph::new(Text::from(lines)).scroll((app.detail_scroll, 0)),
                chunks[1],
            );
        }
        DetailTab::History => render_history_tab(frame, chunks[1], app),
        DetailTab::Alerts => {
            let lines = alert_lines(app.selected_entry().unwrap(), app);
            frame.render_widget(
                Paragraph::new(Text::from(lines))
                    .scroll((app.detail_scroll, 0))
                    .wrap(Wrap { trim: false }),
                chunks[1],
            );
        }
        DetailTab::Appearance => render_appearance_tab(frame, chunks[1], app),
    }
}

fn render_tabs(frame: &mut Frame, area: Rect, app: &App) {
    let theme = theme_for(app.theme);
    let titles: Vec<Line> = DetailTab::ALL
        .iter()
        .map(|t| Line::from(format!("{} {}", t.index() + 1, t.title())))
        .collect();
    let highlight = if app.config.ui.color {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    };
    let tabs = Tabs::new(titles)
        .select(app.tab.index())
        .divider(" · ")
        .style(dim())
        .highlight_style(highlight);
    frame.render_widget(tabs, area);
}

fn overview_lines(entry: &DiskEntry, app: &App) -> Vec<Line<'static>> {
    let color = app.config.ui.color;
    let s = &entry.smart;
    let d = &entry.device;
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        format!("{}  {}", d.display_name(), d.path.display()),
        bold(),
    )));
    lines.push(kv_line("Vendor", display_opt(d.vendor.clone())));
    lines.push(kv_line("Model", display_opt(d.model.clone())));
    lines.push(kv_line("Serial", display_opt(d.serial.clone())));
    lines.push(kv_line("Firmware", display_opt(d.firmware.clone())));
    lines.push(kv_line("Capacity", d.capacity_human()));
    lines.push(kv_line("Type", d.disk_type.label()));
    lines.push(kv_line("Interface", d.interface.label()));
    if let Some(proto) = &s.protocol {
        lines.push(kv_line("Protocol", proto.clone()));
    }
    if let Some(rate) = s.rotation_rate.filter(|r| *r > 0) {
        lines.push(kv_line("Rotation", format!("{rate} rpm")));
    }
    if d.removable {
        lines.push(kv_line("Removable", "yes"));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("Health: ", bold()),
        Span::styled(
            format!(
                "{} {}",
                entry.health.status.symbol(),
                entry.health.status.label()
            ),
            status_style(entry.health.status, color),
        ),
    ]));
    for finding in &entry.health.findings {
        lines.push(Line::from(vec![
            Span::styled(
                format!("  [{}] ", finding.severity.as_str().to_uppercase()),
                severity_style(finding.severity, color),
            ),
            Span::raw(finding.message.clone()),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled("SMART", bold())));
    lines.push(kv_line(
        "Temperature",
        display_opt(s.temperature_c.map(|t| format!("{t} °C"))),
    ));
    lines.push(kv_line(
        "Power-on",
        display_opt(
            s.power_on_hours
                .map(|h| format!("{h} h ({})", format_hours(h))),
        ),
    ));
    lines.push(kv_line("Power cycles", display_opt(s.power_cycles)));
    lines.push(kv_line(
        "Start/stop",
        display_opt(s.attribute_raw(crate::smart::AttributeKind::StartStopCount)),
    ));
    lines.push(kv_line(
        "Overall",
        match s.overall_passed {
            Some(true) => "PASSED".to_string(),
            Some(false) => "FAILED".to_string(),
            None => "n/a".to_string(),
        },
    ));
    lines.push(kv_line("Reallocated", display_opt(s.reallocated_sectors())));
    lines.push(kv_line("Pending", display_opt(s.pending_sectors())));
    lines.push(kv_line(
        "Uncorrectable",
        display_opt(s.offline_uncorrectable()),
    ));
    lines.push(kv_line("UDMA CRC", display_opt(s.udma_crc_errors())));
    let wear = &entry.health.wear;
    if let Some(used) = wear.percentage_used {
        lines.push(kv_line("NVMe Percentage Used", format!("{used}%")));
    }
    lines.push(kv_line("SSD Lifetime Remaining", wear.lifetime_label()));
    lines.push(kv_line("SSD Wear Consumed", wear.wear_label()));
    lines.push(kv_line("Wear Source", wear.source.label().to_string()));
    if let Some(spare) = s.nvme_available_spare() {
        lines.push(kv_line("Available spare", format!("{spare}%")));
    }
    if let Some(errors) = s.nvme_media_errors() {
        lines.push(kv_line("Media errors", errors.to_string()));
    }
    lines.push(kv_line("Error log", display_opt(s.error_log_entries)));
    lines.push(kv_line(
        "Self-tests",
        display_opt(s.self_test_failures.map(|f| format!("{f} failed"))),
    ));

    if let Some(nvme) = &s.nvme {
        let warnings = nvme.critical_warnings();
        if !warnings.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                format!("NVMe critical warning: {}", warnings.join(", ")),
                status_style(HealthStatus::Critical, color),
            )));
        }
    }

    if !s.messages.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("Messages", bold())));
        for m in &s.messages {
            let style = match m.severity.as_str() {
                "error" => severity_style(Severity::Warning, color),
                "warning" => severity_style(Severity::Warning, color),
                "hint" => severity_style(Severity::Info, color),
                _ => dim(),
            };
            lines.push(Line::from(vec![
                Span::styled(format!("  [{}] ", m.severity), style),
                Span::raw(m.text.clone()),
            ]));
        }
    }

    if !entry.alerts.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("New alerts", bold())));
        for alert in &entry.alerts {
            lines.push(Line::from(vec![
                Span::styled(
                    format!("  [{}] ", alert.severity.as_str().to_uppercase()),
                    severity_style(alert.severity, color),
                ),
                Span::raw(alert.message.clone()),
            ]));
        }
    }
    lines
}

fn attribute_lines(entry: &DiskEntry, width: u16, app: &App) -> Vec<Line<'static>> {
    let color = app.config.ui.color;
    let mut lines: Vec<Line> = Vec::new();
    if !entry.smart.attributes.is_empty() {
        let name_width = if width >= 90 { 26usize } else { 18usize };
        let full = width >= 80;
        let mut header = format!("{:>3}  {:<name_width$} {:>4}", "ID", "NAME", "VAL");
        if full {
            header.push_str(&format!(" {:>4} {:>4}", "WST", "THR"));
        }
        header.push_str("  RAW");
        lines.push(Line::from(Span::styled(header, bold())));
        for a in &entry.smart.attributes {
            let raw = a
                .raw_string
                .clone()
                .or_else(|| a.raw_value.map(|v| v.to_string()))
                .unwrap_or_else(|| "n/a".into());
            let mut spans = vec![
                Span::styled(format!("{:>3}  ", a.id), dim()),
                Span::raw(format!("{:<name_width$} ", truncate(&a.name, name_width))),
                Span::raw(format!("{:>4}", display_opt(a.value))),
            ];
            if full {
                spans.push(Span::raw(format!(
                    " {:>4} {:>4}",
                    display_opt(a.worst),
                    display_opt(a.threshold)
                )));
            }
            spans.push(Span::raw(format!("  {raw}")));
            if a.failing {
                spans.push(Span::styled(
                    "  FAILING",
                    Style::default().fg(if color { Color::Red } else { Color::Reset }),
                ));
            } else if a.prefailure {
                spans.push(Span::styled("  prefail", dim()));
            }
            lines.push(Line::from(spans));
        }
    }
    if let Some(n) = &entry.smart.nvme {
        if !lines.is_empty() {
            lines.push(Line::from(""));
        }
        lines.push(Line::from(Span::styled("NVMe health log", bold())));
        lines.push(kv_line(
            "Critical warning",
            n.critical_warning
                .map(|b| {
                    let w = n.critical_warnings();
                    format!(
                        "0x{b:02x} ({})",
                        if w.is_empty() {
                            "none".to_string()
                        } else {
                            w.join(", ")
                        }
                    )
                })
                .unwrap_or_else(|| "n/a".into()),
        ));
        lines.push(kv_line(
            "Temperature",
            display_opt(n.temperature_c.map(|t| format!("{t} °C"))),
        ));
        lines.push(kv_line(
            "Avail. spare",
            display_opt(n.available_spare.map(|v| format!("{v}%"))),
        ));
        lines.push(kv_line(
            "Spare thresh.",
            display_opt(n.available_spare_threshold.map(|v| format!("{v}%"))),
        ));
        lines.push(kv_line(
            "Percentage used",
            display_opt(n.percentage_used.map(|v| format!("{v}%"))),
        ));
        lines.push(kv_line(
            "Data read",
            display_opt(n.data_read_bytes().map(crate::util::format_bytes)),
        ));
        lines.push(kv_line(
            "Data written",
            display_opt(n.data_written_bytes().map(crate::util::format_bytes)),
        ));
        lines.push(kv_line("Host reads", display_opt(n.host_read_commands)));
        lines.push(kv_line("Host writes", display_opt(n.host_write_commands)));
        lines.push(kv_line(
            "Controller busy",
            display_opt(n.controller_busy_minutes.map(|v| format!("{v} min"))),
        ));
        lines.push(kv_line("Power cycles", display_opt(n.power_cycles)));
        lines.push(kv_line("Power-on hours", display_opt(n.power_on_hours)));
        lines.push(kv_line("Unsafe shutdowns", display_opt(n.unsafe_shutdowns)));
        lines.push(kv_line("Media errors", display_opt(n.media_errors)));
        lines.push(kv_line(
            "Error log entries",
            display_opt(n.num_err_log_entries),
        ));
        lines.push(kv_line(
            "Warning temp time",
            display_opt(n.warning_temp_minutes.map(|v| format!("{v} min"))),
        ));
        lines.push(kv_line(
            "Critical comp. time",
            display_opt(n.critical_comp_minutes.map(|v| format!("{v} min"))),
        ));
    }
    if let Some(s) = &entry.smart.scsi {
        if !lines.is_empty() {
            lines.push(Line::from(""));
        }
        lines.push(Line::from(Span::styled("SCSI/SAS error counters", bold())));
        lines.push(kv_line(
            "Grown defect list",
            display_opt(s.grown_defect_list),
        ));
        lines.push(kv_line(
            "Uncorrected read",
            display_opt(s.read_uncorrected_errors),
        ));
        lines.push(kv_line(
            "Uncorrected write",
            display_opt(s.write_uncorrected_errors),
        ));
        lines.push(kv_line(
            "Uncorrected verify",
            display_opt(s.verify_uncorrected_errors),
        ));
        lines.push(kv_line(
            "Non-medium errors",
            display_opt(s.non_medium_errors),
        ));
    }
    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            "No SMART attributes available for this device.",
            dim(),
        )));
    }
    lines
}

fn render_history_tab(frame: &mut Frame, area: Rect, app: &App) {
    let entry = app.selected_entry().unwrap();
    let theme = theme_for(app.theme);
    let chunks = Layout::vertical([Constraint::Length(6), Constraint::Min(0)]).split(area);
    let temps: Vec<u64> = entry
        .temperature_history
        .iter()
        .map(|(_, t)| (*t).max(0) as u64)
        .collect();
    let (title, style) = if temps.is_empty() {
        (" Temperature history · no samples yet ".to_string(), dim())
    } else {
        let min = temps.iter().min().copied().unwrap_or(0);
        let max = temps.iter().max().copied().unwrap_or(0);
        (
            format!(
                " Temperature history · {} points · min {min}°C · max {max}°C ",
                temps.len()
            ),
            accent_style(&theme, app.config.ui.color),
        )
    };
    let spark = Sparkline::default()
        .block(
            Block::default()
                .borders(Borders::TOP)
                .border_style(border_style(&theme, app.config.ui.color))
                .title(title),
        )
        .data(temps)
        .style(style);
    frame.render_widget(spark, chunks[0]);

    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        format!(
            "{:<19} {:>6} {:>5} {:>8} {:>8} {:>6} {:>6}",
            "TIMESTAMP", "HEALTH", "TEMP", "REALLOC", "PENDING", "WEAR", "LIFE"
        ),
        bold(),
    )));
    if entry.samples.is_empty() {
        lines.push(Line::from(Span::styled(
            if app.history.is_some() {
                "No stored samples for this device yet."
            } else {
                "History is disabled or unavailable."
            },
            dim(),
        )));
    }
    for sample in &entry.samples {
        lines.push(Line::from(format!(
            "{:<19} {:>6} {:>5} {:>8} {:>8} {:>6} {:>6}",
            format_timestamp(sample.ts),
            sample.health.marker(),
            display_opt(sample.temperature_c),
            display_opt(sample.reallocated_sectors),
            display_opt(sample.pending_sectors),
            display_opt(sample.effective_wear_consumed()),
            display_opt(sample.effective_lifetime_remaining()),
        )));
    }
    frame.render_widget(
        Paragraph::new(Text::from(lines)).scroll((app.detail_scroll, 0)),
        chunks[1],
    );
}

fn render_appearance_tab(frame: &mut Frame, area: Rect, app: &App) {
    let theme = theme_for(app.theme);
    let color = app.config.ui.color;
    let accent = accent_style(&theme, color);
    let mut lines: Vec<Line> = vec![
        Line::from(Span::styled("Appearance", bold())),
        Line::from(""),
        Line::from(vec![
            Span::styled("Current theme: ", dim()),
            Span::styled(app.theme.label(), accent.add_modifier(Modifier::BOLD)),
        ]),
        Line::from(vec![
            Span::styled("Background:    ", dim()),
            Span::styled(if app.background_enabled { "on" } else { "off" }, bold()),
        ]),
        Line::from(""),
        Line::from(Span::styled("t / T   next / previous theme", accent)),
        Line::from(Span::styled("b       toggle the themed background", accent)),
        Line::from(Span::styled("m       mascot overlay", accent)),
        Line::from(""),
        Line::from(Span::styled("Themes", bold())),
    ];
    for name in crate::config::ThemeName::ALL {
        let t = theme_for(name);
        let current = name == app.theme;
        let marker = if current { "▶ " } else { "  " };
        let mut spans = vec![
            Span::styled(marker, accent),
            Span::styled(
                format!("{:<9}", name.label()),
                if current { bold() } else { Style::default() },
            ),
        ];
        if color {
            spans.push(Span::styled("██", Style::default().fg(t.accent)));
            spans.push(Span::styled("██", Style::default().fg(t.accent_alt)));
            if t.background != Color::Reset {
                spans.push(Span::styled("██", Style::default().fg(t.background)));
            }
        }
        lines.push(Line::from(spans));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Health colors stay green/yellow/red regardless of theme.",
        dim(),
    )));
    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .scroll((app.detail_scroll, 0))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn alert_lines(entry: &DiskEntry, app: &App) -> Vec<Line<'static>> {
    let color = app.config.ui.color;
    let mut lines: Vec<Line> = Vec::new();
    if entry.stored_alerts.is_empty() {
        lines.push(Line::from(Span::styled(
            "No alerts recorded for this device.",
            dim(),
        )));
    } else {
        for alert in &entry.stored_alerts {
            lines.push(Line::from(vec![
                Span::styled(format!("{} ", format_timestamp(alert.ts)), dim()),
                Span::styled(
                    format!("[{}] ", alert.severity.as_str().to_uppercase()),
                    severity_style(alert.severity, color),
                ),
                Span::raw(alert.message.clone()),
            ]));
        }
    }
    lines
}

fn render_help(frame: &mut Frame, area: Rect, app: &App) {
    let theme = theme_for(app.theme);
    let rect = centered_rect(72, 72, area);
    frame.render_widget(Clear, rect);
    let keys = [
        ("q / Ctrl+C", "quit"),
        ("? / F1", "toggle this help"),
        ("m", "toggle the mascot overlay"),
        ("t / T", "next / previous color theme"),
        ("b", "toggle the themed background"),
        ("↑ ↓ / k j", "select a disk"),
        ("g / G", "first / last disk"),
        ("Tab / ← →", "cycle detail tabs"),
        (
            "1 2 3 4 5",
            "overview / attributes / history / alerts / theme",
        ),
        ("/", "search (Enter apply, Esc clear)"),
        ("f", "cycle filter: all / problems / good"),
        ("r", "refresh now"),
        ("a", "toggle auto-refresh"),
        ("+ / -", "increase / decrease interval"),
        ("PgUp / PgDn", "scroll the detail pane"),
        ("y", "copy selected summary (OSC 52)"),
    ];
    let key_style = accent_style(&theme, app.config.ui.color);
    let mut lines: Vec<Line> = keys
        .iter()
        .map(|(key, action)| {
            Line::from(vec![
                Span::styled(format!("{:<14}", key), key_style),
                Span::raw(*action),
            ])
        })
        .collect();
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "DiskScope is read-only: it never writes to disks or changes device settings.",
        dim(),
    )));
    lines.push(Line::from(Span::styled(
        "Colors: green = OK, yellow = warning, red = critical, gray = unavailable.",
        dim(),
    )));
    let paragraph = Paragraph::new(Text::from(lines))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(theme.accent))
                .title(" Help · ? or Esc to close "),
        )
        .wrap(Wrap { trim: false });
    frame.render_widget(paragraph, rect);
}

fn mascot_quip(app: &App) -> &'static str {
    if app
        .entries
        .iter()
        .any(|e| e.health.status == HealthStatus::Critical)
    {
        "A disk needs attention... backup first!"
    } else if app
        .entries
        .iter()
        .any(|e| e.health.status == HealthStatus::Warning)
    {
        "Something looks unstable. Check the warnings."
    } else if app.entries.is_empty() {
        "No disks? Where are we?!"
    } else {
        "All disks look healthy ✧"
    }
}

fn render_mascot(frame: &mut Frame, area: Rect, app: &App) {
    let theme = theme_for(app.theme);
    let rect = centered_rect(76, 78, area);
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(format!(" {} mascot · m/Esc to close ", app.theme.label()));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let mut lines: Vec<Line> = app
        .mascot_art()
        .into_iter()
        .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.accent_alt))))
        .collect();
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        mascot_quip(app),
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        "custom art: ui.mascot_file",
        dim(),
    )));
    let paragraph = Paragraph::new(Text::from(lines))
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true });
    frame.render_widget(paragraph, inner);
}

fn render_footer(frame: &mut Frame, area: Rect, app: &App) {
    let keys = "q quit  ? help  m mascot  t theme  b bg  r refresh  a auto  / search  f filter  Tab tabs  PgUp/PgDn scroll  y copy";
    let text = if app.search_active {
        format!("Search: {}█   Enter apply · Esc cancel", app.search)
    } else if !app.search.is_empty() {
        format!("Search: {}   (/ edit · Esc clear)   {keys}", app.search)
    } else if let Some(status) = &app.status {
        format!("{status}   │   {keys}")
    } else {
        keys.to_string()
    };
    frame.render_widget(Paragraph::new(text).style(dim()), area);
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::vertical([Constraint::Percentage(percent_y)])
        .flex(Flex::Center)
        .split(area);
    let horizontal = Layout::horizontal([Constraint::Percentage(percent_x)])
        .flex(Flex::Center)
        .split(vertical[0]);
    horizontal[0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::health::HealthStatus;
    use crate::tui::app::App;
    use ratatui::{backend::TestBackend, Terminal};

    fn app_with_entries() -> App {
        let mut app = App::new(Config::default());
        app.entries = vec![
            crate::tui::app::tests::test_entry("/dev/sda", "Samsung SSD", HealthStatus::Good),
            crate::tui::app::tests::test_entry("/dev/sdb", "Seagate HDD", HealthStatus::Warning),
        ];
        app
    }

    fn buffer_text(app: &App, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    #[test]
    fn dashboard_renders_header_disks_and_details() {
        let app = app_with_entries();
        let text = buffer_text(&app, 120, 40);
        assert!(text.contains("DiskScope"));
        assert!(text.contains("/dev/sda"));
        assert!(text.contains("/dev/sdb"));
        assert!(text.contains("Overview"));
        assert!(text.contains("Health"));
        assert!(text.contains("Samsung SSD"));
    }

    #[test]
    fn compact_layout_renders_on_small_terminal() {
        let app = app_with_entries();
        let text = buffer_text(&app, 60, 20);
        assert!(text.contains("DiskScope"));
        assert!(text.contains("/dev/sda"));
        // Details are stacked below the list but still present.
        assert!(text.contains("Overview"));
    }

    #[test]
    fn attributes_tab_renders_raw_values() {
        let mut app = app_with_entries();
        app.tab = DetailTab::Attributes;
        let text = buffer_text(&app, 120, 40);
        assert!(text.contains("Reallocated"));
        assert!(text.contains("RAW"));
    }

    #[test]
    fn history_tab_renders_sparkline_title() {
        let mut app = app_with_entries();
        app.tab = DetailTab::History;
        let text = buffer_text(&app, 120, 40);
        assert!(text.contains("Temperature history"));
        assert!(text.contains("TIMESTAMP"));
    }

    #[test]
    fn crucial_wear_is_rendered_as_lifetime_and_consumed() {
        let mut app = app_with_entries();
        {
            let entry = &mut app.entries[0];
            entry.device.model = Some("CT240BX500SSD1".into());
            entry.smart.model_name = Some("CT240BX500SSD1".into());
            entry.smart.attributes = vec![crate::smart::SmartAttribute {
                id: 202,
                name: "Percent_Lifetime_Remain".into(),
                kind: crate::smart::AttributeKind::PercentLifetimeRemain,
                value: Some(98),
                worst: Some(98),
                threshold: Some(1),
                raw_value: Some(2),
                raw_string: Some("2".into()),
                prefailure: false,
                failing: false,
            }];
            entry.health.wear = crate::wear::WearAssessment::from_smart(&entry.smart);
        }
        let text = buffer_text(&app, 120, 40);
        assert!(text.contains("SSD Lifetime Remaining"), "{text}");
        assert!(text.contains("98%"), "{text}");
        assert!(text.contains("SSD Wear Consumed"), "{text}");
        assert!(text.contains("2%"), "{text}");
        assert!(!text.contains("CRIT"), "no false critical: {text}");
    }

    #[test]
    fn unknown_wear_is_rendered_na_not_zero() {
        let app = app_with_entries();
        let text = buffer_text(&app, 120, 40);
        assert!(text.contains("SSD Lifetime Remaining"), "{text}");
        assert!(text.contains("N/A"), "{text}");
    }

    #[test]
    fn help_overlay_is_rendered() {
        let mut app = app_with_entries();
        app.help_visible = true;
        let text = buffer_text(&app, 120, 40);
        assert!(text.contains("toggle this help"));
        assert!(text.contains("read-only"));
    }

    #[test]
    fn mascot_overlay_renders_art_and_quip() {
        let mut app = app_with_entries();
        app.mascot_visible = true;
        let text = buffer_text(&app, 120, 40);
        assert!(text.contains("mascot"), "{text}");
        assert!(text.contains("Something looks unstable"), "{text}");
    }

    fn cells(app: &App) -> Vec<(String, Color, Color)> {
        let backend = TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| (c.symbol().to_string(), c.fg, c.bg))
            .collect()
    }

    #[test]
    fn aoi_theme_applies_accent_and_background() {
        let mut app = app_with_entries();
        app.theme = crate::config::ThemeName::Aoi;
        let theme = crate::tui::theme::theme_for(app.theme);
        let cells = cells(&app);
        assert!(cells.iter().any(|(_, fg, _)| *fg == theme.accent));
        assert!(cells.iter().any(|(_, _, bg)| *bg == theme.background));
    }

    #[test]
    fn no_color_mode_does_not_apply_theme_background() {
        let mut app = app_with_entries();
        app.theme = crate::config::ThemeName::Aoi;
        app.config.ui.color = false;
        let theme = crate::tui::theme::theme_for(app.theme);
        let cells = cells(&app);
        assert!(!cells.iter().any(|(_, _, bg)| *bg == theme.background));
    }

    #[test]
    fn background_can_be_disabled_at_runtime() {
        let mut app = app_with_entries();
        app.theme = crate::config::ThemeName::Aoi;
        app.background_enabled = false;
        let theme = crate::tui::theme::theme_for(app.theme);
        let cells = cells(&app);
        assert!(!cells.iter().any(|(_, _, bg)| *bg == theme.background));
    }

    #[test]
    fn appearance_tab_lists_themes_and_background_state() {
        let mut app = app_with_entries();
        app.tab = DetailTab::Appearance;
        let text = buffer_text(&app, 120, 40);
        assert!(text.contains("Current theme"), "{text}");
        assert!(text.contains("Background"), "{text}");
        assert!(text.contains("Themes"), "{text}");
        for theme in crate::config::ThemeName::ALL {
            assert!(text.contains(theme.label()), "missing {theme:?}: {text}");
        }
    }

    #[test]
    fn appearance_tab_works_without_any_disk() {
        let mut app = App::new(Config::default());
        app.tab = DetailTab::Appearance;
        let text = buffer_text(&app, 120, 40);
        assert!(text.contains("Current theme"), "{text}");
        assert!(!text.contains("No disk selected"), "{text}");
    }

    #[test]
    fn empty_device_list_renders_message() {
        let app = App::new(Config::default());
        let text = buffer_text(&app, 100, 30);
        assert!(text.contains("No disks detected"));
        assert!(text.contains("No disk selected"));
    }
}
