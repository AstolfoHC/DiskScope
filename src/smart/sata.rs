//! SATA/ATA SMART parsing from smartctl JSON.

use super::model::{AttributeKind, SmartAttribute, SmartData};
use super::{first_integer, json_str, json_u64, json_u8, pointer_u64};
use serde_json::Value;

fn parse_attribute(item: &Value) -> Option<SmartAttribute> {
    let id = item.get("id").and_then(json_u8)?;
    let name = item
        .get("name")
        .and_then(json_str)
        .unwrap_or_else(|| format!("Attribute {id}"));
    let prefailure = item
        .pointer("/flags/prefailure")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let when_failed = item.get("when_failed").and_then(json_str);
    Some(SmartAttribute {
        id,
        name,
        kind: AttributeKind::from_id(id),
        value: item.get("value").and_then(json_u8),
        worst: item.get("worst").and_then(json_u8),
        threshold: item.get("thresh").and_then(json_u8),
        raw_value: item.pointer("/raw/value").and_then(json_u64),
        raw_string: item.pointer("/raw/string").and_then(json_str),
        prefailure,
        failing: when_failed.is_some(),
    })
}

/// Parse the `ata_smart_attributes.table` array.
pub fn parse_attributes(v: &Value) -> Vec<SmartAttribute> {
    v.pointer("/ata_smart_attributes/table")
        .and_then(|t| t.as_array())
        .map(|table| table.iter().filter_map(parse_attribute).collect())
        .unwrap_or_default()
}

/// Fill SATA-specific fields (attributes, error log, self-test log, fallbacks).
pub fn apply(data: &mut SmartData, v: &Value) {
    data.attributes = parse_attributes(v);

    data.error_log_entries = pointer_u64(v, "/ata_smart_error_log/summary/count")
        .or_else(|| pointer_u64(v, "/ata_smart_error_log/extended/summary/count"));

    data.self_test_failures = count_failed_self_tests(v);

    // Fall back to attributes when smartctl did not expose top-level fields.
    if data.temperature_c.is_none() {
        if let Some(attr) = data.attribute(AttributeKind::Temperature) {
            data.temperature_c = attr
                .raw_string
                .as_deref()
                .and_then(first_integer)
                .filter(|t| *t > 0 && *t < 150)
                .map(|t| t as i64)
                .or_else(|| {
                    attr.raw_value
                        .map(|raw| (raw & 0xFF) as i64)
                        .filter(|t| *t > 0 && *t < 150)
                });
        }
    }
    if data.power_on_hours.is_none() {
        data.power_on_hours = data.attribute_raw(AttributeKind::PowerOnHours);
    }
    if data.power_cycles.is_none() {
        data.power_cycles = data.attribute_raw(AttributeKind::PowerCycles);
    }
}

fn count_failed_self_tests(v: &Value) -> Option<u64> {
    let mut total = 0u64;
    let mut found = false;
    for log in ["standard", "extended"] {
        if let Some(table) = v
            .pointer(&format!("/ata_smart_self_test_log/{log}/table"))
            .and_then(|t| t.as_array())
        {
            found = true;
            for entry in table {
                let status = entry
                    .pointer("/status/string")
                    .and_then(|s| s.as_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let failed = (status.contains("fail") || status.contains("error"))
                    && !status.contains("without error");
                if failed {
                    total += 1;
                }
            }
        }
    }
    found.then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_attributes_and_kinds() {
        let v = json!({
            "ata_smart_attributes": { "table": [
                {"id": 5, "name": "Reallocated_Sector_Ct", "value": 100, "worst": 100, "thresh": 10,
                 "when_failed": "", "flags": {"prefailure": true},
                 "raw": {"value": 3, "string": "3"}},
                {"id": 9, "name": "Power_On_Hours", "value": 90, "worst": 90, "thresh": 0,
                 "flags": {"prefailure": false}, "raw": {"value": 12345, "string": "12345h+00m"}},
                {"id": 194, "name": "Temperature_Celsius", "value": 70, "worst": 50, "thresh": 0,
                 "flags": {}, "raw": {"value": 0x00280023, "string": "35 (Min/Max 28/40)"}}
            ]}
        });
        let attrs = parse_attributes(&v);
        assert_eq!(attrs.len(), 3);
        assert_eq!(attrs[0].kind, AttributeKind::ReallocatedSectors);
        assert_eq!(attrs[0].raw_value, Some(3));
        assert!(attrs[0].prefailure);
        assert!(!attrs[0].failing);
        assert_eq!(attrs[1].kind, AttributeKind::PowerOnHours);
        assert_eq!(attrs[2].kind, AttributeKind::Temperature);
    }

    #[test]
    fn apply_uses_attribute_fallbacks() {
        let v = json!({
            "ata_smart_attributes": { "table": [
                {"id": 9, "name": "Power_On_Hours", "value": 90, "raw": {"value": 777}},
                {"id": 194, "name": "Temperature_Celsius", "value": 70, "raw": {"value": 33, "string": "33"}}
            ]},
            "ata_smart_error_log": {"summary": {"count": 4}}
        });
        let mut data = SmartData::default();
        apply(&mut data, &v);
        assert_eq!(data.power_on_hours, Some(777));
        assert_eq!(data.temperature_c, Some(33));
        assert_eq!(data.error_log_entries, Some(4));
    }

    #[test]
    fn missing_attributes_are_none_not_zero() {
        let v = json!({});
        let mut data = SmartData::default();
        apply(&mut data, &v);
        assert!(data.attributes.is_empty());
        assert_eq!(data.reallocated_sectors(), None);
        assert_eq!(data.temperature_c, None);
    }

    #[test]
    fn failed_self_tests_are_counted() {
        let v = json!({
            "ata_smart_self_test_log": {
                "standard": {"table": [
                    {"status": {"string": "Completed without error"}},
                    {"status": {"string": "Self-test routine failed"}}
                ]}
            }
        });
        let mut data = SmartData::default();
        apply(&mut data, &v);
        assert_eq!(data.self_test_failures, Some(1));
    }
}
