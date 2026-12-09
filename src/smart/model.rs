//! Normalized SMART data model. Every field that a drive may not expose is an
//! `Option`; absent data is never rendered as zero.

use serde::Serialize;

/// Which tool produced the data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SmartSource {
    Smartctl,
    NvmeCli,
    #[default]
    None,
}

impl SmartSource {
    pub fn label(self) -> &'static str {
        match self {
            SmartSource::Smartctl => "smartctl",
            SmartSource::NvmeCli => "nvme-cli",
            SmartSource::None => "none",
        }
    }
}

/// Semantic role of a SATA SMART attribute, independent of vendor naming.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AttributeKind {
    RawReadErrors,
    StartStopCount,
    ReallocatedSectors,
    PendingSectors,
    OfflineUncorrectable,
    PowerOnHours,
    PowerCycles,
    Temperature,
    UdmaCrcErrors,
    WearLeveling,
    SsdLifeLeft,
    MediaWearout,
    LoadCycles,
    UnsafeShutdowns,
    TotalLbaWritten,
    TotalLbaRead,
    Other,
}

impl AttributeKind {
    /// Map the standardized SMART attribute ID to a semantic role.
    ///
    /// Vendors reuse IDs differently, so IDs 231/233 are interpreted as wear
    /// indicators only when their names look like wear attributes; the caller
    /// keeps the raw name for display.
    pub fn from_id(id: u8) -> Self {
        match id {
            1 => AttributeKind::RawReadErrors,
            4 => AttributeKind::StartStopCount,
            5 => AttributeKind::ReallocatedSectors,
            9 => AttributeKind::PowerOnHours,
            12 => AttributeKind::PowerCycles,
            190 | 194 => AttributeKind::Temperature,
            173 | 177 => AttributeKind::WearLeveling,
            192 => AttributeKind::UnsafeShutdowns,
            193 => AttributeKind::LoadCycles,
            197 => AttributeKind::PendingSectors,
            198 => AttributeKind::OfflineUncorrectable,
            199 => AttributeKind::UdmaCrcErrors,
            231 => AttributeKind::SsdLifeLeft,
            233 => AttributeKind::MediaWearout,
            241 => AttributeKind::TotalLbaWritten,
            242 => AttributeKind::TotalLbaRead,
            _ => AttributeKind::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AttributeKind::RawReadErrors => "Raw read errors",
            AttributeKind::StartStopCount => "Start/stop count",
            AttributeKind::ReallocatedSectors => "Reallocated sectors",
            AttributeKind::PendingSectors => "Pending sectors",
            AttributeKind::OfflineUncorrectable => "Offline uncorrectable",
            AttributeKind::PowerOnHours => "Power-on hours",
            AttributeKind::PowerCycles => "Power cycles",
            AttributeKind::Temperature => "Temperature",
            AttributeKind::UdmaCrcErrors => "UDMA CRC errors",
            AttributeKind::WearLeveling => "Wear leveling",
            AttributeKind::SsdLifeLeft => "SSD life left",
            AttributeKind::MediaWearout => "Media wearout",
            AttributeKind::LoadCycles => "Load cycles",
            AttributeKind::UnsafeShutdowns => "Unsafe shutdowns",
            AttributeKind::TotalLbaWritten => "LBAs written",
            AttributeKind::TotalLbaRead => "LBAs read",
            AttributeKind::Other => "Other",
        }
    }
}

/// One SATA SMART attribute as reported by smartctl.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SmartAttribute {
    pub id: u8,
    pub name: String,
    pub kind: AttributeKind,
    pub value: Option<u8>,
    pub worst: Option<u8>,
    pub threshold: Option<u8>,
    pub raw_value: Option<u64>,
    pub raw_string: Option<String>,
    /// Attribute is prefailure (vendor says it can indicate imminent loss).
    pub prefailure: bool,
    /// Vendor flags the attribute as currently failing (`when_failed`).
    pub failing: bool,
}

/// NVMe SMART/Health log page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct NvmeSmart {
    pub critical_warning: Option<u8>,
    pub temperature_c: Option<i64>,
    pub available_spare: Option<u8>,
    pub available_spare_threshold: Option<u8>,
    pub percentage_used: Option<u8>,
    pub data_units_read: Option<u64>,
    pub data_units_written: Option<u64>,
    pub host_read_commands: Option<u64>,
    pub host_write_commands: Option<u64>,
    pub controller_busy_minutes: Option<u64>,
    pub power_cycles: Option<u64>,
    pub power_on_hours: Option<u64>,
    pub unsafe_shutdowns: Option<u64>,
    pub media_errors: Option<u64>,
    pub num_err_log_entries: Option<u64>,
    pub warning_temp_minutes: Option<u64>,
    pub critical_comp_minutes: Option<u64>,
}

impl NvmeSmart {
    /// Each data unit is 1000 sectors of 512 bytes = 512,000 bytes.
    pub fn data_unit_bytes(units: u64) -> u64 {
        units.saturating_mul(512_000)
    }

    pub fn data_read_bytes(&self) -> Option<u64> {
        self.data_units_read.map(Self::data_unit_bytes)
    }

    pub fn data_written_bytes(&self) -> Option<u64> {
        self.data_units_written.map(Self::data_unit_bytes)
    }

    /// Decode the NVMe critical warning bitfield into human sentences.
    pub fn critical_warnings(&self) -> Vec<&'static str> {
        let Some(bits) = self.critical_warning else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if bits & 0x01 != 0 {
            out.push("available spare below threshold");
        }
        if bits & 0x02 != 0 {
            out.push("temperature above threshold");
        }
        if bits & 0x04 != 0 {
            out.push("reliability degraded (media errors)");
        }
        if bits & 0x08 != 0 {
            out.push("read-only mode");
        }
        if bits & 0x10 != 0 {
            out.push("volatile memory backup failed");
        }
        if bits & 0x20 != 0 {
            out.push("persistent memory region read-only");
        }
        out
    }
}

/// SCSI/SAS error counters from smartctl.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ScsiSmart {
    pub grown_defect_list: Option<u64>,
    pub read_uncorrected_errors: Option<u64>,
    pub write_uncorrected_errors: Option<u64>,
    pub verify_uncorrected_errors: Option<u64>,
    pub non_medium_errors: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SmartMessage {
    pub severity: String,
    pub text: String,
}

/// All SMART information gathered for one device.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SmartData {
    pub source: SmartSource,
    /// A SMART tool ran and returned parseable output.
    pub available: bool,
    /// No SMART tool is installed.
    pub tool_missing: bool,
    pub permission_denied: bool,
    pub model_name: Option<String>,
    pub serial_number: Option<String>,
    pub firmware_version: Option<String>,
    pub capacity_bytes: Option<u64>,
    pub rotation_rate: Option<u64>,
    pub protocol: Option<String>,
    pub smart_supported: Option<bool>,
    pub smart_enabled: Option<bool>,
    pub overall_passed: Option<bool>,
    pub temperature_c: Option<i64>,
    pub power_on_hours: Option<u64>,
    pub power_cycles: Option<u64>,
    pub error_log_entries: Option<u64>,
    pub self_test_failures: Option<u64>,
    pub attributes: Vec<SmartAttribute>,
    pub nvme: Option<NvmeSmart>,
    pub scsi: Option<ScsiSmart>,
    pub messages: Vec<SmartMessage>,
    /// smartctl exit status bitmask (0 when clean).
    pub exit_status: u8,
}

impl SmartData {
    pub fn attribute(&self, kind: AttributeKind) -> Option<&SmartAttribute> {
        self.attributes.iter().find(|a| a.kind == kind)
    }

    /// Raw value of the first attribute with the given semantic kind.
    pub fn attribute_raw(&self, kind: AttributeKind) -> Option<u64> {
        self.attribute(kind).and_then(|a| a.raw_value)
    }

    pub fn reallocated_sectors(&self) -> Option<u64> {
        self.attribute_raw(AttributeKind::ReallocatedSectors)
    }

    pub fn pending_sectors(&self) -> Option<u64> {
        self.attribute_raw(AttributeKind::PendingSectors)
    }

    pub fn offline_uncorrectable(&self) -> Option<u64> {
        self.attribute_raw(AttributeKind::OfflineUncorrectable)
    }

    pub fn udma_crc_errors(&self) -> Option<u64> {
        self.attribute_raw(AttributeKind::UdmaCrcErrors)
    }

    /// Remaining SSD life percentage derived from wear attributes when the
    /// drive exposes one.
    pub fn ssd_life_left(&self) -> Option<u8> {
        if let Some(a) = self.attribute(AttributeKind::SsdLifeLeft) {
            if let Some(v) = a.value {
                return Some(v);
            }
        }
        if let Some(a) = self.attribute(AttributeKind::MediaWearout) {
            // Intel reports 100 - wear as normalized value.
            if let Some(v) = a.value {
                return Some(100u8.saturating_sub(v));
            }
        }
        let wear = self.attribute(AttributeKind::WearLeveling)?.value?;
        Some(100u8.saturating_sub(wear))
    }

    pub fn nvme_percentage_used(&self) -> Option<u8> {
        self.nvme.as_ref().and_then(|n| n.percentage_used)
    }

    pub fn nvme_available_spare(&self) -> Option<u8> {
        self.nvme.as_ref().and_then(|n| n.available_spare)
    }

    pub fn nvme_media_errors(&self) -> Option<u64> {
        self.nvme.as_ref().and_then(|n| n.media_errors)
    }

    pub fn has_permission_problem(&self) -> bool {
        self.permission_denied
    }

    /// Build an unavailable result with an explanatory message.
    pub fn unavailable(tool_missing: bool, text: impl Into<String>) -> Self {
        Self {
            tool_missing,
            messages: vec![SmartMessage {
                severity: if tool_missing { "info" } else { "error" }.to_string(),
                text: text.into(),
            }],
            ..Default::default()
        }
    }

    pub fn push_message(&mut self, severity: &str, text: impl Into<String>) {
        self.messages.push(SmartMessage {
            severity: severity.to_string(),
            text: text.into(),
        });
    }
}
