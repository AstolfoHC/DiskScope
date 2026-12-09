//! Block device discovery through sysfs, optionally enriched by udev and
//! `smartctl --scan`. Never touches the disks themselves.

use crate::device::model::{DeviceInfo, DiskType, Interface};
use crate::util;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Inputs controlling detection. Tests substitute a fake sysfs tree.
#[derive(Debug, Clone)]
pub struct DetectOptions {
    pub sysfs_root: PathBuf,
    pub dev_root: PathBuf,
    pub udevadm: Option<PathBuf>,
    pub smartctl: Option<PathBuf>,
}

impl Default for DetectOptions {
    fn default() -> Self {
        fn env_program(name: &str, fallback: &str) -> Option<PathBuf> {
            match std::env::var_os(name) {
                Some(v) if v.is_empty() => None,
                Some(v) => Some(PathBuf::from(v)),
                None => util::which(fallback),
            }
        }
        let sysfs_root = std::env::var_os("DISKSCOPE_SYSFS_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/sys"));
        let dev_root = std::env::var_os("DISKSCOPE_DEV_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/dev"));
        Self {
            sysfs_root,
            dev_root,
            udevadm: env_program("DISKSCOPE_UDEVADM", "udevadm"),
            smartctl: env_program("DISKSCOPE_SMARTCTL", "smartctl"),
        }
    }
}

/// Names of block devices that are never physical disks we can monitor.
const VIRTUAL_PREFIXES: &[&str] = &[
    "loop", "ram", "zram", "dm-", "md", "sr", "fd", "nbd", "rbd", "bcache", "ubi",
];

fn read_trim(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn read_u64(path: &Path) -> Option<u64> {
    read_trim(path)?.parse().ok()
}

fn interface_from_link(link: &Path, name: &str) -> Interface {
    if name.starts_with("nvme") {
        return Interface::Nvme;
    }
    if name.starts_with("mmcblk") {
        return Interface::Mmc;
    }
    if name.starts_with("vd") {
        return Interface::Virtio;
    }
    let target = fs::read_link(link)
        .map(|p| p.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if target.contains("usb") {
        Interface::Usb
    } else if target.contains("sas") || target.contains("expander") || target.contains("sata_sas") {
        Interface::Sas
    } else if target.contains("ata") || target.contains("ahci") {
        Interface::Sata
    } else if target.contains("virtio") {
        Interface::Virtio
    } else if target.contains("mmc") {
        Interface::Mmc
    } else {
        Interface::Unknown
    }
}

fn detect_sysfs(opts: &DetectOptions) -> Vec<DeviceInfo> {
    let class_block = opts.sysfs_root.join("class/block");
    let Ok(entries) = fs::read_dir(&class_block) else {
        return Vec::new();
    };

    let mut devices = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if VIRTUAL_PREFIXES.iter().any(|p| name.starts_with(p)) {
            continue;
        }
        let sys = entry.path();
        // Partitions are not disks.
        if sys.join("partition").exists() {
            continue;
        }
        let Some(size_sectors) = read_u64(&sys.join("size")) else {
            continue;
        };
        if size_sectors == 0 {
            continue;
        }

        let device_link = sys.join("device");
        let interface = interface_from_link(&device_link, &name);
        let rotational = read_u64(&sys.join("queue/rotational")).map(|v| v == 1);
        let removable = read_u64(&sys.join("removable"))
            .map(|v| v == 1)
            .unwrap_or(false);
        let disk_type = match (interface, rotational) {
            (Interface::Nvme, _) => DiskType::Nvme,
            (_, Some(true)) => DiskType::Hdd,
            (_, Some(false)) => DiskType::Ssd,
            _ => DiskType::Unknown,
        };

        let mut dev = DeviceInfo {
            path: opts.dev_root.join(&name),
            name: name.clone(),
            vendor: read_trim(&sys.join("device/vendor")),
            model: read_trim(&sys.join("device/model")),
            serial: read_trim(&sys.join("device/serial")),
            firmware: read_trim(&sys.join("device/rev"))
                .or_else(|| read_trim(&sys.join("device/firmware_rev"))),
            capacity_bytes: Some(size_sectors.saturating_mul(512)),
            disk_type,
            interface,
            removable,
            rotational,
            sysfs_path: Some(sys.clone()),
            smart_type: None,
        };

        if let Some(udevadm) = &opts.udevadm {
            enrich_from_udev(&mut dev, udevadm);
        }
        devices.push(dev);
    }
    devices
}

/// Fill missing identification fields from `udevadm info`.
fn enrich_from_udev(dev: &mut DeviceInfo, udevadm: &Path) {
    let Ok(out) = Command::new(udevadm)
        .args(["info", "--query=property", "--name"])
        .arg(&dev.path)
        .output()
    else {
        return;
    };
    if !out.status.success() {
        return;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut props: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            props.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let get = |keys: &[&str]| -> Option<String> {
        keys.iter().find_map(|key| {
            props
                .iter()
                .find(|(k, v)| k == key && !v.is_empty())
                .map(|(_, v)| v.clone())
        })
    };
    if dev.vendor.is_none() {
        dev.vendor = get(&["ID_VENDOR", "ID_VENDOR_FROM_DATABASE"]);
    }
    if dev.model.is_none() {
        dev.model = get(&["ID_MODEL", "ID_MODEL_FROM_DATABASE"]);
    }
    if dev.serial.is_none() {
        dev.serial = get(&["ID_SERIAL_SHORT"]);
    }
    if dev.firmware.is_none() {
        dev.firmware = get(&["ID_REVISION"]);
    }
    if let Some(bus) = get(&["ID_BUS"]) {
        if dev.interface == Interface::Unknown {
            dev.interface = match bus.to_ascii_lowercase().as_str() {
                "ata" => Interface::Sata,
                "usb" => Interface::Usb,
                "nvme" => Interface::Nvme,
                "scsi" => Interface::Sas,
                _ => Interface::Unknown,
            };
        }
    }
}

/// Parse `smartctl --scan` output and annotate/add devices.
fn enrich_from_smartctl(devices: &mut Vec<DeviceInfo>, smartctl: &Path, dev_root: &Path) {
    let Ok(out) = Command::new(smartctl).arg("--scan").output() else {
        return;
    };
    if !out.status.success() {
        return;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(path) = parts.next() else { continue };
        if !path.starts_with('/') {
            continue;
        }
        let mut smart_type = None;
        while let Some(tok) = parts.next() {
            if tok == "-d" {
                smart_type = parts.next().map(|s| s.to_string());
            }
        }
        let path = PathBuf::from(path);
        if let Some(existing) = devices.iter_mut().find(|d| d.path == path) {
            existing.smart_type = smart_type;
            continue;
        }
        // smartctl may list a controller (`/dev/nvme0`) while sysfs exposes the
        // namespace (`/dev/nvme0n1`); do not duplicate it.
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if devices
            .iter()
            .any(|d| d.name.starts_with(&name) && d.name != name)
        {
            continue;
        }
        let interface = match smart_type.as_deref() {
            Some(t) if t.starts_with("nvme") => Interface::Nvme,
            Some("sat") | Some("ata") => Interface::Sata,
            Some("scsi") | Some("sas") => Interface::Sas,
            Some("usb") => Interface::Usb,
            _ => Interface::Unknown,
        };
        devices.push(DeviceInfo {
            path: path.clone(),
            name,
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
            smart_type,
        });
    }
    // dev_root is only used by the caller for sysfs devices; kept in the
    // signature for clarity when tests supply a fake /dev.
    let _ = dev_root;
}

/// Detect all block devices visible on the system.
pub fn detect_devices(opts: &DetectOptions) -> Vec<DeviceInfo> {
    let mut devices = detect_sysfs(opts);
    if let Some(smartctl) = &opts.smartctl {
        enrich_from_smartctl(&mut devices, smartctl, &opts.dev_root);
    }
    devices.sort_by(|a, b| a.name.cmp(&b.name));
    devices
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn write(path: &Path, value: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, value).unwrap();
    }

    fn fixture() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        // SATA HDD /dev/sda
        let sda = root.join("class/block/sda");
        write(&sda.join("size"), "1953525168\n");
        write(&sda.join("queue/rotational"), "1\n");
        write(&sda.join("removable"), "0\n");
        let sda_target = root.join("devices/pci0000:00/ata1/host0/target0:0:0/0:0:0:0");
        write(&sda_target.join("vendor"), "ATA     \n");
        write(&sda_target.join("model"), "ST2000DM008-2FR1\n");
        write(&sda_target.join("rev"), "0001\n");
        symlink(&sda_target, sda.join("device")).unwrap();
        // partition
        let sda1 = root.join("class/block/sda1");
        write(&sda1.join("size"), "1000\n");
        write(&sda1.join("partition"), "1\n");

        // NVMe SSD /dev/nvme0n1
        let nvme = root.join("class/block/nvme0n1");
        write(&nvme.join("size"), "1000215216\n");
        write(&nvme.join("queue/rotational"), "0\n");
        write(&nvme.join("removable"), "0\n");
        let nvme_target = root.join("devices/pci0000:00/0000:00:01.0/nvme/nvme0");
        write(&nvme_target.join("model"), "Samsung SSD 990 PRO 1TB\n");
        write(&nvme_target.join("serial"), "S6Z1NJ0T123456\n");
        write(&nvme_target.join("firmware_rev"), "4B2QJXD7\n");
        symlink(&nvme_target, nvme.join("device")).unwrap();

        // loop device must be ignored
        let loop0 = root.join("class/block/loop0");
        write(&loop0.join("size"), "1000\n");

        tmp
    }

    #[test]
    fn detects_whole_disks_and_skips_virtual_devices() {
        let tmp = fixture();
        let opts = DetectOptions {
            sysfs_root: tmp.path().to_path_buf(),
            dev_root: PathBuf::from("/dev"),
            udevadm: None,
            smartctl: None,
        };
        let devices = detect_devices(&opts);
        assert_eq!(devices.len(), 2, "expected sda + nvme0n1, got {devices:#?}");

        let sda = devices.iter().find(|d| d.name == "sda").unwrap();
        assert_eq!(sda.disk_type, DiskType::Hdd);
        assert_eq!(sda.interface, Interface::Sata);
        assert_eq!(sda.capacity_bytes, Some(1953525168 * 512));
        assert_eq!(sda.model.as_deref(), Some("ST2000DM008-2FR1"));

        let nvme = devices.iter().find(|d| d.name == "nvme0n1").unwrap();
        assert_eq!(nvme.disk_type, DiskType::Nvme);
        assert_eq!(nvme.interface, Interface::Nvme);
        assert_eq!(nvme.serial.as_deref(), Some("S6Z1NJ0T123456"));
        assert_eq!(nvme.firmware.as_deref(), Some("4B2QJXD7"));
    }

    #[test]
    fn usb_interface_is_detected_from_sysfs_link() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let sdb = root.join("class/block/sdb");
        write(&sdb.join("size"), "1000\n");
        write(&sdb.join("queue/rotational"), "0\n");
        let target = root.join("devices/pci0000:00/usb1/1-1/1-1:1.0/host2/target2:0:0/2:0:0:0");
        fs::create_dir_all(&target).unwrap();
        symlink(&target, sdb.join("device")).unwrap();

        let opts = DetectOptions {
            sysfs_root: root.to_path_buf(),
            dev_root: PathBuf::from("/dev"),
            udevadm: None,
            smartctl: None,
        };
        let devices = detect_devices(&opts);
        assert_eq!(devices[0].interface, Interface::Usb);
        assert_eq!(devices[0].disk_type, DiskType::Ssd);
    }

    #[test]
    fn smartctl_scan_adds_devices_not_seen_in_sysfs() {
        let tmp = fixture();
        let script = tmp.path().join("smartctl");
        fs::write(
            &script,
            "#!/bin/sh\necho '/dev/sdz -d sat # /dev/sdz, ATA device'\n",
        )
        .unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let opts = DetectOptions {
            sysfs_root: tmp.path().to_path_buf(),
            dev_root: PathBuf::from("/dev"),
            udevadm: None,
            smartctl: Some(script),
        };
        let devices = detect_devices(&opts);
        let sdz = devices.iter().find(|d| d.name == "sdz").expect("sdz added");
        assert_eq!(sdz.smart_type.as_deref(), Some("sat"));
        assert_eq!(sdz.interface, Interface::Sata);
    }

    #[test]
    fn missing_sysfs_yields_no_devices() {
        let opts = DetectOptions {
            sysfs_root: PathBuf::from("/nonexistent/disk/root"),
            dev_root: PathBuf::from("/dev"),
            udevadm: None,
            smartctl: None,
        };
        assert!(detect_devices(&opts).is_empty());
    }
}
