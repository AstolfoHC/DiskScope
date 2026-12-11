//! TUI state machine: navigation, filtering, auto-refresh, lazy history.
//! Rendering lives in `ui.rs`; no SMART parsing happens here.

use crate::alerts::Alert;
use crate::config::{Config, ThemeName};
use crate::device::{detect_devices, DetectOptions, DeviceInfo};
use crate::health::{self, HealthAssessment, HealthStatus};
use crate::history::{History, Sample, StoredAlert};
use crate::smart::{enrich_device, SmartData, SmartReader, SystemRunner};
use crate::util::now_unix;
use base64::Engine;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::io::Write;
use std::time::{Duration, Instant};

use super::theme::theme_for;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailTab {
    Overview,
    Attributes,
    History,
    Alerts,
    Appearance,
}

impl DetailTab {
    pub const ALL: [DetailTab; 5] = [
        DetailTab::Overview,
        DetailTab::Attributes,
        DetailTab::History,
        DetailTab::Alerts,
        DetailTab::Appearance,
    ];

    pub fn index(self) -> usize {
        match self {
            DetailTab::Overview => 0,
            DetailTab::Attributes => 1,
            DetailTab::History => 2,
            DetailTab::Alerts => 3,
            DetailTab::Appearance => 4,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            DetailTab::Overview => "Overview",
            DetailTab::Attributes => "Attributes",
            DetailTab::History => "History",
            DetailTab::Alerts => "Alerts",
            DetailTab::Appearance => "Theme",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Problems,
    Good,
}

impl Filter {
    fn next(self) -> Self {
        match self {
            Filter::All => Filter::Problems,
            Filter::Problems => Filter::Good,
            Filter::Good => Filter::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "all",
            Filter::Problems => "problems",
            Filter::Good => "good",
        }
    }
}

/// One inspected device plus cached history.
#[derive(Debug, Clone)]
pub struct DiskEntry {
    pub device: DeviceInfo,
    pub smart: SmartData,
    pub health: HealthAssessment,
    pub alerts: Vec<Alert>,
    pub temperature_history: Vec<(i64, i64)>,
    pub samples: Vec<Sample>,
    pub stored_alerts: Vec<StoredAlert>,
}

pub struct App {
    pub config: Config,
    pub entries: Vec<DiskEntry>,
    pub selected: usize,
    pub tab: DetailTab,
    pub filter: Filter,
    pub search: String,
    pub search_active: bool,
    pub auto_refresh: bool,
    pub interval: Duration,
    pub last_refresh: Instant,
    pub last_refresh_wall: i64,
    pub status: Option<String>,
    pub should_quit: bool,
    pub help_visible: bool,
    pub mascot_visible: bool,
    pub theme: ThemeName,
    pub background_enabled: bool,
    pub custom_mascot: Option<Vec<String>>,
    pub detail_scroll: u16,
    pub history: Option<History>,
}

impl App {
    pub fn new(config: Config) -> Self {
        let interval = Duration::from_secs(config.refresh_interval_secs.max(1));
        let theme = config.ui.theme;
        let background_enabled = config.ui.background;
        let mut app = Self {
            config,
            entries: Vec::new(),
            selected: 0,
            tab: DetailTab::Overview,
            filter: Filter::All,
            search: String::new(),
            search_active: false,
            auto_refresh: true,
            interval,
            last_refresh: Instant::now(),
            last_refresh_wall: now_unix(),
            status: None,
            should_quit: false,
            help_visible: false,
            mascot_visible: false,
            theme,
            background_enabled,
            custom_mascot: None,
            detail_scroll: 0,
            history: None,
        };
        app.load_custom_mascot();
        app
    }

    fn load_custom_mascot(&mut self) {
        let Some(path) = self.config.ui.mascot_file.clone() else {
            return;
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let lines: Vec<String> = text.lines().map(|l| l.trim_end().to_string()).collect();
                if lines.iter().all(|l| l.trim().is_empty()) {
                    self.status = Some(format!("Mascot file {} is empty", path.display()));
                } else {
                    self.custom_mascot = Some(lines);
                }
            }
            Err(e) => {
                self.status = Some(format!("Cannot read mascot file {}: {e}", path.display()));
            }
        }
    }

    /// ASCII art for the mascot overlay: user file when configured, otherwise
    /// the active theme's built-in art.
    pub fn mascot_art(&self) -> Vec<String> {
        match &self.custom_mascot {
            Some(lines) => lines.clone(),
            None => theme_for(self.theme)
                .mascot
                .iter()
                .map(|l| l.to_string())
                .collect(),
        }
    }

    /// Open the XDG history database (optional, errors are surfaced in the UI).
    pub fn open_history(&mut self) {
        match History::open_default(&self.config) {
            Ok(Some(mut h)) => {
                if let Err(e) = h.prune(self.config.history.retention_days, now_unix()) {
                    self.status = Some(format!("History pruning failed: {e}"));
                }
                self.history = Some(h);
            }
            Ok(None) => {}
            Err(e) => self.status = Some(format!("History unavailable: {e}")),
        }
    }

    /// Re-detect devices, read SMART data, assess health and record samples.
    pub fn refresh(&mut self) {
        let selected_key = self.selected_entry().map(|e| e.device.key());
        let (entries, error) = collect_entries(&self.config, &mut self.history);
        self.entries = entries;
        self.last_refresh = Instant::now();
        self.last_refresh_wall = now_unix();
        self.status = error;
        self.restore_selection(selected_key);
        self.load_selected_history();
    }

    fn restore_selection(&mut self, key: Option<String>) {
        let count = self.visible_count();
        if count == 0 {
            self.selected = 0;
            return;
        }
        if let Some(key) = key {
            let visible = self.visible_indices();
            if let Some(pos) = visible
                .iter()
                .position(|i| self.entries[*i].device.key() == key)
            {
                self.selected = pos;
                return;
            }
        }
        self.selected = self.selected.min(count - 1);
    }

    pub fn visible_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| self.entry_matches(e))
            .map(|(i, _)| i)
            .collect()
    }

    pub fn visible_entries(&self) -> Vec<&DiskEntry> {
        self.visible_indices()
            .into_iter()
            .map(|i| &self.entries[i])
            .collect()
    }

    pub fn visible_count(&self) -> usize {
        self.visible_indices().len()
    }

    fn entry_matches(&self, entry: &DiskEntry) -> bool {
        if self.config.ui.hide_unknown && !entry.smart.available {
            return false;
        }
        let filter_ok = match self.filter {
            Filter::All => true,
            Filter::Problems => matches!(
                entry.health.status,
                HealthStatus::Warning | HealthStatus::Critical
            ),
            Filter::Good => entry.health.status == HealthStatus::Good,
        };
        if !filter_ok {
            return false;
        }
        if self.search.is_empty() {
            return true;
        }
        let q = self.search.to_ascii_lowercase();
        let fields = [
            entry.device.path.to_string_lossy().to_string(),
            entry.device.name.clone(),
            entry.device.display_name(),
            entry.device.serial.clone().unwrap_or_default(),
            entry.device.vendor.clone().unwrap_or_default(),
            entry.device.model.clone().unwrap_or_default(),
        ];
        fields.iter().any(|f| f.to_ascii_lowercase().contains(&q))
    }

    pub fn selected_entry(&self) -> Option<&DiskEntry> {
        let visible = self.visible_indices();
        if visible.is_empty() {
            return None;
        }
        let idx = self.selected.min(visible.len() - 1);
        Some(&self.entries[visible[idx]])
    }

    fn selected_entry_index(&self) -> Option<usize> {
        let visible = self.visible_indices();
        if visible.is_empty() {
            None
        } else {
            Some(visible[self.selected.min(visible.len() - 1)])
        }
    }

    /// Load samples and stored alerts for the selected disk (lazy, on demand).
    pub fn load_selected_history(&mut self) {
        let Some(idx) = self.selected_entry_index() else {
            return;
        };
        let key = self.entries[idx].device.key();
        let (samples, alerts) = if let Some(h) = &self.history {
            (
                h.samples(&key, 50).unwrap_or_default(),
                h.alerts_for(Some(&key), 50).unwrap_or_default(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        let entry = &mut self.entries[idx];
        entry.samples = samples;
        entry.stored_alerts = alerts;
    }

    fn move_selection(&mut self, delta: isize) {
        let count = self.visible_count();
        if count == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(count - 1) as isize;
        self.selected = (current + delta).clamp(0, count as isize - 1) as usize;
        self.detail_scroll = 0;
        self.load_selected_history();
    }

    fn cycle_filter(&mut self) {
        self.filter = self.filter.next();
        self.selected = 0;
        self.detail_scroll = 0;
        self.load_selected_history();
    }

    fn select_tab(&mut self, tab: DetailTab) {
        if self.tab != tab {
            self.tab = tab;
            self.detail_scroll = 0;
            if matches!(tab, DetailTab::History | DetailTab::Alerts) {
                self.load_selected_history();
            }
        }
    }

    fn cycle_tab(&mut self, delta: isize) {
        let all = DetailTab::ALL;
        let cur = self.tab.index() as isize;
        let next = (cur + delta).rem_euclid(all.len() as isize) as usize;
        self.select_tab(all[next]);
    }

    fn copy_selected(&mut self) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let text = format!(
            "{} {} | serial={} | health={} | temp={} | model={}",
            entry.device.path.display(),
            entry.device.display_name(),
            entry.device.serial.clone().unwrap_or_else(|| "n/a".into()),
            entry.health.status.label(),
            entry
                .smart
                .temperature_c
                .map(|t| format!("{t}C"))
                .unwrap_or_else(|| "n/a".into()),
            entry.device.model.clone().unwrap_or_else(|| "n/a".into()),
        );
        let encoded = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
        // OSC 52 works locally and over SSH without X11.
        let mut stdout = std::io::stdout();
        let _ = write!(stdout, "\x1b]52;c;{encoded}\x07");
        let _ = stdout.flush();
        self.status = Some("Device summary copied (OSC 52 clipboard)".to_string());
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && matches!(key.code, KeyCode::Char('c')) {
            self.should_quit = true;
            return;
        }
        if self.help_visible {
            if matches!(
                key.code,
                KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::F(1)
            ) {
                self.help_visible = false;
            }
            return;
        }
        if self.mascot_visible {
            if matches!(
                key.code,
                KeyCode::Esc | KeyCode::Char('m') | KeyCode::Char('q')
            ) {
                self.mascot_visible = false;
            }
            return;
        }
        if self.search_active {
            match key.code {
                KeyCode::Enter => self.search_active = false,
                KeyCode::Esc => {
                    self.search.clear();
                    self.search_active = false;
                    self.selected = 0;
                    self.load_selected_history();
                }
                KeyCode::Backspace => {
                    self.search.pop();
                    self.selected = 0;
                    self.load_selected_history();
                }
                KeyCode::Char(c) => {
                    self.search.push(c);
                    self.selected = 0;
                    self.load_selected_history();
                }
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Esc => {
                if self.search.is_empty() {
                    self.should_quit = true;
                } else {
                    self.search.clear();
                    self.selected = 0;
                    self.load_selected_history();
                }
            }
            KeyCode::Char('?') | KeyCode::F(1) => self.help_visible = true,
            KeyCode::Char('m') => self.mascot_visible = true,
            KeyCode::Char('t') => {
                self.theme = self.theme.next();
                self.status = Some(format!("Theme: {}", self.theme.label()));
            }
            KeyCode::Char('T') => {
                self.theme = self.theme.previous();
                self.status = Some(format!("Theme: {}", self.theme.label()));
            }
            KeyCode::Char('b') => {
                self.background_enabled = !self.background_enabled;
                self.status = Some(format!(
                    "Themed background {}",
                    if self.background_enabled {
                        "enabled"
                    } else {
                        "disabled"
                    }
                ));
            }
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Char('g') => {
                self.selected = 0;
                self.detail_scroll = 0;
                self.load_selected_history();
            }
            KeyCode::Char('G') => {
                self.selected = self.visible_count().saturating_sub(1);
                self.detail_scroll = 0;
                self.load_selected_history();
            }
            KeyCode::Char('/') => self.search_active = true,
            KeyCode::Char('f') => self.cycle_filter(),
            KeyCode::Char('r') => self.refresh(),
            KeyCode::Char('a') => {
                self.auto_refresh = !self.auto_refresh;
                self.status = Some(format!(
                    "Auto-refresh {}",
                    if self.auto_refresh {
                        "enabled"
                    } else {
                        "paused"
                    }
                ));
            }
            KeyCode::Char('+') | KeyCode::Char('=') => {
                self.interval = self.interval.saturating_add(Duration::from_secs(1));
            }
            KeyCode::Char('-') => {
                let secs = self.interval.as_secs().saturating_sub(1).max(1);
                self.interval = Duration::from_secs(secs);
            }
            KeyCode::Char('y') => self.copy_selected(),
            KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') => self.cycle_tab(1),
            KeyCode::BackTab | KeyCode::Left | KeyCode::Char('h') => self.cycle_tab(-1),
            KeyCode::Char('1') => self.select_tab(DetailTab::Overview),
            KeyCode::Char('2') => self.select_tab(DetailTab::Attributes),
            KeyCode::Char('3') => self.select_tab(DetailTab::History),
            KeyCode::Char('4') => self.select_tab(DetailTab::Alerts),
            KeyCode::Char('5') => self.select_tab(DetailTab::Appearance),
            KeyCode::PageDown => self.detail_scroll = self.detail_scroll.saturating_add(10),
            KeyCode::PageUp => self.detail_scroll = self.detail_scroll.saturating_sub(10),
            KeyCode::Home => self.detail_scroll = 0,
            _ => {}
        }
    }

    /// Trigger an automatic refresh when due.
    pub fn tick(&mut self) {
        if self.auto_refresh && self.last_refresh.elapsed() >= self.interval {
            self.refresh();
        }
    }

    /// How long the event loop may wait before redrawing.
    pub fn poll_timeout(&self) -> Duration {
        if self.auto_refresh {
            self.interval
                .saturating_sub(self.last_refresh.elapsed())
                .max(Duration::from_millis(50))
        } else {
            Duration::from_secs(3600)
        }
    }
}

/// Detect and inspect every device; records samples when history is open.
fn collect_entries(
    config: &Config,
    history: &mut Option<History>,
) -> (Vec<DiskEntry>, Option<String>) {
    let devices = detect_devices(&DetectOptions::default());
    let reader = SmartReader::new(SystemRunner);
    let mut entries = Vec::with_capacity(devices.len());
    let mut history_error = None;
    for dev in devices {
        let smart = reader.read(&dev);
        let mut device = dev;
        enrich_device(&mut device, &smart);
        let health = health::assess(&smart, &config.thresholds);
        let mut alerts = Vec::new();
        if let Some(h) = history.as_mut() {
            match h.record_throttled(
                &device,
                &smart,
                &health,
                &config.thresholds,
                now_unix(),
                config.history.min_interval_secs,
            ) {
                Ok(Some(outcome)) => alerts = outcome.alerts,
                Ok(None) => {}
                Err(e) => history_error = Some(format!("History error: {e}")),
            }
        }
        let temperature_history = history
            .as_ref()
            .and_then(|h| {
                h.temperature_series(&device.key(), config.ui.history_points)
                    .ok()
            })
            .unwrap_or_default();
        entries.push(DiskEntry {
            device,
            smart,
            health,
            alerts,
            temperature_history,
            samples: Vec::new(),
            stored_alerts: Vec::new(),
        });
    }
    (entries, history_error)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::device::{DiskType, Interface};
    use crate::health::{HealthStatus, Severity};
    use crate::smart::{SmartAttribute, SmartSource};
    use crossterm::event::KeyEvent;

    pub(crate) fn test_entry(path: &str, model: &str, status: HealthStatus) -> DiskEntry {
        DiskEntry {
            device: DeviceInfo {
                path: path.into(),
                name: path.trim_start_matches("/dev/").to_string(),
                vendor: Some("Test".into()),
                model: Some(model.into()),
                serial: Some(format!("SER-{model}")),
                firmware: Some("FW1".into()),
                capacity_bytes: Some(500_000_000_000),
                disk_type: DiskType::Ssd,
                interface: Interface::Sata,
                removable: false,
                rotational: Some(false),
                sysfs_path: None,
                smart_type: None,
            },
            smart: SmartData {
                source: SmartSource::Smartctl,
                available: true,
                overall_passed: Some(status != HealthStatus::Critical),
                temperature_c: Some(35),
                power_on_hours: Some(1234),
                attributes: vec![SmartAttribute {
                    id: 5,
                    name: "Reallocated_Sector_Ct".into(),
                    kind: crate::smart::AttributeKind::ReallocatedSectors,
                    value: Some(100),
                    worst: Some(100),
                    threshold: Some(10),
                    raw_value: Some(0),
                    raw_string: Some("0".into()),
                    prefailure: true,
                    failing: false,
                }],
                ..Default::default()
            },
            health: HealthAssessment {
                status,
                findings: if status == HealthStatus::Good {
                    vec![]
                } else {
                    vec![crate::health::Finding {
                        severity: Severity::Warning,
                        code: "test".into(),
                        message: "test finding".into(),
                    }]
                },
                wear: Default::default(),
            },
            alerts: Vec::new(),
            temperature_history: vec![(1, 30), (2, 32), (3, 35)],
            samples: Vec::new(),
            stored_alerts: Vec::new(),
        }
    }

    fn app_with(entries: Vec<DiskEntry>) -> App {
        let mut app = App::new(Config::default());
        app.entries = entries;
        app
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn navigation_clamps_and_switches_selection() {
        let mut app = app_with(vec![
            test_entry("/dev/sda", "A", HealthStatus::Good),
            test_entry("/dev/sdb", "B", HealthStatus::Warning),
        ]);
        assert_eq!(app.selected_entry().unwrap().device.name, "sda");
        app.handle_key(key(KeyCode::Down));
        assert_eq!(app.selected_entry().unwrap().device.name, "sdb");
        app.handle_key(key(KeyCode::Down));
        assert_eq!(app.selected_entry().unwrap().device.name, "sdb");
        app.handle_key(key(KeyCode::Up));
        assert_eq!(app.selected_entry().unwrap().device.name, "sda");
        app.handle_key(key(KeyCode::Char('G')));
        assert_eq!(app.selected_entry().unwrap().device.name, "sdb");
        app.handle_key(key(KeyCode::Char('g')));
        assert_eq!(app.selected_entry().unwrap().device.name, "sda");
    }

    #[test]
    fn filter_problems_hides_good_disks() {
        let mut app = app_with(vec![
            test_entry("/dev/sda", "A", HealthStatus::Good),
            test_entry("/dev/sdb", "B", HealthStatus::Warning),
        ]);
        app.handle_key(key(KeyCode::Char('f')));
        assert_eq!(app.filter, Filter::Problems);
        assert_eq!(app.visible_count(), 1);
        assert_eq!(app.selected_entry().unwrap().device.name, "sdb");
        app.handle_key(key(KeyCode::Char('f')));
        assert_eq!(app.filter, Filter::Good);
        assert_eq!(app.visible_count(), 1);
        assert_eq!(app.selected_entry().unwrap().device.name, "sda");
    }

    #[test]
    fn search_filters_by_model_and_path() {
        let mut app = app_with(vec![
            test_entry("/dev/sda", "Samsung", HealthStatus::Good),
            test_entry("/dev/sdb", "Seagate", HealthStatus::Good),
        ]);
        app.handle_key(key(KeyCode::Char('/')));
        assert!(app.search_active);
        for c in "sea".chars() {
            app.handle_key(key(KeyCode::Char(c)));
        }
        app.handle_key(key(KeyCode::Enter));
        assert!(!app.search_active);
        assert_eq!(app.search, "sea");
        assert_eq!(app.visible_count(), 1);
        assert_eq!(app.selected_entry().unwrap().device.name, "sdb");
        app.handle_key(key(KeyCode::Char('/')));
        app.handle_key(key(KeyCode::Esc));
        assert!(app.search.is_empty());
        assert_eq!(app.visible_count(), 2);
    }

    #[test]
    fn tabs_cycle_and_shortcuts_select() {
        let mut app = app_with(vec![test_entry("/dev/sda", "A", HealthStatus::Good)]);
        assert_eq!(app.tab, DetailTab::Overview);
        app.handle_key(key(KeyCode::Tab));
        assert_eq!(app.tab, DetailTab::Attributes);
        app.handle_key(key(KeyCode::Char('4')));
        assert_eq!(app.tab, DetailTab::Alerts);
        app.handle_key(key(KeyCode::BackTab));
        assert_eq!(app.tab, DetailTab::History);
        app.handle_key(key(KeyCode::Char('5')));
        assert_eq!(app.tab, DetailTab::Appearance);
        app.handle_key(key(KeyCode::Tab));
        assert_eq!(app.tab, DetailTab::Overview, "5 tabs wrap around");
    }

    #[test]
    fn help_overlay_blocks_other_keys() {
        let mut app = app_with(vec![test_entry("/dev/sda", "A", HealthStatus::Good)]);
        app.handle_key(key(KeyCode::Char('?')));
        assert!(app.help_visible);
        // While help is open, disk navigation keys are swallowed.
        app.handle_key(key(KeyCode::Down));
        assert_eq!(app.selected, 0);
        // q closes help but does not quit.
        app.handle_key(key(KeyCode::Char('q')));
        assert!(!app.help_visible);
        assert!(!app.should_quit);
        app.handle_key(key(KeyCode::Char('?')));
        app.handle_key(key(KeyCode::Esc));
        assert!(!app.help_visible);
        app.handle_key(key(KeyCode::Char('q')));
        assert!(app.should_quit);
    }

    #[test]
    fn interval_can_be_adjusted() {
        let mut app = app_with(vec![]);
        assert_eq!(app.interval.as_secs(), 5);
        app.handle_key(key(KeyCode::Char('+')));
        assert_eq!(app.interval.as_secs(), 6);
        app.handle_key(key(KeyCode::Char('-')));
        app.handle_key(key(KeyCode::Char('-')));
        assert_eq!(app.interval.as_secs(), 4);
    }

    #[test]
    fn auto_refresh_toggles() {
        let mut app = app_with(vec![]);
        assert!(app.auto_refresh);
        app.handle_key(key(KeyCode::Char('a')));
        assert!(!app.auto_refresh);
        assert_eq!(app.poll_timeout(), Duration::from_secs(3600));
    }

    #[test]
    fn mascot_overlay_and_theme_cycle_keys() {
        let mut app = app_with(vec![]);
        assert_eq!(app.theme, ThemeName::Default);
        assert!(app.background_enabled);
        app.handle_key(key(KeyCode::Char('t')));
        assert_eq!(app.theme, ThemeName::Aoi);
        app.handle_key(key(KeyCode::Char('b')));
        assert!(!app.background_enabled);
        app.handle_key(key(KeyCode::Char('b')));
        assert!(app.background_enabled);
        app.handle_key(key(KeyCode::Char('T')));
        assert_eq!(app.theme, ThemeName::Default);
        app.handle_key(key(KeyCode::Char('m')));
        assert!(app.mascot_visible);
        // Keys are swallowed while the mascot overlay is open.
        app.handle_key(key(KeyCode::Char('t')));
        assert_eq!(app.theme, ThemeName::Default);
        app.handle_key(key(KeyCode::Char('m')));
        assert!(!app.mascot_visible);
    }

    #[test]
    fn custom_mascot_file_is_loaded() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("mascot.txt");
        std::fs::write(&path, "CUSTOM\nART\n").unwrap();
        let mut config = Config::default();
        config.ui.mascot_file = Some(path);
        let app = App::new(config);
        assert_eq!(
            app.mascot_art(),
            vec!["CUSTOM".to_string(), "ART".to_string()]
        );
    }

    #[test]
    fn hide_unknown_respects_config() {
        let mut entry = test_entry("/dev/sda", "A", HealthStatus::Unknown);
        entry.smart.available = false;
        let mut app = app_with(vec![entry]);
        assert_eq!(app.visible_count(), 1);
        app.config.ui.hide_unknown = true;
        assert_eq!(app.visible_count(), 0);
    }
}
