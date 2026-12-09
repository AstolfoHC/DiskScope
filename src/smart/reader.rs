//! SMART acquisition orchestration: smartctl first, nvme-cli as NVMe
//! fallback. Read-only by construction: only informational commands are run.

use super::model::{SmartData, SmartSource};
use super::runner::{CommandOutput, CommandRunner};
use super::{nvme, sata, scsi};
use crate::device::{DeviceInfo, Interface};
use serde_json::Value;
use std::path::Path;

/// Reads SMART data for detected devices using an injectable command runner.
pub struct SmartReader<R: CommandRunner> {
    runner: R,
}

impl<R: CommandRunner> SmartReader<R> {
    pub fn new(runner: R) -> Self {
        Self { runner }
    }

    pub fn runner(&self) -> &R {
        &self.runner
    }

    /// Gather SMART data for one device. Never fails: errors become messages
    /// inside `SmartData` so the UI can always render something.
    pub fn read(&self, device: &DeviceInfo) -> SmartData {
        if let Some(smartctl) = self.runner.find("smartctl") {
            return self.read_smartctl(&smartctl, device);
        }
        if device.interface == Interface::Nvme {
            if let Some(nvme_cli) = self.runner.find("nvme") {
                return self.read_nvme_cli(&nvme_cli, device);
            }
        }
        let mut data = SmartData::unavailable(
            true,
            "No SMART tool found. Install smartmontools (recommended) or nvme-cli.",
        );
        data.source = SmartSource::None;
        data
    }

    fn run(&self, program: &Path, args: &[String]) -> Result<CommandOutput, String> {
        self.runner.run(program, args)
    }

    fn read_smartctl(&self, smartctl: &Path, device: &DeviceInfo) -> SmartData {
        // Autodetect first: `smartctl --scan` can label a SATA disk as
        // `scsi`, which is often not the right access type. Then fall back to
        // the scan hint, then to the SAT layer for SATA/USB bridges.
        let mut attempts: Vec<Option<String>> = vec![None];
        if let Some(t) = &device.smart_type {
            attempts.push(Some(t.clone()));
        }
        if matches!(device.interface, Interface::Usb | Interface::Sata)
            && device.smart_type.as_deref() != Some("sat")
        {
            attempts.push(Some("sat".to_string()));
        }
        let mut seen: Vec<Option<String>> = Vec::new();
        let mut last: Option<CommandOutput> = None;

        for dtype in attempts {
            if seen.contains(&dtype) {
                continue;
            }
            seen.push(dtype.clone());
            let args = smartctl_args(device, dtype.as_deref());
            let out = match self.run(smartctl, &args) {
                Ok(out) => out,
                Err(e) => {
                    if last.is_some() {
                        // Keep the first (explicit) error instead of losing it
                        // because a retry could not be executed.
                        break;
                    }
                    return SmartData::unavailable(
                        false,
                        format!("smartctl could not be executed: {e}"),
                    );
                }
            };
            let parsed: Option<Value> = serde_json::from_slice(&out.stdout).ok();
            let open_failed = out.exit_code.unwrap_or(0) as u8 & 0b10 != 0;
            let denied = parsed
                .as_ref()
                .map(json_mentions_permission)
                .unwrap_or(false)
                || looks_like_permission_error(&String::from_utf8_lossy(&out.stderr));
            let has_payload = parsed.as_ref().map(has_smart_payload).unwrap_or(false);
            last = Some(out);
            if denied || (has_payload && !open_failed) {
                break;
            }
        }

        match last {
            Some(output) => self.parse_smartctl_output(device, &output),
            None => SmartData::unavailable(false, "smartctl was not run"),
        }
    }

    fn parse_smartctl_output(&self, device: &DeviceInfo, output: &CommandOutput) -> SmartData {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let value: Option<Value> = serde_json::from_slice(&output.stdout).ok();

        let Some(v) = value else {
            let mut data = SmartData::unavailable(
                false,
                if stderr.is_empty() {
                    "smartctl returned no parseable JSON output.".to_string()
                } else {
                    format!("smartctl failed: {stderr}")
                },
            );
            data.permission_denied = looks_like_permission_error(&stderr);
            if data.permission_denied {
                data.push_message("hint", permission_hint());
            }
            return data;
        };

        let mut data = SmartData {
            source: SmartSource::Smartctl,
            available: true,
            exit_status: super::pointer_u64(&v, "/smartctl/exit_status")
                .map(|n| n as u8)
                .unwrap_or(output.exit_code.unwrap_or(0) as u8),
            ..Default::default()
        };
        parse_common(&mut data, &v);
        sata::apply(&mut data, &v);
        scsi::apply(&mut data, &v);
        if let Some(log) = nvme::parse_smartctl(&v) {
            nvme::apply(&mut data, log);
        }
        if let Some(top) = nvme::top_level_temperature(&v) {
            if data.temperature_c.is_none() {
                data.temperature_c = Some(top);
            }
        }
        collect_messages(&mut data, &v, &stderr);
        // A JSON document without any SMART payload (e.g. permission denied)
        // must not be reported as available data.
        data.available = data.model_name.is_some()
            || data.serial_number.is_some()
            || !data.attributes.is_empty()
            || data.nvme.is_some()
            || data.scsi.is_some()
            || data.overall_passed.is_some()
            || data.temperature_c.is_some()
            || data.power_on_hours.is_some()
            || data.smart_supported.is_some()
            || data.smart_enabled.is_some();
        if data.model_name.is_none() {
            data.model_name = device.model.clone();
        }
        data
    }

    fn read_nvme_cli(&self, nvme_cli: &Path, device: &DeviceInfo) -> SmartData {
        let path = device.path.display().to_string();
        let id_args = vec![
            "id-ctrl".to_string(),
            path.clone(),
            "--output-format=json".to_string(),
        ];
        let smart_args = vec![
            "smart-log".to_string(),
            path.clone(),
            "--output-format=json".to_string(),
        ];

        let id_ctrl = self
            .run(nvme_cli, &id_args)
            .ok()
            .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok());
        let smart_out = match self.run(nvme_cli, &smart_args) {
            Ok(out) => out,
            Err(e) => {
                return SmartData::unavailable(
                    false,
                    format!("nvme-cli could not be executed: {e}"),
                )
            }
        };
        let stderr = String::from_utf8_lossy(&smart_out.stderr)
            .trim()
            .to_string();
        let Ok(smart_json) = serde_json::from_slice::<Value>(&smart_out.stdout) else {
            let mut data = SmartData::unavailable(
                false,
                if stderr.is_empty() {
                    "nvme-cli returned no parseable JSON output.".to_string()
                } else {
                    format!("nvme-cli failed: {stderr}")
                },
            );
            data.permission_denied = looks_like_permission_error(&stderr);
            if data.permission_denied {
                data.push_message("hint", permission_hint());
            }
            return data;
        };

        let (nvme_smart, model, serial, firmware) =
            nvme::parse_nvme_cli(&smart_json, id_ctrl.as_ref());
        if !smart_out.success
            && nvme_smart.media_errors.is_none()
            && nvme_smart.power_on_hours.is_none()
        {
            let mut data = SmartData::unavailable(false, format!("nvme-cli failed: {stderr}"));
            data.permission_denied = looks_like_permission_error(&stderr);
            return data;
        }

        let mut data = SmartData {
            source: SmartSource::NvmeCli,
            available: true,
            protocol: Some("NVMe".to_string()),
            capacity_bytes: device.capacity_bytes,
            model_name: model.or_else(|| device.model.clone()),
            serial_number: serial.or_else(|| device.serial.clone()),
            firmware_version: firmware.or_else(|| device.firmware.clone()),
            ..Default::default()
        };
        nvme::apply(&mut data, nvme_smart);
        if !stderr.is_empty() {
            data.push_message("error", stderr);
        }
        data
    }
}

/// Parse fields common to SATA and NVMe smartctl JSON.
fn parse_common(data: &mut SmartData, v: &Value) {
    use super::{normalize_temperature_c, pointer_bool, pointer_str, pointer_u64};

    data.model_name = pointer_str(v, "/model_name");
    data.serial_number = pointer_str(v, "/serial_number");
    data.firmware_version = pointer_str(v, "/firmware_version");
    data.capacity_bytes = pointer_u64(v, "/user_capacity/bytes");
    data.rotation_rate = pointer_u64(v, "/rotation_rate");
    data.protocol = pointer_str(v, "/device/protocol");
    data.smart_supported = pointer_bool(v, "/smart_support/available");
    data.smart_enabled = pointer_bool(v, "/smart_support/enabled");
    data.overall_passed = pointer_bool(v, "/smart_status/passed");
    data.temperature_c = pointer_u64(v, "/temperature/current").map(normalize_temperature_c);
    data.power_on_hours = pointer_u64(v, "/power_on_time/hours");
    data.power_cycles = pointer_u64(v, "/power_cycle_count");
}

fn collect_messages(data: &mut SmartData, v: &Value, stderr: &str) {
    let mut found = false;
    let mut seen: Vec<String> = Vec::new();
    // smartctl 7.5 nests messages under "smartctl"; older versions put them
    // at the top level. Support both.
    for pointer in ["/messages", "/smartctl/messages"] {
        let Some(messages) = v.pointer(pointer).and_then(|m| m.as_array()) else {
            continue;
        };
        for msg in messages {
            let text = msg
                .get("string")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .trim();
            if text.is_empty() || seen.iter().any(|s| s == text) {
                continue;
            }
            seen.push(text.to_string());
            found = true;
            let severity = msg
                .get("severity")
                .and_then(|s| s.as_str())
                .unwrap_or("error");
            data.push_message(severity, text);
            if looks_like_permission_error(text) {
                data.permission_denied = true;
            }
        }
    }
    if !found {
        // Last resort: the human-readable output lines.
        if let Some(lines) = v.pointer("/smartctl/output").and_then(|o| o.as_array()) {
            if let Some(line) = lines
                .iter()
                .filter_map(|l| l.as_str())
                .find(|l| looks_like_permission_error(l))
            {
                data.push_message("error", line);
                data.permission_denied = true;
            }
        }
    }
    if !stderr.is_empty() {
        if !found {
            data.push_message("error", stderr);
        }
        if looks_like_permission_error(stderr) {
            data.permission_denied = true;
        }
    }
    if data.permission_denied {
        data.push_message("hint", permission_hint());
    }
}

/// Build the smartctl invocation. Only informational flags are used.
fn smartctl_args(device: &DeviceInfo, dtype: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    if let Some(t) = dtype {
        args.push("-d".into());
        args.push(t.to_string());
    }
    args.extend(["-a", "-T", "permissive", "--json=o"].map(String::from));
    args.push(device.path.display().to_string());
    args
}

/// Does this smartctl JSON document contain actual SMART information?
fn has_smart_payload(v: &Value) -> bool {
    v.get("ata_smart_attributes").is_some()
        || v.get("nvme_smart_health_information_log").is_some()
        || v.get("scsi_error_counter_log").is_some()
        || v.get("smart_status").is_some()
        || v.get("temperature").is_some()
        || v.get("power_on_time").is_some()
        || v.get("model_name").is_some()
}

/// Detect a permission problem anywhere in a smartctl JSON document.
fn json_mentions_permission(v: &Value) -> bool {
    for pointer in ["/messages", "/smartctl/messages"] {
        if let Some(messages) = v.pointer(pointer).and_then(|m| m.as_array()) {
            if messages.iter().any(|m| {
                m.get("string")
                    .and_then(|s| s.as_str())
                    .map(looks_like_permission_error)
                    .unwrap_or(false)
            }) {
                return true;
            }
        }
    }
    v.pointer("/smartctl/output")
        .and_then(|o| o.as_array())
        .map(|lines| {
            lines
                .iter()
                .filter_map(|l| l.as_str())
                .any(looks_like_permission_error)
        })
        .unwrap_or(false)
}

pub fn looks_like_permission_error(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    t.contains("permission denied")
        || t.contains("operation not permitted")
        || t.contains("must be root")
        || t.contains("requires root")
        || t.contains("insufficient permission")
}

pub fn permission_hint() -> String {
    "SMART access is restricted (device nodes such as /dev/sda are usually root:disk, mode 0660). \
     Re-run with sudo, add your user to the disk group, or install a udev rule granting read access. \
     DiskScope never elevates privileges on its own."
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{DiskType, Interface};
    use crate::smart::runner::CommandOutput;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::path::{Path, PathBuf};

    struct FakeRunner {
        programs: Vec<(String, PathBuf)>,
        outputs: RefCell<VecDeque<CommandOutput>>,
        calls: RefCell<Vec<String>>,
    }

    impl FakeRunner {
        fn new(programs: &[&str], outputs: Vec<CommandOutput>) -> Self {
            Self {
                programs: programs
                    .iter()
                    .map(|p| (p.to_string(), PathBuf::from(format!("/fake/{p}"))))
                    .collect(),
                outputs: RefCell::new(outputs.into()),
                calls: RefCell::new(Vec::new()),
            }
        }
    }

    impl CommandRunner for FakeRunner {
        fn find(&self, program: &str) -> Option<PathBuf> {
            self.programs
                .iter()
                .find(|(name, _)| name == program)
                .map(|(_, path)| path.clone())
        }

        fn run(&self, program: &Path, args: &[String]) -> Result<CommandOutput, String> {
            self.calls
                .borrow_mut()
                .push(format!("{} {}", program.display(), args.join(" ")));
            self.outputs
                .borrow_mut()
                .pop_front()
                .ok_or_else(|| "no fake output left".to_string())
        }
    }

    fn device(name: &str, interface: Interface) -> DeviceInfo {
        DeviceInfo {
            path: format!("/dev/{name}").into(),
            name: name.to_string(),
            vendor: Some("TestVendor".into()),
            model: Some("TestModel".into()),
            serial: Some("TESTSERIAL".into()),
            firmware: None,
            capacity_bytes: Some(500_000_000_000),
            disk_type: if interface == Interface::Nvme {
                DiskType::Nvme
            } else {
                DiskType::Ssd
            },
            interface,
            removable: false,
            rotational: Some(false),
            sysfs_path: None,
            smart_type: None,
        }
    }

    fn out(stdout: &str) -> CommandOutput {
        CommandOutput {
            success: true,
            exit_code: Some(0),
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
        }
    }

    const SATA_JSON: &str = r#"{
        "smartctl": {"exit_status": 0},
        "device": {"protocol": "ATA"},
        "model_name": "Samsung SSD 860",
        "serial_number": "S123",
        "firmware_version": "RVT04B6Q",
        "user_capacity": {"bytes": 500107862016},
        "rotation_rate": 0,
        "smart_status": {"passed": true},
        "temperature": {"current": 31},
        "power_on_time": {"hours": 1000},
        "power_cycle_count": 42,
        "ata_smart_attributes": {"table": [
            {"id": 5, "name": "Reallocated_Sector_Ct", "value": 100, "worst": 100, "thresh": 10,
             "flags": {"prefailure": true}, "raw": {"value": 0, "string": "0"}},
            {"id": 194, "name": "Temperature_Celsius", "value": 69, "worst": 50,
             "flags": {}, "raw": {"value": 31, "string": "31"}}
        ]}
    }"#;

    #[test]
    fn reads_sata_through_smartctl() {
        let runner = FakeRunner::new(&["smartctl"], vec![out(SATA_JSON)]);
        let reader = SmartReader::new(runner);
        let data = reader.read(&device("sda", Interface::Sata));
        assert_eq!(data.source, SmartSource::Smartctl);
        assert!(data.available);
        assert_eq!(data.model_name.as_deref(), Some("Samsung SSD 860"));
        assert_eq!(data.temperature_c, Some(31));
        assert_eq!(data.power_on_hours, Some(1000));
        assert_eq!(data.attributes.len(), 2);
        assert_eq!(data.reallocated_sectors(), Some(0));
        assert_eq!(data.overall_passed, Some(true));
        let calls = reader.runner().calls.borrow();
        assert!(calls[0].contains("--json=o"));
        assert!(calls[0].contains("/dev/sda"));
    }

    #[test]
    fn permission_denied_is_reported_not_crashing() {
        let json = r#"{
            "smartctl": {"exit_status": 2},
            "device": {"name": "/dev/sda", "type": "scsi"},
            "messages": [{"string": "Smartctl open device: /dev/sda failed: Permission denied", "severity": "error"}]
        }"#;
        let mut o = out(json);
        o.exit_code = Some(2);
        let runner = FakeRunner::new(&["smartctl"], vec![o]);
        let reader = SmartReader::new(runner);
        let data = reader.read(&device("sda", Interface::Sata));
        assert!(data.permission_denied);
        assert!(data
            .messages
            .iter()
            .any(|m| m.text.contains("Permission denied")));
        assert!(data.messages.iter().any(|m| m.severity == "hint"));
    }

    #[test]
    fn permission_denied_in_nested_smartctl_messages_is_detected() {
        // smartctl 7.5 nests messages under "smartctl".
        let json = r#"{
            "smartctl": {"exit_status": 2, "messages": [
                {"string": "Smartctl open device: /dev/sda failed: Permission denied", "severity": "error"}
            ]},
            "device": {"name": "/dev/sda", "type": "scsi"}
        }"#;
        let mut o = out(json);
        o.exit_code = Some(2);
        let runner = FakeRunner::new(&["smartctl"], vec![o]);
        let reader = SmartReader::new(runner);
        let data = reader.read(&device("sda", Interface::Sata));
        assert!(data.permission_denied);
        assert!(data
            .messages
            .iter()
            .any(|m| m.text.contains("Permission denied")));
        assert!(data.messages.iter().any(|m| m.severity == "hint"));
        // Permission problems are not retried with other device types.
        assert_eq!(reader.runner().calls.borrow().len(), 1);
    }

    #[test]
    fn wrong_scan_type_falls_back_to_autodetection() {
        let failed = CommandOutput {
            success: false,
            exit_code: Some(2),
            stdout: br#"{"smartctl":{"exit_status":2},"device":{"name":"/dev/sda"},
                "messages":[{"string":"Smartctl open device: /dev/sda failed: No such device","severity":"error"}]}"#
                .to_vec(),
            stderr: Vec::new(),
        };
        let runner = FakeRunner::new(&["smartctl"], vec![failed, out(SATA_JSON)]);
        let reader = SmartReader::new(runner);
        let mut dev = device("sda", Interface::Sata);
        dev.smart_type = Some("scsi".into());
        let data = reader.read(&dev);
        assert!(data.available);
        let calls = reader.runner().calls.borrow();
        assert_eq!(calls.len(), 2);
        assert!(!calls[0].contains("-d"), "autodetect first: {}", calls[0]);
        assert!(
            calls[1].contains("-d scsi"),
            "scan hint second: {}",
            calls[1]
        );
    }

    #[test]
    fn missing_smartctl_for_nvme_falls_back_to_nvme_cli() {
        let smart_log = r#"{"critical_warning": 0, "temperature": 310, "avail_spare": 100,
            "spare_thresh": 10, "percent_used": 2, "power_on_hours": 50, "power_cycles": 7,
            "media_errors": 0, "num_err_log_entries": 1}"#;
        let id_ctrl = r#"{"mn": "Fake NVMe", "sn": "NVME123", "fr": "FW1"}"#;
        let runner = FakeRunner::new(&["nvme"], vec![out(id_ctrl), out(smart_log)]);
        let reader = SmartReader::new(runner);
        let data = reader.read(&device("nvme0n1", Interface::Nvme));
        assert_eq!(data.source, SmartSource::NvmeCli);
        assert!(data.available);
        assert_eq!(data.model_name.as_deref(), Some("Fake NVMe"));
        assert_eq!(data.serial_number.as_deref(), Some("NVME123"));
        assert_eq!(data.temperature_c, Some(37));
        assert_eq!(data.nvme.as_ref().unwrap().percentage_used, Some(2));
    }

    #[test]
    fn no_smart_tool_yields_explicit_message() {
        let runner = FakeRunner::new(&[], vec![]);
        let reader = SmartReader::new(runner);
        let data = reader.read(&device("sda", Interface::Sata));
        assert!(data.tool_missing);
        assert!(!data.available);
        assert!(data.messages[0].text.contains("No SMART tool"));
    }

    #[test]
    fn garbage_output_is_an_error_message() {
        let runner = FakeRunner::new(
            &["smartctl"],
            vec![CommandOutput {
                success: false,
                exit_code: Some(1),
                stdout: b"not json".to_vec(),
                stderr: b"smartctl: device open failed".to_vec(),
            }],
        );
        let reader = SmartReader::new(runner);
        let data = reader.read(&device("sda", Interface::Sata));
        assert!(!data.available);
        assert!(data
            .messages
            .iter()
            .any(|m| m.text.contains("device open failed")));
    }

    #[test]
    fn usb_open_failure_retries_with_sat() {
        let failed = CommandOutput {
            success: false,
            exit_code: Some(2),
            stdout: br#"{"smartctl":{"exit_status":2},"device":{"name":"/dev/sdb"}}"#.to_vec(),
            stderr: Vec::new(),
        };
        let ok = out(SATA_JSON);
        let runner = FakeRunner::new(&["smartctl"], vec![failed, ok]);
        let reader = SmartReader::new(runner);
        let data = reader.read(&device("sdb", Interface::Usb));
        assert!(data.available);
        let calls = reader.runner().calls.borrow();
        assert_eq!(calls.len(), 2);
        assert!(calls[1].contains("-d sat"));
    }

    #[test]
    fn permission_detection_is_case_insensitive() {
        assert!(looks_like_permission_error("Permission Denied"));
        assert!(looks_like_permission_error("Operation not permitted"));
        assert!(!looks_like_permission_error("all good"));
        let _ = Path::new("/");
    }
}
