//! Shared integration-test harness: fake sysfs tree, fake smartctl script and
//! isolated XDG directories. No real disk is ever required.

#![allow(dead_code)]

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;

pub struct TestEnv {
    pub tmp: tempfile::TempDir,
    pub fixtures: PathBuf,
}

impl TestEnv {
    pub fn new() -> Self {
        let tmp = tempfile::tempdir().expect("tempdir");
        Self {
            fixtures: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
            tmp,
        }
        .with_sysfs()
        .with_fake_smartctl()
    }

    fn with_sysfs(self) -> Self {
        let sys = self.tmp.path().join("sys");
        let block = sys.join("class/block");

        // /dev/sda: SATA SSD
        self.add_disk(
            &block,
            "sda",
            976773168,
            0,
            "ATA     ",
            "Samsung SSD 860 EVO 500GB",
            &sys.join("devices/pci0000:00/ata1/host0/target0:0:0/0:0:0:0"),
        );
        // /dev/sdb: SATA HDD
        self.add_disk(
            &block,
            "sdb",
            7814037168,
            1,
            "ATA     ",
            "ST4000DM004-2CV104",
            &sys.join("devices/pci0000:00/ata2/host1/target1:0:0/1:0:0:0"),
        );
        // /dev/nvme0n1: NVMe SSD
        let nvme = block.join("nvme0n1");
        fs::create_dir_all(&nvme).unwrap();
        fs::write(nvme.join("size"), "1953525168\n").unwrap();
        fs::create_dir_all(nvme.join("queue")).unwrap();
        fs::write(nvme.join("queue/rotational"), "0\n").unwrap();
        fs::write(nvme.join("removable"), "0\n").unwrap();
        let nvme_target = sys.join("devices/pci0000:00/0000:00:01.0/nvme/nvme0");
        fs::create_dir_all(&nvme_target).unwrap();
        fs::write(nvme_target.join("model"), "Samsung SSD 990 PRO 1TB\n").unwrap();
        fs::write(nvme_target.join("serial"), "S6Z1NJ0T123456\n").unwrap();
        fs::write(nvme_target.join("firmware_rev"), "4B2QJXD7\n").unwrap();
        std::os::unix::fs::symlink(&nvme_target, nvme.join("device")).unwrap();

        // Partition and virtual device must be ignored.
        let sda1 = block.join("sda1");
        fs::create_dir_all(&sda1).unwrap();
        fs::write(sda1.join("size"), "1000\n").unwrap();
        fs::write(sda1.join("partition"), "1\n").unwrap();
        let loop0 = block.join("loop0");
        fs::create_dir_all(&loop0).unwrap();
        fs::write(loop0.join("size"), "1000\n").unwrap();
        self
    }

    #[allow(clippy::too_many_arguments)]
    fn add_disk(
        &self,
        block: &Path,
        name: &str,
        sectors: u64,
        rotational: u64,
        vendor: &str,
        model: &str,
        target: &Path,
    ) {
        let dir = block.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("size"), format!("{sectors}\n")).unwrap();
        fs::create_dir_all(dir.join("queue")).unwrap();
        fs::write(dir.join("queue/rotational"), format!("{rotational}\n")).unwrap();
        fs::write(dir.join("removable"), "0\n").unwrap();
        fs::create_dir_all(target).unwrap();
        fs::write(target.join("vendor"), format!("{vendor}\n")).unwrap();
        fs::write(target.join("model"), format!("{model}\n")).unwrap();
        fs::write(target.join("rev"), "0001\n").unwrap();
        std::os::unix::fs::symlink(target, dir.join("device")).unwrap();
    }

    fn with_fake_smartctl(self) -> Self {
        let bin = self.tmp.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let fixtures = self.fixtures.display();
        let script = format!(
            r#"#!/bin/sh
FIXTURES="{fixtures}"
dev=""
for arg in "$@"; do
  case "$arg" in
    /dev/*) dev="$arg" ;;
  esac
done
if [ -n "$FAKE_PERMISSION" ]; then
  cat "$FIXTURES/permission_denied.json"
  exit 0
fi
case "$dev" in
  /dev/sda) file="$FIXTURES/sata_ssd_samsung.json" ;;
  /dev/sdb) file="$FIXTURES/sata_hdd_seagate.json" ;;
  /dev/nvme0n1) file="$FIXTURES/nvme_samsung.json" ;;
  *) echo '{{"smartctl":{{"exit_status":2}},"messages":[{{"string":"Smartctl open device failed","severity":"error"}}]}}'; exit 0 ;;
esac
if [ -n "$FAKE_WARNING" ] && [ "$dev" = "/dev/sda" ]; then file="$FIXTURES/sata_warning.json"; fi
if [ -n "$FAKE_FAILING" ] && [ "$dev" = "/dev/sda" ]; then file="$FIXTURES/sata_failing.json"; fi
if [ -n "$FAKE_CRUCIAL" ] && [ "$dev" = "/dev/sda" ]; then file="$FIXTURES/sata_ssd_crucial_bx500.json"; fi
if [ -n "$FAKE_NVME_CRITICAL" ] && [ "$dev" = "/dev/nvme0n1" ]; then file="$FIXTURES/nvme_critical.json"; fi
cat "$file"
"#
        );
        let path = bin.join("smartctl");
        fs::write(&path, script).unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        self
    }

    pub fn envs(&self) -> Vec<(&'static str, std::ffi::OsString)> {
        let root = self.tmp.path();
        let path = format!(
            "{}:{}",
            root.join("bin").display(),
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into())
        );
        vec![
            ("DISKSCOPE_SYSFS_ROOT", root.join("sys").into()),
            ("DISKSCOPE_DEV_ROOT", "/dev".into()),
            ("DISKSCOPE_UDEVADM", "".into()),
            ("DISKSCOPE_SMARTCTL", "".into()),
            ("DISKSCOPE_CONFIG", root.join("config.toml").into()),
            ("DISKSCOPE_DATA_DIR", root.join("data").into()),
            ("HOME", root.into()),
            ("NO_COLOR", "1".into()),
            ("PATH", path.into()),
        ]
    }

    pub fn command(&self) -> assert_cmd::Command {
        let mut cmd = assert_cmd::Command::cargo_bin("diskscope").expect("binary built");
        for (key, value) in self.envs() {
            cmd.env(key, value);
        }
        cmd
    }

    pub fn run(&self, args: &[&str]) -> std::process::Output {
        let mut cmd = self.command();
        cmd.args(args);
        cmd.output().expect("command runs")
    }

    /// Spawn `--watch --json`, read the first JSON line, then kill the child.
    pub fn watch_once(&self, extra: &[&str]) -> String {
        self.watch_once_env(extra, &[])
    }

    /// Same as [`watch_once`] with extra environment variables.
    pub fn watch_once_env(&self, extra: &[&str], envs: &[(&str, &str)]) -> String {
        let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_diskscope"));
        cmd.args(["--watch", "--json"]).args(extra);
        for (key, value) in self.envs() {
            cmd.env(key, value);
        }
        for (key, value) in envs {
            cmd.env(key, value);
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().expect("spawn diskscope --watch");
        let stdout = child.stdout.take().expect("stdout piped");
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        reader.read_line(&mut line).expect("read watch line");
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            !line.is_empty(),
            "watch produced no output before being killed"
        );
        line
    }
}

pub fn stdout_string(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

pub fn stderr_string(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}
