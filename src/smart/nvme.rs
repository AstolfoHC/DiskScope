//! NVMe SMART parsing from smartctl JSON and nvme-cli JSON.

use super::model::{NvmeSmart, SmartData};
use super::{json_str, json_u64, normalize_temperature_c, pointer_u64};
use serde_json::Value;

fn field(log: &Value, names: &[&str]) -> Option<u64> {
    names
        .iter()
        .find_map(|name| log.get(*name).and_then(json_u64))
}

fn u8_field(log: &Value, names: &[&str]) -> Option<u8> {
    field(log, names).and_then(|n| u8::try_from(n).ok())
}

/// Parse the NVMe health log section of smartctl JSON.
pub fn parse_smartctl(v: &Value) -> Option<NvmeSmart> {
    let log = v.get("nvme_smart_health_information_log")?;
    Some(NvmeSmart {
        critical_warning: u8_field(log, &["critical_warning"]),
        temperature_c: field(log, &["temperature"]).map(normalize_temperature_c),
        available_spare: u8_field(log, &["available_spare", "avail_spare"]),
        available_spare_threshold: u8_field(log, &["available_spare_threshold", "spare_thresh"]),
        percentage_used: u8_field(log, &["percentage_used", "percent_used"]),
        data_units_read: field(log, &["data_units_read"]),
        data_units_written: field(log, &["data_units_written"]),
        host_read_commands: field(log, &["host_reads", "host_read_commands"]),
        host_write_commands: field(log, &["host_writes", "host_write_commands"]),
        controller_busy_minutes: field(log, &["controller_busy_time", "controller_busy_minutes"]),
        power_cycles: field(log, &["power_cycles"]),
        power_on_hours: field(log, &["power_on_hours"]),
        unsafe_shutdowns: field(log, &["unsafe_shutdowns"]),
        media_errors: field(log, &["media_errors"]),
        num_err_log_entries: field(log, &["num_err_log_entries"]),
        warning_temp_minutes: field(log, &["warning_temp_time", "warning_temp_minutes"]),
        critical_comp_minutes: field(log, &["critical_comp_time", "critical_comp_minutes"]),
    })
}

/// Parse `nvme smart-log --output-format=json` and optionally
/// `nvme id-ctrl --output-format=json`.
pub fn parse_nvme_cli(
    smart: &Value,
    id_ctrl: Option<&Value>,
) -> (NvmeSmart, Option<String>, Option<String>, Option<String>) {
    let log = smart;
    let nvme = NvmeSmart {
        critical_warning: u8_field(log, &["critical_warning"]),
        temperature_c: field(log, &["temperature"]).map(normalize_temperature_c),
        available_spare: u8_field(log, &["avail_spare", "available_spare"]),
        available_spare_threshold: u8_field(log, &["spare_thresh", "available_spare_threshold"]),
        percentage_used: u8_field(log, &["percent_used", "percentage_used"]),
        data_units_read: field(log, &["data_units_read"]),
        data_units_written: field(log, &["data_units_written"]),
        host_read_commands: field(log, &["host_read_commands", "host_reads"]),
        host_write_commands: field(log, &["host_write_commands", "host_writes"]),
        controller_busy_minutes: field(log, &["controller_busy_time"]),
        power_cycles: field(log, &["power_cycles"]),
        power_on_hours: field(log, &["power_on_hours"]),
        unsafe_shutdowns: field(log, &["unsafe_shutdowns"]),
        media_errors: field(log, &["media_errors"]),
        num_err_log_entries: field(log, &["num_err_log_entries"]),
        warning_temp_minutes: field(log, &["warning_temp_time"]),
        critical_comp_minutes: field(log, &["critical_comp_time"]),
    };
    let (model, serial, firmware) = if let Some(id) = id_ctrl {
        (
            id.get("mn").and_then(json_str),
            id.get("sn").and_then(json_str),
            id.get("fr").and_then(json_str),
        )
    } else {
        (None, None, None)
    };
    (nvme, model, serial, firmware)
}

/// Fill NVMe-derived top-level fields (temperature, power-on time, ...).
pub fn apply(data: &mut SmartData, nvme: NvmeSmart) {
    if data.temperature_c.is_none() {
        data.temperature_c = nvme.temperature_c;
    }
    if data.power_on_hours.is_none() {
        data.power_on_hours = nvme.power_on_hours;
    }
    if data.power_cycles.is_none() {
        data.power_cycles = nvme.power_cycles;
    }
    if data.error_log_entries.is_none() {
        data.error_log_entries = nvme.num_err_log_entries;
    }
    data.nvme = Some(nvme);
}

/// smartctl may put the NVMe temperature at the top level too.
pub fn top_level_temperature(v: &Value) -> Option<i64> {
    pointer_u64(v, "/temperature/current").map(normalize_temperature_c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_smartctl_nvme_log() {
        let v = json!({
            "nvme_smart_health_information_log": {
                "critical_warning": 0,
                "temperature": 38,
                "available_spare": 100,
                "available_spare_threshold": 10,
                "percentage_used": 4,
                "data_units_read": 123456,
                "data_units_written": 654321,
                "host_reads": 1000,
                "host_writes": 2000,
                "controller_busy_time": 42,
                "power_cycles": 100,
                "power_on_hours": 500,
                "unsafe_shutdowns": 7,
                "media_errors": 0,
                "num_err_log_entries": 2
            }
        });
        let n = parse_smartctl(&v).unwrap();
        assert_eq!(n.temperature_c, Some(38));
        assert_eq!(n.available_spare, Some(100));
        assert_eq!(n.percentage_used, Some(4));
        assert_eq!(n.media_errors, Some(0));
        assert_eq!(n.num_err_log_entries, Some(2));
        assert_eq!(n.data_written_bytes(), Some(654_321 * 512_000));
        assert!(n.critical_warnings().is_empty());
    }

    #[test]
    fn missing_nvme_log_is_none() {
        assert!(parse_smartctl(&json!({})).is_none());
    }

    #[test]
    fn kelvin_is_normalized_to_celsius() {
        let v = json!({"nvme_smart_health_information_log": {"temperature": 310}});
        let n = parse_smartctl(&v).unwrap();
        assert_eq!(n.temperature_c, Some(37));
    }

    #[test]
    fn critical_warning_bits_are_decoded() {
        let n = NvmeSmart {
            critical_warning: Some(0x01 | 0x04),
            ..Default::default()
        };
        let warnings = n.critical_warnings();
        assert_eq!(warnings.len(), 2);
        assert!(warnings[0].contains("spare"));
        assert!(warnings[1].contains("reliability"));
    }

    #[test]
    fn nvme_cli_fields_are_parsed() {
        let smart = json!({
            "critical_warning": 0,
            "temperature": 300,
            "avail_spare": 100,
            "spare_thresh": 10,
            "percent_used": 3,
            "power_on_hours": 123,
            "power_cycles": 45,
            "media_errors": 1,
            "num_err_log_entries": 9
        });
        let id = json!({"mn": "Samsung SSD 990 PRO", "sn": "ABC123", "fr": "1B2Q"});
        let (n, model, serial, fw) = parse_nvme_cli(&smart, Some(&id));
        assert_eq!(n.temperature_c, Some(27));
        assert_eq!(n.available_spare, Some(100));
        assert_eq!(model.as_deref(), Some("Samsung SSD 990 PRO"));
        assert_eq!(serial.as_deref(), Some("ABC123"));
        assert_eq!(fw.as_deref(), Some("1B2Q"));
    }
}
