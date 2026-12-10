//! End-to-end CLI tests with a fake sysfs tree and fake smartctl.
//! Never touches a real disk.

mod common;

use common::{stderr_string, stdout_string, TestEnv};
use serde_json::Value;

fn parse_json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("invalid JSON ({e}): {text}"))
}

#[test]
fn list_text_and_json() {
    let env = TestEnv::new();
    let out = env.run(&["--list"]);
    assert!(out.status.success());
    let text = stdout_string(&out);
    assert!(text.contains("/dev/sda"), "{text}");
    assert!(text.contains("/dev/sdb"), "{text}");
    assert!(text.contains("/dev/nvme0n1"), "{text}");
    assert!(text.contains("NVMe"), "{text}");
    assert!(text.contains("HDD"), "{text}");
    assert!(!text.contains("loop0"), "loop devices must be ignored");

    let out = env.run(&["--list", "--json"]);
    assert!(out.status.success());
    let json = parse_json(&stdout_string(&out));
    assert_eq!(json["devices"].as_array().unwrap().len(), 3);
    let nvme = json["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["name"] == "nvme0n1")
        .unwrap();
    assert_eq!(nvme["disk_type"], "nvme");
    assert_eq!(nvme["interface"], "nvme");
    assert_eq!(nvme["smart"], Value::Null);
}

#[test]
fn health_and_temperature_text() {
    let env = TestEnv::new();
    let out = env.run(&["--health"]);
    assert!(out.status.success());
    let text = stdout_string(&out);
    assert!(text.contains("OK"), "{text}");
    assert!(text.contains("31°C"), "{text}");
    assert!(text.contains("4%"), "NVMe wear shown: {text}");

    let out = env.run(&["--temperature"]);
    assert!(out.status.success());
    let text = stdout_string(&out);
    assert!(text.contains("38°C"), "{text}");
}

#[test]
fn exit_codes_follow_health_status() {
    let env = TestEnv::new();
    assert_eq!(env.run(&["--health"]).status.code(), Some(0));

    let out = env
        .command()
        .env("FAKE_WARNING", "1")
        .args(["--health"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "warning -> exit 2");
    assert!(stdout_string(&out).contains("WARN"));

    let out = env
        .command()
        .env("FAKE_FAILING", "1")
        .args(["--health"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "critical -> exit 3");
    assert!(stdout_string(&out).contains("CRIT"));

    let out = env
        .command()
        .env("FAKE_NVME_CRITICAL", "1")
        .args(["--health"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "NVMe critical -> exit 3");
}

#[test]
fn device_smart_details_text() {
    let env = TestEnv::new();
    let out = env.run(&["--device", "/dev/sda", "--smart"]);
    assert!(out.status.success());
    let text = stdout_string(&out);
    assert!(text.contains("Samsung SSD 860 EVO 500GB"), "{text}");
    assert!(text.contains("Reallocated_Sector_Ct"), "{text}");
    assert!(text.contains("Power_On_Hours"), "{text}");
    assert!(text.contains("SATA attributes"), "{text}");
    assert!(text.contains("31 °C"), "{text}");
}

#[test]
fn device_can_be_selected_by_serial_and_name() {
    let env = TestEnv::new();
    let out = env.run(&["--device", "S3Z1NB0K123456", "--json"]);
    assert!(out.status.success());
    let json = parse_json(&stdout_string(&out));
    assert_eq!(json["devices"].as_array().unwrap().len(), 1);
    assert_eq!(json["devices"][0]["name"], "sda");

    let out = env.run(&["--device", "nvme0n1", "--json"]);
    assert!(out.status.success());
    let json = parse_json(&stdout_string(&out));
    assert_eq!(json["devices"][0]["name"], "nvme0n1");
}

#[test]
fn nvme_json_is_complete() {
    let env = TestEnv::new();
    let out = env.run(&["--device", "/dev/nvme0n1", "--json"]);
    assert!(out.status.success());
    let json = parse_json(&stdout_string(&out));
    let device = &json["devices"][0];
    let nvme = &device["smart"]["nvme"];
    assert_eq!(nvme["percentage_used"], 4);
    assert_eq!(nvme["available_spare"], 100);
    assert_eq!(nvme["available_spare_threshold"], 10);
    assert_eq!(nvme["media_errors"], 0);
    assert_eq!(nvme["power_on_hours"], 500);
    assert_eq!(device["smart"]["temperature_c"], 38);
    assert_eq!(device["health"]["status"], "good");
}

#[test]
fn all_json_is_valid_and_complete() {
    let env = TestEnv::new();
    let out = env.run(&["--all", "--json"]);
    assert!(out.status.success());
    let json = parse_json(&stdout_string(&out));
    let devices = json["devices"].as_array().unwrap();
    assert_eq!(devices.len(), 3);
    for device in devices {
        assert!(device["smart"].is_object(), "smart must be present");
        assert!(device["health"].is_object(), "health must be present");
        assert!(device["smart"]["source"].is_string());
    }
}

#[test]
fn unknown_device_is_an_explicit_error() {
    let env = TestEnv::new();
    let out = env.run(&["--device", "/dev/nope"]);
    assert_eq!(out.status.code(), Some(1));
    let err = stderr_string(&out);
    assert!(err.contains("not found"), "{err}");
    assert!(err.contains("/dev/sda"), "lists detected devices: {err}");
}

#[test]
fn missing_smartctl_is_graceful_and_explained() {
    let env = TestEnv::new();
    let out = env
        .command()
        .env("PATH", "/usr/bin:/bin")
        .args(["--device", "/dev/sda", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "no SMART tool is not a fatal error");
    let json = parse_json(&stdout_string(&out));
    let smart = &json["devices"][0]["smart"];
    assert_eq!(smart["tool_missing"], true);
    assert!(smart["messages"][0]["text"]
        .as_str()
        .unwrap()
        .contains("No SMART tool"));
    assert_eq!(json["devices"][0]["health"]["status"], "unknown");
}

#[test]
fn permission_denied_is_explained_without_sudo() {
    let env = TestEnv::new();
    let out = env
        .command()
        .env("FAKE_PERMISSION", "1")
        .args(["--device", "/dev/sda"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "permission problem is not a disk failure"
    );
    let text = stdout_string(&out);
    assert!(text.contains("Permission denied"), "{text}");
    assert!(text.contains("sudo"), "actionable hint: {text}");
    assert!(text.contains("never elevates"), "{text}");
}

#[test]
fn text_output_has_no_ansi_when_piped() {
    let env = TestEnv::new();
    let out = env.run(&["--health"]);
    assert!(!stdout_string(&out).contains('\x1b'));
}

#[test]
fn watch_json_emits_one_json_object_per_refresh() {
    let env = TestEnv::new();
    let line = env.watch_once(&["--health"]);
    let json = parse_json(&line);
    assert_eq!(json["command"], "watch:health");
    assert_eq!(json["devices"].as_array().unwrap().len(), 3);
    assert!(json["generated_at"].is_number());
}

#[test]
fn history_records_and_compares() {
    let env = TestEnv::new();
    // Record every watch iteration instead of one sample per 5 minutes.
    std::fs::write(
        env.tmp.path().join("config.toml"),
        "[history]\nmin_interval_secs = 0\n",
    )
    .unwrap();
    let first = env.watch_once(&["--health"]);
    assert_eq!(parse_json(&first)["command"], "watch:health");
    env.watch_once(&["--health"]);

    let out = env.run(&["history", "--json"]);
    assert!(out.status.success());
    let json = parse_json(&stdout_string(&out));
    let devices = json["devices"].as_array().unwrap();
    assert_eq!(devices.len(), 3, "three disks recorded: {json}");
    let samsung = devices
        .iter()
        .find(|d| d["device"]["serial"] == "S3Z1NB0K123456")
        .expect("SMART serial used as history key");
    assert!(samsung["latest"].is_object());

    let out = env.run(&[
        "history",
        "--device",
        "S3Z1NB0K123456",
        "--compare",
        "--json",
    ]);
    assert!(out.status.success());
    let json = parse_json(&stdout_string(&out));
    assert_eq!(json["samples"].as_array().unwrap().len(), 2);
    assert!(
        json["comparison"].is_object(),
        "two samples can be compared: {json}"
    );

    // Mapping /dev/sda to the stored serial works through live SMART.
    let out = env.run(&["history", "--device", "/dev/sda", "--json"]);
    assert!(out.status.success(), "{}", stderr_string(&out));
    let json = parse_json(&stdout_string(&out));
    assert_eq!(json["device_key"], "S3Z1NB0K123456");
}

#[test]
fn alerts_are_queryable() {
    let env = TestEnv::new();
    std::fs::write(
        env.tmp.path().join("config.toml"),
        "[history]\nmin_interval_secs = 0\n",
    )
    .unwrap();
    env.watch_once(&["--health"]);
    // A second sample with a critical NVMe warning produces persisted alerts.
    env.watch_once_env(&["--health"], &[("FAKE_NVME_CRITICAL", "1")]);
    let out = env.run(&["alerts", "--json"]);
    assert!(out.status.success());
    let json = parse_json(&stdout_string(&out));
    let alerts = json["alerts"].as_array().unwrap();
    assert!(
        !alerts.is_empty(),
        "critical transition must raise alerts: {json}"
    );
    assert!(alerts
        .iter()
        .any(|a| a["code"] == "health_changed" || a["code"] == "nvme_media_errors_increased"));
}

#[test]
fn config_subcommand_lifecycle() {
    let env = TestEnv::new();
    let out = env.run(&["config", "--path"]);
    assert!(out.status.success());
    let path = stdout_string(&out).trim().to_string();
    assert!(path.ends_with("config.toml"), "{path}");

    let out = env.run(&["config", "--init"]);
    assert!(out.status.success());
    assert!(std::path::Path::new(&path).exists());

    let out = env.run(&["config", "--init"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr_string(&out).contains("already exists"));

    let out = env.run(&["config", "--init", "--force"]);
    assert!(out.status.success());

    let out = env.run(&["config", "--show", "--json"]);
    assert!(out.status.success());
    let json = parse_json(&stdout_string(&out));
    assert_eq!(json["config"]["refresh_interval_secs"], 5);
    assert_eq!(json["config"]["thresholds"]["temperature_critical_c"], 60);
}

#[test]
fn crucial_wear_is_explicit_and_not_false_critical() {
    let env = TestEnv::new();
    let out = env
        .command()
        .env("FAKE_CRUCIAL", "1")
        .args(["--device", "/dev/sda", "--smart"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = stdout_string(&out);
    assert!(text.contains("SSD Lifetime Remaining"), "{text}");
    assert!(text.contains("98%"), "{text}");
    assert!(text.contains("SSD Wear Consumed"), "{text}");
    assert!(text.contains("2%"), "{text}");
    assert!(!text.contains("CRIT"), "no false critical alert: {text}");
    assert!(!text.contains("98% used"), "{text}");

    let out = env
        .command()
        .env("FAKE_CRUCIAL", "1")
        .args(["--device", "/dev/sda", "--json"])
        .output()
        .unwrap();
    let json = parse_json(&stdout_string(&out));
    let wear = &json["devices"][0]["health"]["wear"];
    assert_eq!(wear["lifetime_remaining"], 98);
    assert_eq!(wear["wear_consumed"], 2);
    assert_eq!(wear["percentage_used"], Value::Null);
    assert_eq!(json["devices"][0]["health"]["status"], "good");
}

#[test]
fn version_flag_works() {
    let env = TestEnv::new();
    let out = env.run(&["--version"]);
    assert!(out.status.success());
    assert!(stdout_string(&out).contains("diskscope"));
}

#[test]
fn invalid_config_is_an_explicit_error() {
    let env = TestEnv::new();
    let config = env.tmp.path().join("config.toml");
    std::fs::write(
        &config,
        "[thresholds]\ntemperature_warning_c = 90\ntemperature_critical_c = 60\n",
    )
    .unwrap();
    let out = env.run(&["--list"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr_string(&out).contains("must be lower"));
}
