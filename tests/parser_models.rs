//! Parser tests against realistic smartctl JSON fixtures for several drive
//! families. Uses the public library API and a fake command runner.

use diskscope::config::Thresholds;
use diskscope::device::{DeviceInfo, DiskType, Interface};
use diskscope::health::{self, HealthStatus};
use diskscope::smart::{CommandOutput, CommandRunner, SmartData, SmartReader};
use diskscope::wear::{WearAssessment, WearSource};
use std::path::{Path, PathBuf};

struct FixtureRunner {
    output: CommandOutput,
}

impl CommandRunner for FixtureRunner {
    fn find(&self, program: &str) -> Option<PathBuf> {
        (program == "smartctl").then(|| PathBuf::from("/fake/smartctl"))
    }

    fn run(&self, _program: &Path, _args: &[String]) -> Result<CommandOutput, String> {
        Ok(self.output.clone())
    }
}

fn device(name: &str, interface: Interface) -> DeviceInfo {
    DeviceInfo {
        path: format!("/dev/{name}").into(),
        name: name.to_string(),
        vendor: None,
        model: None,
        serial: None,
        firmware: None,
        capacity_bytes: None,
        disk_type: if interface == Interface::Nvme {
            DiskType::Nvme
        } else {
            DiskType::Unknown
        },
        interface,
        removable: false,
        rotational: None,
        sysfs_path: None,
        smart_type: None,
    }
}

fn read_fixture(name: &str, interface: Interface, dev_name: &str) -> SmartData {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    let content = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("cannot read fixture {}: {e}", path.display()));
    let runner = FixtureRunner {
        output: CommandOutput {
            success: true,
            exit_code: Some(0),
            stdout: content,
            stderr: Vec::new(),
        },
    };
    let reader = SmartReader::new(runner);
    reader.read(&device(dev_name, interface))
}

#[test]
fn samsung_sata_ssd_parses_everything_relevant() {
    let smart = read_fixture("sata_ssd_samsung.json", Interface::Sata, "sda");
    assert!(smart.available);
    assert_eq!(
        smart.model_name.as_deref(),
        Some("Samsung SSD 860 EVO 500GB")
    );
    assert_eq!(smart.serial_number.as_deref(), Some("S3Z1NB0K123456"));
    assert_eq!(smart.firmware_version.as_deref(), Some("RVT04B6Q"));
    assert_eq!(smart.temperature_c, Some(31));
    assert_eq!(smart.power_on_hours, Some(12345));
    assert_eq!(smart.power_cycles, Some(678));
    assert_eq!(smart.reallocated_sectors(), Some(0));
    assert_eq!(smart.pending_sectors(), Some(0));
    assert_eq!(smart.udma_crc_errors(), Some(0));
    let wear = diskscope::wear::WearAssessment::from_smart(&smart);
    assert_eq!(wear.lifetime_remaining, Some(92));
    assert_eq!(wear.wear_consumed, Some(8));
    assert_eq!(smart.overall_passed, Some(true));
    assert_eq!(smart.error_log_entries, Some(3));
    assert_eq!(smart.attributes.len(), 12);
    assert_eq!(smart.rotation_rate, Some(0));
    assert!(smart.nvme.is_none());
}

#[test]
fn seagate_sata_hdd_parses() {
    let smart = read_fixture("sata_hdd_seagate.json", Interface::Sata, "sdb");
    assert_eq!(smart.model_name.as_deref(), Some("ST4000DM004-2CV104"));
    assert_eq!(smart.rotation_rate, Some(7200));
    assert_eq!(smart.power_on_hours, Some(30000));
    assert_eq!(smart.power_cycles, Some(1200));
    assert_eq!(smart.temperature_c, Some(38));
    assert_eq!(smart.reallocated_sectors(), Some(0));
    assert_eq!(
        smart.self_test_failures, None,
        "no self-test log -> unknown, not zero"
    );
}

#[test]
fn crucial_bx500_percent_lifetime_is_lifetime_not_wear() {
    let smart = read_fixture("sata_ssd_crucial_bx500.json", Interface::Sata, "sda");
    let wear = WearAssessment::from_smart(&smart);
    assert_eq!(wear.lifetime_remaining, Some(98));
    assert_eq!(wear.wear_consumed, Some(2));
    assert_eq!(wear.percentage_used, None);
    assert_eq!(wear.source, WearSource::PercentLifetimeRemain);
    // ID 173 (raw 29, normalized 2) must never become a wear percentage.
    assert_ne!(wear.wear_consumed, Some(29));
    assert_ne!(wear.wear_consumed, Some(98));

    let assessment = health::assess(&smart, &Thresholds::default());
    assert_eq!(assessment.status, HealthStatus::Good);
    assert!(assessment.findings.is_empty(), "{:?}", assessment.findings);
}

#[test]
fn samsung_nvme_parses_smart_log() {
    let smart = read_fixture("nvme_samsung.json", Interface::Nvme, "nvme0n1");
    assert_eq!(smart.model_name.as_deref(), Some("Samsung SSD 990 PRO 1TB"));
    assert_eq!(smart.temperature_c, Some(38));
    let nvme = smart.nvme.as_ref().expect("NVMe log");
    assert_eq!(nvme.critical_warning, Some(0));
    assert_eq!(nvme.available_spare, Some(100));
    assert_eq!(nvme.available_spare_threshold, Some(10));
    assert_eq!(nvme.percentage_used, Some(4));
    assert_eq!(nvme.media_errors, Some(0));
    assert_eq!(nvme.num_err_log_entries, Some(2));
    assert_eq!(nvme.data_units_written, Some(23_456_789));
    assert_eq!(nvme.data_written_bytes(), Some(23_456_789 * 512_000));
    assert!(nvme.critical_warnings().is_empty());

    let assessment = health::assess(&smart, &Thresholds::default());
    assert_eq!(assessment.status, HealthStatus::Good);
}

#[test]
fn nvme_critical_warning_escalates_health() {
    let smart = read_fixture("nvme_critical.json", Interface::Nvme, "nvme0n1");
    let nvme = smart.nvme.as_ref().unwrap();
    assert_eq!(nvme.critical_warning, Some(5));
    assert_eq!(nvme.critical_warnings().len(), 2);
    assert_eq!(nvme.available_spare, Some(4));
    assert_eq!(nvme.percentage_used, Some(98));
    assert_eq!(nvme.media_errors, Some(12));

    let assessment = health::assess(&smart, &Thresholds::default());
    assert_eq!(assessment.status, HealthStatus::Critical);
    assert!(assessment
        .findings
        .iter()
        .any(|f| f.code == "nvme_critical_warning"));
    assert!(assessment
        .findings
        .iter()
        .any(|f| f.code == "nvme_available_spare"));
    assert!(assessment
        .findings
        .iter()
        .any(|f| f.code == "wear_critical"));
}

#[test]
fn sas_hdd_scsi_counters_parse() {
    let smart = read_fixture("sas_hdd.json", Interface::Sas, "sdc");
    assert_eq!(smart.model_name.as_deref(), Some("SEAGATE ST1200MM0009"));
    assert_eq!(smart.rotation_rate, Some(10000));
    assert_eq!(smart.temperature_c, Some(32));
    let scsi = smart.scsi.as_ref().expect("SCSI counters");
    assert_eq!(scsi.grown_defect_list, Some(1));
    assert_eq!(scsi.read_uncorrected_errors, Some(0));
    assert_eq!(scsi.write_uncorrected_errors, Some(0));

    let assessment = health::assess(&smart, &Thresholds::default());
    assert_eq!(assessment.status, HealthStatus::Warning);
    assert!(assessment
        .findings
        .iter()
        .any(|f| f.code == "scsi_grown_defects"));
}

#[test]
fn permission_denied_fixture_is_unknown_not_failed() {
    let smart = read_fixture("permission_denied.json", Interface::Sata, "sda");
    assert!(!smart.available);
    assert!(smart.permission_denied);
    assert!(smart
        .messages
        .iter()
        .any(|m| m.text.to_ascii_lowercase().contains("permission denied")));
    assert!(smart.messages.iter().any(|m| m.text.contains("sudo")));
    let assessment = health::assess(&smart, &Thresholds::default());
    assert_eq!(assessment.status, HealthStatus::Unknown);
}

#[test]
fn warning_fixture_is_warning() {
    let smart = read_fixture("sata_warning.json", Interface::Sata, "sda");
    assert_eq!(smart.reallocated_sectors(), Some(8));
    assert_eq!(smart.udma_crc_errors(), Some(4));
    let assessment = health::assess(&smart, &Thresholds::default());
    assert_eq!(assessment.status, HealthStatus::Warning);
    assert!(assessment
        .findings
        .iter()
        .any(|f| f.code == "reallocated_sectors"));
}

#[test]
fn failing_fixture_is_critical_with_context() {
    let smart = read_fixture("sata_failing.json", Interface::Sata, "sda");
    assert_eq!(smart.overall_passed, Some(false));
    assert_eq!(smart.reallocated_sectors(), Some(148));
    assert_eq!(smart.pending_sectors(), Some(32));
    assert_eq!(smart.offline_uncorrectable(), Some(16));
    let assessment = health::assess(&smart, &Thresholds::default());
    assert_eq!(assessment.status, HealthStatus::Critical);
    let codes: Vec<&str> = assessment
        .findings
        .iter()
        .map(|f| f.code.as_str())
        .collect();
    assert!(codes.contains(&"smart_overall_failed"), "{codes:?}");
    assert!(codes.contains(&"media_degradation"), "{codes:?}");
    assert!(codes.contains(&"attribute_failing"), "{codes:?}");
    assert!(codes.contains(&"temperature_warning"), "{codes:?}");
}

#[test]
fn smart_data_serializes_to_valid_json_with_nulls_for_unknown() {
    let smart = read_fixture("sata_hdd_seagate.json", Interface::Sata, "sdb");
    let value = serde_json::to_value(&smart).unwrap();
    assert!(value["model_name"].is_string());
    assert_eq!(value["nvme"], serde_json::Value::Null);
    assert_eq!(value["power_cycles"], serde_json::json!(1200));
    // Absent SATA attributes stay null, never 0.
    assert_eq!(
        value["attributes"][0]["raw_value"],
        serde_json::json!(142376104)
    );
}
