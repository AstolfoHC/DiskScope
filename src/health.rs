//! Health analysis: turn raw SMART data into a contextual verdict.
//!
//! Rules never declare a drive dead from one isolated attribute. The drive's
//! own SMART verdict, NVMe critical warnings and correlated indicators carry
//! the most weight; single counters produce warnings with an explanation.

use crate::config::Thresholds;
use crate::smart::SmartData;
use crate::wear::{WearAssessment, WearConfidence};
use serde::Serialize;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum HealthStatus {
    #[default]
    Unknown,
    Good,
    Warning,
    Critical,
}

impl HealthStatus {
    pub fn label(self) -> &'static str {
        match self {
            HealthStatus::Good => "OK",
            HealthStatus::Warning => "Warning",
            HealthStatus::Critical => "Critical",
            HealthStatus::Unknown => "Unknown",
        }
    }

    /// Plain-text marker that stays readable on monochrome terminals.
    pub fn marker(self) -> &'static str {
        match self {
            HealthStatus::Good => "OK",
            HealthStatus::Warning => "WARN",
            HealthStatus::Critical => "CRIT",
            HealthStatus::Unknown => "N/A",
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            HealthStatus::Good => "●",
            HealthStatus::Warning => "▲",
            HealthStatus::Critical => "✖",
            HealthStatus::Unknown => "?",
        }
    }

    /// Canonical lowercase form used in the database and JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            HealthStatus::Good => "good",
            HealthStatus::Warning => "warning",
            HealthStatus::Critical => "critical",
            HealthStatus::Unknown => "unknown",
        }
    }

    /// Tolerant parser for values read back from the database.
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "good" | "ok" | "passed" => HealthStatus::Good,
            "warning" | "warn" => HealthStatus::Warning,
            "critical" | "failed" | "bad" => HealthStatus::Critical,
            _ => HealthStatus::Unknown,
        }
    }
}

impl fmt::Display for HealthStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Critical => "critical",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "critical" => Severity::Critical,
            "warning" => Severity::Warning,
            _ => Severity::Info,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub severity: Severity,
    /// Stable machine-readable code (used by alerts/tests).
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct HealthAssessment {
    pub status: HealthStatus,
    pub findings: Vec<Finding>,
    /// Wear interpretation kept separate from the disk's overall verdict.
    pub wear: WearAssessment,
}

impl HealthAssessment {
    fn push(&mut self, severity: Severity, code: &str, message: impl Into<String>) {
        self.findings.push(Finding {
            severity,
            code: code.to_string(),
            message: message.into(),
        });
    }

    fn finish(mut self) -> Self {
        let worst = self
            .findings
            .iter()
            .map(|f| match f.severity {
                Severity::Info => HealthStatus::Unknown,
                Severity::Warning => HealthStatus::Warning,
                Severity::Critical => HealthStatus::Critical,
            })
            .max()
            .unwrap_or(HealthStatus::Unknown);
        self.status = match worst {
            HealthStatus::Warning => HealthStatus::Warning,
            HealthStatus::Critical => HealthStatus::Critical,
            _ => self.status,
        };
        self
    }

    pub fn has_critical(&self) -> bool {
        self.status == HealthStatus::Critical
    }
}

fn opt_text<T: fmt::Display>(v: Option<T>, suffix: &str) -> String {
    match v {
        Some(v) => format!("{v}{suffix}"),
        None => "n/a".to_string(),
    }
}

/// Assess one device.
pub fn assess(smart: &SmartData, limits: &Thresholds) -> HealthAssessment {
    let mut a = HealthAssessment {
        wear: WearAssessment::from_smart(smart),
        ..HealthAssessment::default()
    };

    if !smart.available {
        if smart.permission_denied {
            a.push(
                Severity::Warning,
                "permission_denied",
                "SMART data unavailable: insufficient permissions (see hint below)",
            );
        } else if smart.tool_missing {
            a.push(
                Severity::Info,
                "tool_missing",
                "SMART data unavailable: smartmontools/nvme-cli not installed",
            );
        } else {
            a.push(
                Severity::Warning,
                "smart_unavailable",
                "SMART data unavailable for this device",
            );
        }
        // Without data we cannot judge the disk: never escalate to warning.
        a.status = HealthStatus::Unknown;
        return a;
    }

    // The drive's own verdict has the highest authority.
    if smart.overall_passed == Some(false) {
        a.push(
            Severity::Critical,
            "smart_overall_failed",
            "The drive reports SMART overall-health FAILED",
        );
    }

    // SATA attributes.
    for attr in &smart.attributes {
        let below_threshold =
            matches!((attr.value, attr.threshold), (Some(v), Some(t)) if v <= t && t > 0);
        if attr.failing {
            a.push(
                Severity::Critical,
                "attribute_failing",
                format!(
                    "{} (id {}) is flagged as failing by the drive",
                    attr.name, attr.id
                ),
            );
        } else if attr.prefailure && below_threshold {
            a.push(
                Severity::Critical,
                "attribute_prefailure_threshold",
                format!(
                    "{} (id {}) is a prefailure attribute at/below its threshold",
                    attr.name, attr.id
                ),
            );
        }
    }

    let reallocated = smart.reallocated_sectors();
    let pending = smart.pending_sectors();
    let offline = smart.offline_uncorrectable();

    if let Some(n) = reallocated.filter(|n| *n >= limits.reallocated_warning) {
        a.push(
            Severity::Warning,
            "reallocated_sectors",
            format!("{n} reallocated sector(s): the drive has remapped bad sectors"),
        );
    }
    if let Some(n) = pending.filter(|n| *n >= limits.pending_warning) {
        a.push(
            Severity::Warning,
            "pending_sectors",
            format!("{n} pending sector(s): unstable sectors waiting for reallocation"),
        );
    }
    if let Some(n) = offline.filter(|n| *n > 0) {
        a.push(
            Severity::Warning,
            "offline_uncorrectable",
            format!("{n} offline uncorrectable sector(s)"),
        );
    }
    // Correlated media degradation: several independent bad-sector counters.
    let bad_sector_signals = [
        reallocated.unwrap_or(0) > 0,
        pending.unwrap_or(0) > 0,
        offline.unwrap_or(0) > 0,
    ]
    .iter()
    .filter(|b| **b)
    .count();
    if bad_sector_signals >= 2 {
        a.push(
            Severity::Critical,
            "media_degradation",
            format!(
                "Multiple media indicators are non-zero (reallocated {}, pending {}, uncorrectable {}): \
                 backup now and plan a replacement",
                opt_text(reallocated, ""),
                opt_text(pending, ""),
                opt_text(offline, "")
            ),
        );
    }

    if let Some(n) = smart.udma_crc_errors().filter(|n| *n > 0) {
        a.push(
            Severity::Warning,
            "udma_crc_errors",
            format!(
                "{n} UDMA CRC error(s): usually a bad SATA cable/connector, not a failing disk"
            ),
        );
    }

    // SCSI/SAS disks expose error counters instead of ATA attributes.
    if let Some(scsi) = &smart.scsi {
        let grown = scsi.grown_defect_list.unwrap_or(0);
        let uncorrected = scsi.read_uncorrected_errors.unwrap_or(0)
            + scsi.write_uncorrected_errors.unwrap_or(0)
            + scsi.verify_uncorrected_errors.unwrap_or(0);
        if grown > 0 {
            a.push(
                Severity::Warning,
                "scsi_grown_defects",
                format!("{grown} grown defect(s) on the SCSI/SAS media"),
            );
        }
        if uncorrected > 0 {
            a.push(
                Severity::Warning,
                "scsi_uncorrected_errors",
                format!("{uncorrected} uncorrected SCSI error(s) (read/write/verify)"),
            );
        }
        if grown > 0 && uncorrected > 0 {
            a.push(
                Severity::Critical,
                "scsi_media_degradation",
                "Correlated SCSI media indicators: grown defects and uncorrected errors",
            );
        }
    }

    if let Some(t) = smart.temperature_c {
        if t >= limits.temperature_critical_c {
            a.push(
                Severity::Critical,
                "temperature_critical",
                format!(
                    "Temperature {t}°C exceeds the critical threshold ({}°C): check cooling immediately",
                    limits.temperature_critical_c
                ),
            );
        } else if t >= limits.temperature_warning_c {
            a.push(
                Severity::Warning,
                "temperature_warning",
                format!(
                    "Temperature {t}°C exceeds the warning threshold ({}°C)",
                    limits.temperature_warning_c
                ),
            );
        }
    }

    if let Some(failed) = smart.self_test_failures.filter(|n| *n > 0) {
        a.push(
            Severity::Warning,
            "self_test_failures",
            format!("{failed} failed self-test(s) in the drive log"),
        );
    }

    // SSD wear: only from the centralized, documented interpreter. A raw
    // attribute such as 173 (block erase count) is never treated as a percent.
    if a.wear.confidence == WearConfidence::High {
        let wear = a.wear.clone();
        assess_wear(&mut a, &wear, limits);
    }

    // NVMe-specific.
    if let Some(nvme) = &smart.nvme {
        let warnings = nvme.critical_warnings();
        if nvme.critical_warning.unwrap_or(0) != 0 {
            a.push(
                Severity::Critical,
                "nvme_critical_warning",
                format!(
                    "NVMe critical warning 0x{:02x}: {}",
                    nvme.critical_warning.unwrap_or(0),
                    if warnings.is_empty() {
                        "unspecified".to_string()
                    } else {
                        warnings.join(", ")
                    }
                ),
            );
        }
        if let (Some(spare), Some(thresh)) = (nvme.available_spare, nvme.available_spare_threshold)
        {
            if spare < thresh {
                a.push(
                    Severity::Critical,
                    "nvme_available_spare",
                    format!("Available spare {spare}% is below the drive threshold ({thresh}%)"),
                );
            } else if spare < thresh.saturating_add(10) {
                a.push(
                    Severity::Warning,
                    "nvme_available_spare_low",
                    format!("Available spare {spare}% is close to the threshold ({thresh}%)"),
                );
            }
        }
        if let Some(errors) = nvme
            .media_errors
            .filter(|n| *n >= limits.nvme_media_errors_warning)
        {
            a.push(
                Severity::Warning,
                "nvme_media_errors",
                format!("{errors} NVMe media/data-integrity error(s) reported"),
            );
        }
        if let Some(n) = nvme.unsafe_shutdowns.filter(|n| *n > 0) {
            a.push(
                Severity::Info,
                "nvme_unsafe_shutdowns",
                format!("{n} unsafe shutdown(s) recorded"),
            );
        }
        if let Some(n) = nvme.num_err_log_entries.filter(|n| *n > 0) {
            a.push(
                Severity::Info,
                "nvme_error_log_entries",
                format!("{n} NVMe error log entrie(s) recorded"),
            );
        }
    }

    if a.findings.is_empty() {
        a.status = HealthStatus::Good;
    } else if a.status == HealthStatus::Unknown {
        // Only informational findings: the drive is healthy enough to report.
        a.status = HealthStatus::Good;
    }
    a.finish()
}

fn assess_wear(a: &mut HealthAssessment, wear: &WearAssessment, limits: &Thresholds) {
    let Some(used_percent) = wear.wear_consumed else {
        return;
    };
    let lifetime = wear
        .lifetime_remaining
        .map(|l| format!("{l}% lifetime remaining"))
        .unwrap_or_else(|| "lifetime remaining unknown".to_string());
    if used_percent >= limits.wear_critical_percent {
        a.push(
            Severity::Critical,
            "wear_critical",
            format!(
                "SSD wear {used_percent}% consumed ({lifetime}): endurance nearly exhausted, plan a replacement"
            ),
        );
    } else if used_percent >= limits.wear_warning_percent {
        a.push(
            Severity::Warning,
            "wear_warning",
            format!("SSD wear {used_percent}% consumed ({lifetime}): monitor and plan replacement"),
        );
    }
}

/// Convenience: severity color key used by front-ends.
pub fn status_is_serious(status: HealthStatus) -> bool {
    matches!(status, HealthStatus::Warning | HealthStatus::Critical)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smart::{AttributeKind, NvmeSmart, SmartAttribute, SmartSource};

    fn attr(id: u8, name: &str, raw: u64) -> SmartAttribute {
        SmartAttribute {
            id,
            name: name.into(),
            kind: AttributeKind::from_id(id),
            value: Some(100),
            worst: Some(100),
            threshold: Some(10),
            raw_value: Some(raw),
            raw_string: Some(raw.to_string()),
            prefailure: false,
            failing: false,
        }
    }

    fn base() -> SmartData {
        SmartData {
            source: SmartSource::Smartctl,
            available: true,
            overall_passed: Some(true),
            temperature_c: Some(30),
            ..Default::default()
        }
    }

    #[test]
    fn healthy_disk_is_good() {
        let data = base();
        let a = assess(&data, &Thresholds::default());
        assert_eq!(a.status, HealthStatus::Good);
        assert!(a.findings.is_empty());
    }

    #[test]
    fn unavailable_smart_is_unknown_not_failed() {
        let a = assess(&SmartData::default(), &Thresholds::default());
        assert_eq!(a.status, HealthStatus::Unknown);
    }

    #[test]
    fn drive_verdict_failed_is_critical() {
        let mut data = base();
        data.overall_passed = Some(false);
        let a = assess(&data, &Thresholds::default());
        assert_eq!(a.status, HealthStatus::Critical);
        assert!(a.findings.iter().any(|f| f.code == "smart_overall_failed"));
    }

    #[test]
    fn single_reallocated_sector_is_warning_not_critical() {
        let mut data = base();
        data.attributes = vec![attr(5, "Reallocated_Sector_Ct", 2)];
        let a = assess(&data, &Thresholds::default());
        assert_eq!(a.status, HealthStatus::Warning);
    }

    #[test]
    fn correlated_media_errors_escalate_to_critical() {
        let mut data = base();
        data.attributes = vec![
            attr(5, "Reallocated_Sector_Ct", 2),
            attr(197, "Current_Pending_Sector", 1),
        ];
        let a = assess(&data, &Thresholds::default());
        assert_eq!(a.status, HealthStatus::Critical);
        assert!(a.findings.iter().any(|f| f.code == "media_degradation"));
    }

    #[test]
    fn high_temperature_warns_then_criticals() {
        let mut data = base();
        data.temperature_c = Some(55);
        assert_eq!(
            assess(&data, &Thresholds::default()).status,
            HealthStatus::Warning
        );
        data.temperature_c = Some(65);
        assert_eq!(
            assess(&data, &Thresholds::default()).status,
            HealthStatus::Critical
        );
    }

    #[test]
    fn nvme_critical_warning_is_critical() {
        let mut data = base();
        data.nvme = Some(NvmeSmart {
            critical_warning: Some(0x04),
            ..Default::default()
        });
        let a = assess(&data, &Thresholds::default());
        assert_eq!(a.status, HealthStatus::Critical);
    }

    #[test]
    fn nvme_spare_below_threshold_is_critical() {
        let mut data = base();
        data.nvme = Some(NvmeSmart {
            critical_warning: Some(0),
            available_spare: Some(5),
            available_spare_threshold: Some(10),
            ..Default::default()
        });
        let a = assess(&data, &Thresholds::default());
        assert_eq!(a.status, HealthStatus::Critical);
        assert!(a.findings.iter().any(|f| f.code == "nvme_available_spare"));
    }

    #[test]
    fn wear_thresholds_trigger() {
        let mut data = base();
        data.nvme = Some(NvmeSmart {
            percentage_used: Some(85),
            ..Default::default()
        });
        assert_eq!(
            assess(&data, &Thresholds::default()).status,
            HealthStatus::Warning
        );
        data.nvme = Some(NvmeSmart {
            percentage_used: Some(99),
            ..Default::default()
        });
        assert_eq!(
            assess(&data, &Thresholds::default()).status,
            HealthStatus::Critical
        );
    }

    #[test]
    fn crc_errors_are_contextualized_as_cable_issue() {
        let mut data = base();
        data.attributes = vec![attr(199, "UDMA_CRC_Error_Count", 12)];
        let a = assess(&data, &Thresholds::default());
        assert_eq!(a.status, HealthStatus::Warning);
        assert!(a.findings[0].message.contains("cable"));
    }

    #[test]
    fn absent_attribute_is_not_zero() {
        let data = base();
        assert_eq!(data.reallocated_sectors(), None);
        assert_eq!(data.pending_sectors(), None);
    }

    fn wear_attr(id: u8, name: &str, value: u8, raw: u64) -> SmartAttribute {
        SmartAttribute {
            id,
            name: name.into(),
            kind: AttributeKind::from_id(id),
            value: Some(value),
            worst: Some(value),
            threshold: Some(0),
            raw_value: Some(raw),
            raw_string: Some(raw.to_string()),
            prefailure: false,
            failing: false,
        }
    }

    #[test]
    fn crucial_percent_lifetime_remain_is_lifetime_not_wear() {
        let mut data = base();
        data.model_name = Some("CT240BX500SSD1".into());
        data.attributes = vec![wear_attr(202, "Percent_Lifetime_Remain", 98, 2)];
        let a = assess(&data, &Thresholds::default());
        assert_eq!(a.wear.lifetime_remaining, Some(98));
        assert_eq!(a.wear.wear_consumed, Some(2));
        assert_eq!(a.status, HealthStatus::Good);
        assert!(a.findings.is_empty());
    }

    #[test]
    fn genuinely_low_lifetime_is_critical() {
        let mut data = base();
        data.model_name = Some("CT240BX500SSD1".into());
        data.attributes = vec![wear_attr(202, "Percent_Lifetime_Remain", 2, 98)];
        let a = assess(&data, &Thresholds::default());
        assert_eq!(a.wear.lifetime_remaining, Some(2));
        assert_eq!(a.wear.wear_consumed, Some(98));
        assert_eq!(a.status, HealthStatus::Critical);
        assert!(a.findings.iter().any(|f| f.code == "wear_critical"));
    }

    #[test]
    fn block_erase_count_never_becomes_wear() {
        let mut data = base();
        data.model_name = Some("CT240BX500SSD1".into());
        data.attributes = vec![wear_attr(173, "Ave_Block-Erase_Count", 29, 29)];
        let a = assess(&data, &Thresholds::default());
        assert_eq!(a.wear.wear_consumed, None);
        assert_eq!(a.wear.lifetime_remaining, None);
        assert_eq!(a.status, HealthStatus::Good);
        assert!(!a.findings.iter().any(|f| f.code.starts_with("wear_")));
    }
}
