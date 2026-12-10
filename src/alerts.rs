//! Alert engine: compares a new measurement with the previous one and emits
//! transition-based alerts (never a flood on every refresh).

use crate::config::Thresholds;
use crate::health::{HealthAssessment, HealthStatus, Severity};
use crate::smart::SmartData;
use serde::Serialize;

/// Condensed metrics stored per sample and used for comparisons.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Metrics {
    pub health: HealthStatus,
    pub temperature_c: Option<i64>,
    pub reallocated_sectors: Option<u64>,
    pub pending_sectors: Option<u64>,
    pub offline_uncorrectable: Option<u64>,
    pub udma_crc_errors: Option<u64>,
    pub wear_consumed: Option<u8>,
    pub lifetime_remaining: Option<u8>,
    pub nvme_available_spare: Option<u8>,
    pub nvme_media_errors: Option<u64>,
    pub power_on_hours: Option<u64>,
}

impl Metrics {
    pub fn from_smart(smart: &SmartData, assessment: &HealthAssessment) -> Self {
        Self {
            health: assessment.status,
            temperature_c: smart.temperature_c,
            reallocated_sectors: smart.reallocated_sectors(),
            pending_sectors: smart.pending_sectors(),
            offline_uncorrectable: smart.offline_uncorrectable(),
            udma_crc_errors: smart.udma_crc_errors(),
            wear_consumed: assessment.wear.wear_consumed,
            lifetime_remaining: assessment.wear.lifetime_remaining,
            nvme_available_spare: smart.nvme_available_spare(),
            nvme_media_errors: smart.nvme_media_errors(),
            power_on_hours: smart.power_on_hours,
        }
    }
}

/// An alert produced by the engine (timestamp and device are added when stored).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Alert {
    pub severity: Severity,
    pub code: String,
    pub message: String,
}

impl Alert {
    fn new(severity: Severity, code: &str, message: impl Into<String>) -> Self {
        Self {
            severity,
            code: code.to_string(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Change {
    New(u64),
    Increased { from: u64, to: u64 },
    Same(u64),
    Decreased { from: u64, to: u64 },
    NoData,
}

fn counter_change(prev: Option<u64>, cur: Option<u64>) -> Change {
    match (prev, cur) {
        (_, None) => Change::NoData,
        (None, Some(to)) => Change::New(to),
        (Some(from), Some(to)) if to > from => Change::Increased { from, to },
        (Some(from), Some(to)) if to < from => Change::Decreased { from, to },
        (Some(v), Some(_)) => Change::Same(v),
    }
}

fn check_counter(
    alerts: &mut Vec<Alert>,
    prev: Option<u64>,
    cur: Option<u64>,
    code: &str,
    label: &str,
    severity: Severity,
    hint: &str,
) {
    match counter_change(prev, cur) {
        Change::New(n) if n > 0 => alerts.push(Alert::new(
            severity,
            code,
            format!("{label}: {n} reported{hint}"),
        )),
        Change::Increased { from, to } => alerts.push(Alert::new(
            severity,
            code,
            format!("{label} increased from {from} to {to}{hint}"),
        )),
        _ => {}
    }
}

/// Compare the current measurement against the previous one and produce
/// alerts. `prev == None` means this is the first sample: only present
/// problems are reported, no deltas are invented.
pub fn evaluate(prev: Option<&Metrics>, cur: &Metrics, limits: &Thresholds) -> Vec<Alert> {
    let mut alerts = Vec::new();
    let prev_health = prev.map(|p| p.health).unwrap_or(HealthStatus::Unknown);
    if cur.health > prev_health && cur.health >= HealthStatus::Warning {
        let severity = if cur.health == HealthStatus::Critical {
            Severity::Critical
        } else {
            Severity::Warning
        };
        alerts.push(Alert::new(
            severity,
            "health_changed",
            format!(
                "Health changed from {} to {}",
                prev_health.label(),
                cur.health.label()
            ),
        ));
    }

    // Temperature: alert on threshold crossing or a sudden spike.
    let prev_temp = prev.and_then(|p| p.temperature_c);
    if let Some(t) = cur.temperature_c {
        let crossing =
            |threshold: i64| t >= threshold && prev_temp.map(|p| p < threshold).unwrap_or(true);
        if crossing(limits.temperature_critical_c) {
            alerts.push(Alert::new(
                Severity::Critical,
                "temperature_critical",
                format!(
                    "Temperature {t}°C reached the critical threshold ({}°C)",
                    limits.temperature_critical_c
                ),
            ));
        } else if crossing(limits.temperature_warning_c) {
            alerts.push(Alert::new(
                Severity::Warning,
                "temperature_warning",
                format!(
                    "Temperature {t}°C reached the warning threshold ({}°C)",
                    limits.temperature_warning_c
                ),
            ));
        } else if let Some(p) = prev_temp {
            if t - p >= 10 {
                alerts.push(Alert::new(
                    Severity::Warning,
                    "temperature_spike",
                    format!("Temperature jumped from {p}°C to {t}°C"),
                ));
            }
        }
    }

    let prev_realloc = prev.and_then(|p| p.reallocated_sectors);
    check_counter(
        &mut alerts,
        prev_realloc,
        cur.reallocated_sectors,
        "reallocated_increased",
        "Reallocated sectors",
        Severity::Warning,
        " (media may be degrading)",
    );
    let prev_pending = prev.and_then(|p| p.pending_sectors);
    check_counter(
        &mut alerts,
        prev_pending,
        cur.pending_sectors,
        "pending_increased",
        "Pending sectors",
        Severity::Warning,
        " (unstable sectors)",
    );
    let prev_unc = prev.and_then(|p| p.offline_uncorrectable);
    check_counter(
        &mut alerts,
        prev_unc,
        cur.offline_uncorrectable,
        "uncorrectable_increased",
        "Offline uncorrectable",
        Severity::Warning,
        " (data may be lost)",
    );
    let prev_crc = prev.and_then(|p| p.udma_crc_errors);
    check_counter(
        &mut alerts,
        prev_crc,
        cur.udma_crc_errors,
        "crc_increased",
        "UDMA CRC errors",
        Severity::Warning,
        " (check the SATA cable first)",
    );
    let prev_media = prev.and_then(|p| p.nvme_media_errors);
    check_counter(
        &mut alerts,
        prev_media,
        cur.nvme_media_errors,
        "nvme_media_errors_increased",
        "NVMe media errors",
        Severity::Warning,
        " (data integrity)",
    );

    // Wear threshold crossings (normal progression is not alerted). Only a
    // documented wear figure is used; unknown stays silent.
    if let Some(used) = cur.wear_consumed {
        let before = prev.and_then(|p| p.wear_consumed).unwrap_or(0);
        let life = cur
            .lifetime_remaining
            .map(|l| format!(", {l}% lifetime remaining"))
            .unwrap_or_default();
        if used >= limits.wear_critical_percent && before < limits.wear_critical_percent {
            alerts.push(Alert::new(
                Severity::Critical,
                "wear_critical",
                format!(
                    "SSD wear reached {used}% consumed{life} (critical threshold {})",
                    limits.wear_critical_percent
                ),
            ));
        } else if used >= limits.wear_warning_percent && before < limits.wear_warning_percent {
            alerts.push(Alert::new(
                Severity::Warning,
                "wear_warning",
                format!(
                    "SSD wear reached {used}% consumed{life} (warning threshold {})",
                    limits.wear_warning_percent
                ),
            ));
        } else if used.saturating_sub(before) >= 5 {
            alerts.push(Alert::new(
                Severity::Info,
                "wear_jump",
                format!("SSD wear jumped from {before}% to {used}%"),
            ));
        }
    }

    // Available spare: significant drop or already low on first sample.
    if let Some(spare) = cur.nvme_available_spare {
        match prev.and_then(|p| p.nvme_available_spare) {
            Some(before) if spare < before => {
                let drop = before - spare;
                if drop >= 5 || spare <= 10 {
                    alerts.push(Alert::new(
                        if spare <= 10 {
                            Severity::Critical
                        } else {
                            Severity::Warning
                        },
                        "nvme_spare_dropped",
                        format!("Available spare dropped from {before}% to {spare}%"),
                    ));
                }
            }
            None if spare <= 10 => alerts.push(Alert::new(
                Severity::Warning,
                "nvme_spare_low",
                format!("Available spare is low ({spare}%)"),
            )),
            _ => {}
        }
    }

    // Counter reset (replacement, firmware reset): informational, not a fault.
    if let (Some(prev_h), Some(cur_h)) = (prev.and_then(|p| p.power_on_hours), cur.power_on_hours) {
        if cur_h + 1 < prev_h {
            alerts.push(Alert::new(
                Severity::Info,
                "power_on_hours_reset",
                format!("Power-on hours decreased from {prev_h} to {cur_h} (counter reset or disk replaced)"),
            ));
        }
    }

    alerts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m() -> Metrics {
        Metrics {
            health: HealthStatus::Good,
            temperature_c: Some(30),
            reallocated_sectors: Some(0),
            pending_sectors: Some(0),
            offline_uncorrectable: Some(0),
            udma_crc_errors: Some(0),
            wear_consumed: Some(2),
            lifetime_remaining: Some(98),
            nvme_available_spare: Some(100),
            nvme_media_errors: Some(0),
            power_on_hours: Some(1000),
        }
    }

    #[test]
    fn no_alerts_when_nothing_changes() {
        let prev = m();
        let mut cur = m();
        cur.temperature_c = Some(31);
        assert!(evaluate(Some(&prev), &cur, &Thresholds::default()).is_empty());
    }

    #[test]
    fn first_sample_reports_existing_problems_without_inventing_deltas() {
        let mut cur = m();
        cur.reallocated_sectors = Some(4);
        let alerts = evaluate(None, &cur, &Thresholds::default());
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].code, "reallocated_increased");
        assert!(alerts[0].message.contains("4 reported"));
        assert!(!alerts[0].message.contains("from 0"));
    }

    #[test]
    fn reallocated_increase_is_alerted_once_per_change() {
        let prev = m();
        let mut cur = m();
        cur.reallocated_sectors = Some(2);
        let a1 = evaluate(Some(&prev), &cur, &Thresholds::default());
        assert_eq!(a1.len(), 1);
        assert!(a1[0].message.contains("0 to 2"));
        let a2 = evaluate(Some(&cur), &cur, &Thresholds::default());
        assert!(a2.is_empty(), "same value must not alert again");
    }

    #[test]
    fn temperature_crossing_threshold_alerts_once() {
        let mut prev = m();
        prev.temperature_c = Some(45);
        let mut cur = m();
        cur.temperature_c = Some(55);
        let alerts = evaluate(Some(&prev), &cur, &Thresholds::default());
        assert!(alerts.iter().any(|a| a.code == "temperature_warning"));
        let again = evaluate(Some(&cur), &cur, &Thresholds::default());
        assert!(!again.iter().any(|a| a.code == "temperature_warning"));
    }

    #[test]
    fn critical_temperature_wins_over_warning() {
        let mut cur = m();
        cur.temperature_c = Some(70);
        let alerts = evaluate(None, &cur, &Thresholds::default());
        assert_eq!(alerts[0].code, "temperature_critical");
        assert_eq!(alerts[0].severity, Severity::Critical);
    }

    #[test]
    fn health_worsening_alerts() {
        let prev = m();
        let mut cur = m();
        cur.health = HealthStatus::Critical;
        let alerts = evaluate(Some(&prev), &cur, &Thresholds::default());
        assert!(alerts.iter().any(|a| a.code == "health_changed"));
    }

    #[test]
    fn wear_threshold_crossing_alerts() {
        let mut prev = m();
        prev.wear_consumed = Some(79);
        let mut cur = m();
        cur.wear_consumed = Some(81);
        let alerts = evaluate(Some(&prev), &cur, &Thresholds::default());
        assert!(alerts.iter().any(|a| a.code == "wear_warning"));
    }

    #[test]
    fn spare_drop_is_alerted() {
        let mut prev = m();
        prev.nvme_available_spare = Some(100);
        let mut cur = m();
        cur.nvme_available_spare = Some(90);
        let alerts = evaluate(Some(&prev), &cur, &Thresholds::default());
        assert!(alerts.iter().any(|a| a.code == "nvme_spare_dropped"));
    }

    #[test]
    fn missing_values_never_compare_as_zero() {
        let mut prev = m();
        prev.reallocated_sectors = None;
        let mut cur = m();
        cur.reallocated_sectors = Some(0);
        let alerts = evaluate(Some(&prev), &cur, &Thresholds::default());
        assert!(alerts.is_empty());
    }
}
