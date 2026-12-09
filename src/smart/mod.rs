//! SMART acquisition and parsing.

pub mod model;
pub mod nvme;
pub mod reader;
pub mod runner;
pub mod sata;
pub mod scsi;

pub use model::{
    AttributeKind, NvmeSmart, ScsiSmart, SmartAttribute, SmartData, SmartMessage, SmartSource,
};
pub use reader::SmartReader;
pub use runner::{CommandOutput, CommandRunner, SystemRunner};

use serde_json::Value;

/// Read an unsigned integer from a JSON value (tolerating signed encodings).
pub(crate) fn json_u64(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_i64().and_then(|i| u64::try_from(i).ok()))
}

pub(crate) fn json_u8(v: &Value) -> Option<u8> {
    json_u64(v).and_then(|n| u8::try_from(n).ok())
}

pub(crate) fn json_str(v: &Value) -> Option<String> {
    v.as_str()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// `pointer_u64(value, "/a/b/c")` with an `Option` result.
pub(crate) fn pointer_u64(v: &Value, pointer: &str) -> Option<u64> {
    v.pointer(pointer).and_then(json_u64)
}

pub(crate) fn pointer_str(v: &Value, pointer: &str) -> Option<String> {
    v.pointer(pointer).and_then(json_str)
}

pub(crate) fn pointer_bool(v: &Value, pointer: &str) -> Option<bool> {
    v.pointer(pointer).and_then(|x| x.as_bool())
}

/// NVMe temperature fields are Kelvin in the raw log page. smartctl usually
/// converts to Celsius, nvme-cli JSON keeps Kelvin. Values above 200 cannot be
/// Celsius for a disk, so normalize them.
pub(crate) fn normalize_temperature_c(raw: u64) -> i64 {
    if raw > 200 {
        raw as i64 - 273
    } else {
        raw as i64
    }
}

/// Extract the first decimal integer from a free-form string.
pub(crate) fn first_integer(s: &str) -> Option<u64> {
    let mut digits = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !digits.is_empty() {
            break;
        }
    }
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// Fill identification gaps in a sysfs-discovered device from SMART data.
/// This keeps the history key stable even when sysfs lacks the serial.
pub fn enrich_device(device: &mut crate::device::DeviceInfo, smart: &SmartData) {
    if device.serial.as_deref().unwrap_or("").is_empty() {
        device.serial = smart.serial_number.clone();
    }
    if device.model.as_deref().unwrap_or("").is_empty() {
        device.model = smart.model_name.clone();
    }
    if device.firmware.as_deref().unwrap_or("").is_empty() {
        device.firmware = smart.firmware_version.clone();
    }
    if device.capacity_bytes.is_none() {
        device.capacity_bytes = smart.capacity_bytes;
    }
}

/// Device with SMART-derived identification merged in.
pub fn effective_device(
    device: &crate::device::DeviceInfo,
    smart: &SmartData,
) -> crate::device::DeviceInfo {
    let mut d = device.clone();
    enrich_device(&mut d, smart);
    d
}
