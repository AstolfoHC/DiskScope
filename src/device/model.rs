//! Device domain model shared by the detector, SMART readers and front-ends.

use serde::Serialize;
use std::fmt;
use std::path::PathBuf;

/// Physical nature of the storage device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiskType {
    Hdd,
    Ssd,
    Nvme,
    Unknown,
}

impl DiskType {
    pub fn label(self) -> &'static str {
        match self {
            DiskType::Hdd => "HDD",
            DiskType::Ssd => "SSD",
            DiskType::Nvme => "NVMe",
            DiskType::Unknown => "Unknown",
        }
    }
}

impl fmt::Display for DiskType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Physical/logical interface used by the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Interface {
    Sata,
    Nvme,
    Sas,
    Usb,
    Virtio,
    Mmc,
    Unknown,
}

impl Interface {
    pub fn label(self) -> &'static str {
        match self {
            Interface::Sata => "SATA",
            Interface::Nvme => "NVMe",
            Interface::Sas => "SAS",
            Interface::Usb => "USB",
            Interface::Virtio => "Virtio",
            Interface::Mmc => "MMC",
            Interface::Unknown => "Unknown",
        }
    }
}

impl fmt::Display for Interface {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Everything we know about a block device before asking it for SMART data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeviceInfo {
    /// Device node, e.g. `/dev/sda`.
    pub path: PathBuf,
    /// Kernel name, e.g. `sda`.
    pub name: String,
    pub vendor: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub firmware: Option<String>,
    pub capacity_bytes: Option<u64>,
    pub disk_type: DiskType,
    pub interface: Interface,
    pub removable: bool,
    pub rotational: Option<bool>,
    /// sysfs directory of the block device (when detected through sysfs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sysfs_path: Option<PathBuf>,
    /// Device type hint from `smartctl --scan` (`sat`, `nvme`, `scsi`, ...).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smart_type: Option<String>,
}

impl DeviceInfo {
    /// Stable identity used as history key. Serial when available, otherwise
    /// a model/path-derived key.
    pub fn key(&self) -> String {
        if let Some(serial) = self.serial.as_deref().filter(|s| !s.is_empty()) {
            return serial.to_string();
        }
        let model = self
            .model
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("unknown");
        format!("{model}@{}", self.path.display())
    }

    pub fn display_name(&self) -> String {
        match (&self.vendor, &self.model) {
            (Some(v), Some(m)) => format!("{v} {m}"),
            (None, Some(m)) => m.clone(),
            (Some(v), None) => v.clone(),
            _ => self.name.clone(),
        }
    }

    pub fn capacity_human(&self) -> String {
        self.capacity_bytes
            .map(crate::util::format_bytes)
            .unwrap_or_else(|| "n/a".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> DeviceInfo {
        DeviceInfo {
            path: "/dev/sda".into(),
            name: "sda".into(),
            vendor: Some("Samsung".into()),
            model: Some("SSD 860".into()),
            serial: Some("S123".into()),
            firmware: None,
            capacity_bytes: Some(500_107_862_016),
            disk_type: DiskType::Ssd,
            interface: Interface::Sata,
            removable: false,
            rotational: Some(false),
            sysfs_path: None,
            smart_type: None,
        }
    }

    #[test]
    fn key_prefers_serial() {
        assert_eq!(sample().key(), "S123");
    }

    #[test]
    fn key_falls_back_to_model_and_path() {
        let mut d = sample();
        d.serial = None;
        assert_eq!(d.key(), "SSD 860@/dev/sda");
    }

    #[test]
    fn display_name_joins_vendor_and_model() {
        assert_eq!(sample().display_name(), "Samsung SSD 860");
    }
}
