//! SCSI/SAS error counter parsing (smartctl JSON log pages).

use super::model::{ScsiSmart, SmartData};
use super::pointer_u64;
use serde_json::Value;

/// Parse the SCSI-specific sections of smartctl JSON.
pub fn parse(v: &Value) -> Option<ScsiSmart> {
    let grown = pointer_u64(v, "/scsi_grown_defect_list");
    let read = pointer_u64(v, "/scsi_error_counter_log/read/total_uncorrected_errors");
    let write = pointer_u64(v, "/scsi_error_counter_log/write/total_uncorrected_errors");
    let verify = pointer_u64(v, "/scsi_error_counter_log/verify/total_uncorrected_errors");
    let non_medium = pointer_u64(v, "/scsi_error_counter_log/non_medium_errors");
    if grown.is_none()
        && read.is_none()
        && write.is_none()
        && verify.is_none()
        && non_medium.is_none()
    {
        return None;
    }
    Some(ScsiSmart {
        grown_defect_list: grown,
        read_uncorrected_errors: read,
        write_uncorrected_errors: write,
        verify_uncorrected_errors: verify,
        non_medium_errors: non_medium,
    })
}

pub fn apply(data: &mut SmartData, v: &Value) {
    if let Some(scsi) = parse(v) {
        data.scsi = Some(scsi);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_scsi_counters() {
        let v = json!({
            "scsi_grown_defect_list": 3,
            "scsi_error_counter_log": {
                "read": {"total_uncorrected_errors": 2},
                "write": {"total_uncorrected_errors": 0},
                "verify": {"total_uncorrected_errors": 1}
            }
        });
        let s = parse(&v).unwrap();
        assert_eq!(s.grown_defect_list, Some(3));
        assert_eq!(s.read_uncorrected_errors, Some(2));
        assert_eq!(s.write_uncorrected_errors, Some(0));
        assert_eq!(s.verify_uncorrected_errors, Some(1));
    }

    #[test]
    fn absent_scsi_data_is_none() {
        assert!(parse(&json!({})).is_none());
    }
}
