//! Centralized SSD wear interpretation.
//!
//! SMART attribute IDs are not portable across vendors. This module is the
//! only place that converts SMART data into a wear percentage, and it only
//! does so for documented (vendor, attribute) pairs. Everything else is
//! reported as Unknown.
//!
//! Three distinct notions are kept separate:
//! - [`WearSource::PercentLifetimeRemain`] / [`WearSource::SsdLifeLeft`] /
//!   [`WearSource::MediaWearoutIndicator`]: the normalized SATA value is a
//!   *lifetime remaining* indicator (higher is better);
//! - [`WearSource::NvmePercentageUsed`]: the NVMe "Percentage Used" field is
//!   a *consumed endurance* estimate;
//! - [`WearSource::Unknown`]: no documented interpretation.
//!
//! Attribute 173 (`Ave_Block-Erase_Count`) is an erase counter, never a
//! percentage, and is deliberately not interpreted here.

use crate::smart::SmartData;
use serde::Serialize;

/// Where a wear figure comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WearSource {
    /// NVMe SMART field `percentage_used`.
    NvmePercentageUsed,
    /// SATA attribute 202 `Percent_Lifetime_Remain` (Crucial/Micron).
    PercentLifetimeRemain,
    /// SATA attribute 231 `SSD_Life_Left` (Samsung).
    SsdLifeLeft,
    /// SATA attribute 233 `Media_Wearout_Indicator` (Intel).
    MediaWearoutIndicator,
    /// No documented interpretation.
    Unknown,
}

impl WearSource {
    pub fn label(self) -> &'static str {
        match self {
            WearSource::NvmePercentageUsed => "NVMe Percentage Used",
            WearSource::PercentLifetimeRemain => "Percent_Lifetime_Remain (ID 202)",
            WearSource::SsdLifeLeft => "SSD_Life_Left (ID 231)",
            WearSource::MediaWearoutIndicator => "Media_Wearout_Indicator (ID 233)",
            WearSource::Unknown => "Unknown",
        }
    }
}

/// How much a wear interpretation can be trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WearConfidence {
    High,
    Medium,
    #[default]
    Unknown,
}

impl WearConfidence {
    pub fn label(self) -> &'static str {
        match self {
            WearConfidence::High => "high",
            WearConfidence::Medium => "medium",
            WearConfidence::Unknown => "unknown",
        }
    }
}

/// Vendor families with a documented wear attribute mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Vendor {
    CrucialMicron,
    Samsung,
    Intel,
    Other,
}

impl Vendor {
    fn from_model(model: Option<&str>) -> Self {
        let Some(model) = model else {
            return Vendor::Other;
        };
        let m = model.to_ascii_lowercase();
        if m.contains("crucial")
            || m.contains("micron")
            || m.starts_with("ct")
            || m.starts_with("mtfd")
            || m.contains("bx500")
            || m.contains("mx500")
            || m.contains("bx300")
            || m.contains("mx300")
        {
            Vendor::CrucialMicron
        } else if m.contains("samsung") {
            Vendor::Samsung
        } else if m.contains("intel") {
            Vendor::Intel
        } else {
            Vendor::Other
        }
    }

    fn label(self) -> &'static str {
        match self {
            Vendor::CrucialMicron => "Crucial/Micron",
            Vendor::Samsung => "Samsung",
            Vendor::Intel => "Intel",
            Vendor::Other => "unrecognized vendor",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Candidate {
    remaining: u8,
    source: WearSource,
    confidence: WearConfidence,
}

/// Full wear picture for one device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WearAssessment {
    /// Percentage of endurance left (0-100).
    pub lifetime_remaining: Option<u8>,
    /// Percentage of endurance consumed (0-100+).
    pub wear_consumed: Option<u8>,
    /// NVMe `Percentage Used` field, only when reported by the drive.
    pub percentage_used: Option<u8>,
    pub source: WearSource,
    pub confidence: WearConfidence,
    /// Why an indicator was ignored, when useful.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Default for WearAssessment {
    fn default() -> Self {
        Self::unknown()
    }
}

impl WearAssessment {
    pub fn unknown() -> Self {
        Self {
            lifetime_remaining: None,
            wear_consumed: None,
            percentage_used: None,
            source: WearSource::Unknown,
            confidence: WearConfidence::Unknown,
            note: None,
        }
    }

    pub fn unknown_with(note: impl Into<String>) -> Self {
        Self {
            note: Some(note.into()),
            ..Self::unknown()
        }
    }

    pub fn is_known(&self) -> bool {
        self.wear_consumed.is_some()
    }

    pub fn lifetime_label(&self) -> String {
        self.lifetime_remaining
            .map(|v| format!("{v}%"))
            .unwrap_or_else(|| "N/A".to_string())
    }

    pub fn wear_label(&self) -> String {
        self.wear_consumed
            .map(|v| format!("{v}%"))
            .unwrap_or_else(|| "N/A".to_string())
    }

    /// Interpret wear indicators. Only documented vendor mappings are used.
    pub fn from_smart(smart: &SmartData) -> Self {
        // NVMe Percentage Used is an authoritative field from the NVMe spec.
        if let Some(used) = smart.nvme.as_ref().and_then(|n| n.percentage_used) {
            return Self {
                lifetime_remaining: Some(100u8.saturating_sub(used)),
                wear_consumed: Some(used),
                percentage_used: Some(used),
                source: WearSource::NvmePercentageUsed,
                confidence: WearConfidence::High,
                note: Some(
                    "Lifetime remaining is derived from the NVMe Percentage Used field".into(),
                ),
            };
        }

        let vendor = Vendor::from_model(smart.model_name.as_deref());
        let mut candidates: Vec<Candidate> = Vec::new();
        let mut notes: Vec<String> = Vec::new();

        for attr in &smart.attributes {
            let name = attr.name.to_ascii_lowercase();
            match attr.id {
                // Crucial/Micron: normalized VALUE is lifetime remaining.
                202 if name.contains("lifetime") || name.contains("life") => {
                    if vendor == Vendor::CrucialMicron {
                        match attr.value {
                            Some(v) if v <= 100 => candidates.push(Candidate {
                                remaining: v,
                                source: WearSource::PercentLifetimeRemain,
                                confidence: WearConfidence::High,
                            }),
                            Some(v) => notes.push(format!(
                                "ID 202 normalized value {v} is outside 0-100; ignored"
                            )),
                            None => notes
                                .push("ID 202 has no normalized value; ignored".to_string()),
                        }
                    } else {
                        notes.push(format!(
                            "ID 202 ({}) present but its semantics are not documented for {}; ignored",
                            attr.name,
                            vendor.label()
                        ));
                    }
                }
                // Samsung: normalized VALUE is life left.
                231 if name.contains("life") => {
                    if vendor == Vendor::Samsung {
                        match attr.value {
                            Some(v) if v <= 100 => candidates.push(Candidate {
                                remaining: v,
                                source: WearSource::SsdLifeLeft,
                                confidence: WearConfidence::High,
                            }),
                            Some(v) => notes.push(format!(
                                "ID 231 normalized value {v} is outside 0-100; ignored"
                            )),
                            None => notes
                                .push("ID 231 has no normalized value; ignored".to_string()),
                        }
                    } else {
                        notes.push(format!(
                            "ID 231 ({}) present but its semantics are not documented for {}; ignored",
                            attr.name,
                            vendor.label()
                        ));
                    }
                }
                // Intel: normalized VALUE counts down from 100 (remaining).
                233 if name.contains("wear") => {
                    if vendor == Vendor::Intel {
                        match attr.value {
                            Some(v) if v <= 100 => candidates.push(Candidate {
                                remaining: v,
                                source: WearSource::MediaWearoutIndicator,
                                confidence: WearConfidence::High,
                            }),
                            Some(v) => notes.push(format!(
                                "ID 233 normalized value {v} is outside 0-100; ignored"
                            )),
                            None => notes
                                .push("ID 233 has no normalized value; ignored".to_string()),
                        }
                    } else {
                        notes.push(format!(
                            "ID 233 ({}) present but its semantics are not documented for {}; ignored",
                            attr.name,
                            vendor.label()
                        ));
                    }
                }
                // Attribute 173 is an erase counter, never an endurance
                // percentage. It stays available in the raw attribute table.
                173 => notes.push(
                    "ID 173 (Ave_Block-Erase_Count) is an erase counter, not a wear percentage; ignored"
                        .to_string(),
                ),
                _ => {}
            }
        }

        let Some(first) = candidates.first().copied() else {
            return Self::unknown_with(if notes.is_empty() {
                "No documented wear indicator found".to_string()
            } else {
                notes.join("; ")
            });
        };

        if candidates
            .iter()
            .any(|c| c.remaining.abs_diff(first.remaining) > 2)
        {
            let detail = candidates
                .iter()
                .map(|c| format!("{}={}%", c.source.label(), c.remaining))
                .collect::<Vec<_>>()
                .join(", ");
            return Self::unknown_with(format!("Conflicting wear indicators: {detail}"));
        }

        let lifetime_remaining = first.remaining;
        Self {
            lifetime_remaining: Some(lifetime_remaining),
            wear_consumed: Some(100u8.saturating_sub(lifetime_remaining)),
            percentage_used: None,
            source: first.source,
            confidence: first.confidence,
            note: if notes.is_empty() {
                None
            } else {
                Some(notes.join("; "))
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smart::{AttributeKind, NvmeSmart, SmartAttribute};

    fn attr(id: u8, name: &str, value: Option<u8>, raw: Option<u64>) -> SmartAttribute {
        SmartAttribute {
            id,
            name: name.to_string(),
            kind: AttributeKind::from_id(id),
            value,
            worst: value,
            threshold: Some(0),
            raw_value: raw,
            raw_string: raw.map(|r| r.to_string()),
            prefailure: false,
            failing: false,
        }
    }

    fn smart(model: Option<&str>, attributes: Vec<SmartAttribute>) -> SmartData {
        SmartData {
            available: true,
            model_name: model.map(str::to_string),
            overall_passed: Some(true),
            attributes,
            ..Default::default()
        }
    }

    #[test]
    fn case_a_crucial_bx500_lifetime_98() {
        // Real drive data: ID 202 VALUE=98 RAW=2.
        let data = smart(
            Some("CT240BX500SSD1"),
            vec![attr(202, "Percent_Lifetime_Remain", Some(98), Some(2))],
        );
        let wear = WearAssessment::from_smart(&data);
        assert_eq!(wear.lifetime_remaining, Some(98));
        assert_eq!(wear.wear_consumed, Some(2));
        assert_eq!(wear.percentage_used, None);
        assert_eq!(wear.source, WearSource::PercentLifetimeRemain);
        assert_eq!(wear.confidence, WearConfidence::High);

        let assessment = crate::health::assess(&data, &crate::config::Thresholds::default());
        assert_eq!(assessment.status, crate::health::HealthStatus::Good);
        assert!(assessment.findings.is_empty(), "{:?}", assessment.findings);
    }

    #[test]
    fn case_b_unknown_manufacturer_is_not_interpreted() {
        let data = smart(
            Some("ACME FASTDISK 512"),
            vec![attr(202, "Percent_Lifetime_Remain", Some(50), Some(50))],
        );
        let wear = WearAssessment::from_smart(&data);
        assert_eq!(wear.wear_consumed, None);
        assert_eq!(wear.lifetime_remaining, None);
        assert_eq!(wear.source, WearSource::Unknown);
        assert!(wear.note.as_deref().unwrap().contains("not documented"));

        let assessment = crate::health::assess(&data, &crate::config::Thresholds::default());
        assert_ne!(assessment.status, crate::health::HealthStatus::Critical);
    }

    #[test]
    fn case_c_low_lifetime_is_justifiably_critical() {
        let data = smart(
            Some("CT240BX500SSD1"),
            vec![attr(202, "Percent_Lifetime_Remain", Some(2), Some(98))],
        );
        let wear = WearAssessment::from_smart(&data);
        assert_eq!(wear.lifetime_remaining, Some(2));
        assert_eq!(wear.wear_consumed, Some(98));

        let assessment = crate::health::assess(&data, &crate::config::Thresholds::default());
        assert_eq!(assessment.status, crate::health::HealthStatus::Critical);
        assert!(assessment
            .findings
            .iter()
            .any(|f| f.code == "wear_critical"));
    }

    #[test]
    fn case_d_block_erase_count_is_never_wear() {
        let data = smart(
            Some("CT240BX500SSD1"),
            vec![attr(173, "Ave_Block-Erase_Count", Some(29), Some(29))],
        );
        let wear = WearAssessment::from_smart(&data);
        assert_eq!(wear.wear_consumed, None);
        assert_ne!(wear.wear_consumed, Some(29));
        assert_ne!(wear.lifetime_remaining, Some(71));
        assert_eq!(wear.source, WearSource::Unknown);
        let assessment = crate::health::assess(&data, &crate::config::Thresholds::default());
        assert_eq!(assessment.status, crate::health::HealthStatus::Good);
    }

    #[test]
    fn case_e_missing_invalid_and_out_of_range_values() {
        // No attributes at all.
        let wear = WearAssessment::from_smart(&smart(Some("CT240BX500SSD1"), vec![]));
        assert_eq!(wear.wear_consumed, None);
        assert_eq!(wear.lifetime_remaining, None);

        // Attribute present but without normalized value.
        let wear = WearAssessment::from_smart(&smart(
            Some("CT240BX500SSD1"),
            vec![attr(202, "Percent_Lifetime_Remain", None, Some(2))],
        ));
        assert_eq!(wear.wear_consumed, None);
        assert!(wear
            .note
            .as_deref()
            .unwrap()
            .contains("no normalized value"));

        // Out-of-range normalized value (SMART values are 0-255, percent is 0-100).
        let wear = WearAssessment::from_smart(&smart(
            Some("CT240BX500SSD1"),
            vec![attr(202, "Percent_Lifetime_Remain", Some(255), Some(0))],
        ));
        assert_eq!(wear.wear_consumed, None);
        assert!(wear.note.as_deref().unwrap().contains("outside 0-100"));

        // A genuine 0 means no life left, and is not the same as "missing".
        let wear = WearAssessment::from_smart(&smart(
            Some("CT240BX500SSD1"),
            vec![attr(202, "Percent_Lifetime_Remain", Some(0), Some(100))],
        ));
        assert_eq!(wear.lifetime_remaining, Some(0));
        assert_eq!(wear.wear_consumed, Some(100));
    }

    #[test]
    fn samsung_life_left_is_remaining() {
        let data = smart(
            Some("Samsung SSD 860 EVO 500GB"),
            vec![attr(231, "SSD_Life_Left", Some(92), Some(8))],
        );
        let wear = WearAssessment::from_smart(&data);
        assert_eq!(wear.lifetime_remaining, Some(92));
        assert_eq!(wear.wear_consumed, Some(8));
        assert_eq!(wear.source, WearSource::SsdLifeLeft);
    }

    #[test]
    fn intel_media_wearout_is_remaining() {
        let data = smart(
            Some("INTEL SSDSC2BW240A4"),
            vec![attr(233, "Media_Wearout_Indicator", Some(95), Some(0))],
        );
        let wear = WearAssessment::from_smart(&data);
        assert_eq!(wear.lifetime_remaining, Some(95));
        assert_eq!(wear.wear_consumed, Some(5));
        assert_eq!(wear.source, WearSource::MediaWearoutIndicator);
    }

    #[test]
    fn nvme_percentage_used_is_authoritative() {
        let mut data = smart(Some("Samsung SSD 990 PRO 1TB"), vec![]);
        data.nvme = Some(NvmeSmart {
            percentage_used: Some(4),
            ..Default::default()
        });
        let wear = WearAssessment::from_smart(&data);
        assert_eq!(wear.percentage_used, Some(4));
        assert_eq!(wear.wear_consumed, Some(4));
        assert_eq!(wear.lifetime_remaining, Some(96));
        assert_eq!(wear.source, WearSource::NvmePercentageUsed);
    }

    #[test]
    fn other_vendor_life_left_is_ignored_on_crucial() {
        // ID 231 is only documented for Samsung: on a Crucial disk it must
        // not override the documented ID 202 interpretation.
        let data = smart(
            Some("CT240BX500SSD1"),
            vec![
                attr(202, "Percent_Lifetime_Remain", Some(98), Some(2)),
                attr(231, "SSD_Life_Left", Some(40), Some(60)),
            ],
        );
        let wear = WearAssessment::from_smart(&data);
        assert_eq!(wear.wear_consumed, Some(2));
        assert_eq!(wear.lifetime_remaining, Some(98));
        assert_eq!(wear.source, WearSource::PercentLifetimeRemain);
        assert!(wear.note.as_deref().unwrap().contains("not documented"));
    }

    #[test]
    fn conflicting_duplicate_indicators_are_reported_unknown() {
        // Malformed/vendor-quirky table exposing two different life values.
        let data = smart(
            Some("Samsung SSD 860 EVO"),
            vec![
                attr(231, "SSD_Life_Left", Some(92), Some(8)),
                attr(231, "SSD_Life_Left", Some(40), Some(60)),
            ],
        );
        let wear = WearAssessment::from_smart(&data);
        assert_eq!(wear.wear_consumed, None);
        assert!(wear.note.as_deref().unwrap().contains("Conflicting"));
    }

    #[test]
    fn labels_never_hide_unknown_as_zero() {
        let unknown = WearAssessment::unknown();
        assert_eq!(unknown.lifetime_label(), "N/A");
        assert_eq!(unknown.wear_label(), "N/A");
        let known = WearAssessment {
            lifetime_remaining: Some(98),
            wear_consumed: Some(2),
            ..WearAssessment::unknown()
        };
        assert_eq!(known.lifetime_label(), "98%");
        assert_eq!(known.wear_label(), "2%");
    }

    #[test]
    fn vendor_detection_covers_major_families() {
        assert_eq!(
            Vendor::from_model(Some("CT240BX500SSD1")),
            Vendor::CrucialMicron
        );
        assert_eq!(
            Vendor::from_model(Some("Micron 1100 SATA")),
            Vendor::CrucialMicron
        );
        assert_eq!(
            Vendor::from_model(Some("Samsung SSD 870 EVO")),
            Vendor::Samsung
        );
        assert_eq!(
            Vendor::from_model(Some("INTEL SSDSC2KW256G8")),
            Vendor::Intel
        );
        assert_eq!(Vendor::from_model(Some("KINGSTON SA400S37")), Vendor::Other);
        assert_eq!(Vendor::from_model(Some("WDC WDS500G2B0A")), Vendor::Other);
        assert_eq!(Vendor::from_model(Some("ST4000DM004")), Vendor::Other);
        assert_eq!(Vendor::from_model(None), Vendor::Other);
    }
}
