//! XDG configuration handling with validation and documented defaults.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("cannot read configuration {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid TOML in {path}: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("invalid configuration: {0}")]
    Invalid(String),
    #[error("cannot write configuration {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
}

/// Thresholds used by the health analyzer and the alert engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Thresholds {
    /// Temperature (°C) above which a warning is reported.
    pub temperature_warning_c: i64,
    /// Temperature (°C) above which a critical condition is reported.
    pub temperature_critical_c: i64,
    /// Reallocated sector count that triggers an alert.
    pub reallocated_warning: u64,
    /// Pending sector count that triggers an alert.
    pub pending_warning: u64,
    /// NVMe media/data-integrity errors that trigger an alert.
    pub nvme_media_errors_warning: u64,
    /// SSD wear percentage that triggers a warning.
    pub wear_warning_percent: u8,
    /// SSD wear percentage that triggers a critical condition.
    pub wear_critical_percent: u8,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            temperature_warning_c: 50,
            temperature_critical_c: 60,
            reallocated_warning: 1,
            pending_warning: 1,
            nvme_media_errors_warning: 1,
            wear_warning_percent: 80,
            wear_critical_percent: 95,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryConfig {
    pub enabled: bool,
    /// Samples older than this are pruned. 0 disables pruning.
    pub retention_days: u32,
    /// Minimum delay between two recorded samples (0 = record every refresh).
    /// Keeps the database small when the TUI refreshes every few seconds.
    pub min_interval_secs: u64,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            retention_days: 180,
            min_interval_secs: 300,
        }
    }
}

/// Visual theme of the TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeName {
    #[default]
    Default,
    Aoi,
    Sakura,
    Midnight,
}

impl ThemeName {
    pub const ALL: [ThemeName; 4] = [
        ThemeName::Default,
        ThemeName::Aoi,
        ThemeName::Sakura,
        ThemeName::Midnight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ThemeName::Default => "default",
            ThemeName::Aoi => "aoi",
            ThemeName::Sakura => "sakura",
            ThemeName::Midnight => "midnight",
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn previous(self) -> Self {
        let idx = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub color: bool,
    /// Force the compact single-pane layout.
    pub compact: bool,
    /// Hide devices for which no SMART data is available.
    pub hide_unknown: bool,
    /// Number of history points drawn in the TUI sparkline.
    pub history_points: usize,
    /// Color theme of the TUI.
    pub theme: ThemeName,
    /// Paint the theme background behind the whole interface.
    pub background: bool,
    /// Optional ASCII-art file shown by the mascot overlay (`m`).
    pub mascot_file: Option<PathBuf>,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            color: true,
            compact: false,
            hide_unknown: false,
            history_points: 90,
            theme: ThemeName::Default,
            background: true,
            mascot_file: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Seconds between automatic refreshes in the TUI / `--watch`.
    pub refresh_interval_secs: u64,
    pub thresholds: Thresholds,
    pub history: HistoryConfig,
    pub ui: UiConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            refresh_interval_secs: 5,
            thresholds: Thresholds::default(),
            history: HistoryConfig::default(),
            ui: UiConfig::default(),
        }
    }
}

impl Config {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.refresh_interval_secs == 0 {
            return Err(ConfigError::Invalid(
                "refresh_interval_secs must be at least 1".into(),
            ));
        }
        let t = &self.thresholds;
        if t.temperature_warning_c >= t.temperature_critical_c {
            return Err(ConfigError::Invalid(format!(
                "temperature_warning_c ({}) must be lower than temperature_critical_c ({})",
                t.temperature_warning_c, t.temperature_critical_c
            )));
        }
        if t.wear_warning_percent > t.wear_critical_percent {
            return Err(ConfigError::Invalid(format!(
                "wear_warning_percent ({}) must not exceed wear_critical_percent ({})",
                t.wear_warning_percent, t.wear_critical_percent
            )));
        }
        if self.ui.history_points == 0 {
            return Err(ConfigError::Invalid(
                "ui.history_points must be at least 1".into(),
            ));
        }
        Ok(())
    }

    /// Parse configuration from a TOML string.
    pub fn from_toml(text: &str, path: &Path) -> Result<Self, ConfigError> {
        let config: Config = toml::from_str(text).map_err(|source| ConfigError::Parse {
            path: path.to_path_buf(),
            source,
        })?;
        config.validate()?;
        Ok(config)
    }

    /// Load configuration, returning defaults when the file does not exist.
    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        if !path.exists() {
            return Ok(Config::default());
        }
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml(&text, path)
    }

    /// Load from an explicit path or the XDG default.
    pub fn load(explicit: Option<&Path>) -> Result<Self, ConfigError> {
        let path = explicit.map(Path::to_path_buf).unwrap_or_else(config_path);
        Self::load_from(&path)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_else(|_| String::new())
    }

    /// Write the default configuration file (creating parent directories).
    pub fn write_default(path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| ConfigError::Write {
                path: path.to_path_buf(),
                source,
            })?;
        }
        std::fs::write(path, Config::default().to_toml()).map_err(|source| ConfigError::Write {
            path: path.to_path_buf(),
            source,
        })
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// `$XDG_CONFIG_HOME` or `~/.config`.
pub fn xdg_config_home() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(dir);
    }
    home_dir().join(".config")
}

/// `$XDG_DATA_HOME` or `~/.local/share`.
pub fn xdg_data_home() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(dir);
    }
    home_dir().join(".local/share")
}

/// Path of the configuration file. `DISKSCOPE_CONFIG` overrides it.
pub fn config_path() -> PathBuf {
    if let Some(p) = std::env::var_os("DISKSCOPE_CONFIG") {
        return PathBuf::from(p);
    }
    xdg_config_home().join("diskscope/config.toml")
}

/// Directory holding the SQLite database. `DISKSCOPE_DATA_DIR` overrides it.
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("DISKSCOPE_DATA_DIR") {
        return PathBuf::from(p);
    }
    xdg_data_home().join("diskscope")
}

pub fn database_path() -> PathBuf {
    data_dir().join("history.db")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        Config::default().validate().unwrap();
    }

    #[test]
    fn parses_partial_toml_with_defaults() {
        let cfg = Config::from_toml(
            "refresh_interval_secs = 10\n[thresholds]\ntemperature_warning_c = 45\n",
            Path::new("test.toml"),
        )
        .unwrap();
        assert_eq!(cfg.refresh_interval_secs, 10);
        assert_eq!(cfg.thresholds.temperature_warning_c, 45);
        assert_eq!(cfg.thresholds.temperature_critical_c, 60);
        assert!(cfg.history.enabled);
    }

    #[test]
    fn rejects_inconsistent_thresholds() {
        let err = Config::from_toml(
            "[thresholds]\ntemperature_warning_c = 70\ntemperature_critical_c = 60\n",
            Path::new("test.toml"),
        )
        .unwrap_err();
        assert!(err.to_string().contains("must be lower"));
    }

    #[test]
    fn rejects_invalid_toml() {
        let err = Config::from_toml("this is not toml [", Path::new("test.toml")).unwrap_err();
        assert!(matches!(err, ConfigError::Parse { .. }));
    }

    #[test]
    fn rejects_unknown_theme() {
        let err =
            Config::from_toml("[ui]\ntheme = \"vaporwave\"\n", Path::new("test.toml")).unwrap_err();
        assert!(err.to_string().contains("unknown variant"), "{err}");
    }

    #[test]
    fn parses_theme_and_mascot_file() {
        let cfg = Config::from_toml(
            "[ui]\ntheme = \"aoi\"\nmascot_file = \"/tmp/aoi.txt\"\n",
            Path::new("test.toml"),
        )
        .unwrap();
        assert_eq!(cfg.ui.theme, ThemeName::Aoi);
        assert_eq!(cfg.ui.mascot_file, Some(PathBuf::from("/tmp/aoi.txt")));
        assert_eq!(ThemeName::Aoi.next(), ThemeName::Sakura);
        assert_eq!(ThemeName::Aoi.previous(), ThemeName::Default);
        assert_eq!(ThemeName::Midnight.next(), ThemeName::Default);
        assert_eq!(ThemeName::Default.previous(), ThemeName::Midnight);
    }

    #[test]
    fn missing_file_means_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = Config::load_from(&tmp.path().join("missing.toml")).unwrap();
        assert_eq!(cfg, Config::default());
    }

    #[test]
    fn roundtrips_through_toml() {
        let cfg = Config::default();
        let text = cfg.to_toml();
        let back = Config::from_toml(&text, Path::new("roundtrip.toml")).unwrap();
        assert_eq!(cfg, back);
    }

    #[test]
    fn writes_default_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("nested/config.toml");
        Config::write_default(&path).unwrap();
        assert!(path.exists());
        let loaded = Config::load_from(&path).unwrap();
        assert_eq!(loaded, Config::default());
    }
}
