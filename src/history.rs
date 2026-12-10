//! SQLite-backed measurement history, alert log and comparison.
//!
//! The database lives under `$XDG_DATA_HOME/diskscope/history.db` (usually
//! `~/.local/share/diskscope/history.db`).

use crate::alerts::{self, Alert, Metrics};
use crate::config::{self, Config, Thresholds};
use crate::device::DeviceInfo;
use crate::health::{HealthAssessment, HealthStatus, Severity};
use crate::smart::SmartData;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use std::path::{Path, PathBuf};
use thiserror::Error;

const SCHEMA_VERSION: i64 = 2;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS devices (
    device_key TEXT PRIMARY KEY,
    vendor     TEXT,
    model      TEXT,
    serial     TEXT,
    firmware   TEXT,
    first_seen INTEGER NOT NULL,
    last_seen  INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS samples (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    device_key           TEXT NOT NULL,
    ts                   INTEGER NOT NULL,
    health               TEXT NOT NULL,
    temperature_c        INTEGER,
    power_on_hours       INTEGER,
    power_cycles         INTEGER,
    overall_passed       INTEGER,
    reallocated_sectors  INTEGER,
    pending_sectors      INTEGER,
    offline_uncorrectable INTEGER,
    udma_crc_errors      INTEGER,
    nvme_percentage_used INTEGER,
    nvme_available_spare INTEGER,
    nvme_media_errors    INTEGER,
    snapshot_json        TEXT,
    wear_consumed        INTEGER,
    lifetime_remaining   INTEGER
);
CREATE INDEX IF NOT EXISTS idx_samples_device_ts ON samples(device_key, ts);
CREATE TABLE IF NOT EXISTS alerts (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    device_key TEXT NOT NULL,
    ts         INTEGER NOT NULL,
    severity   TEXT NOT NULL,
    code       TEXT NOT NULL,
    message    TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_alerts_device_ts ON alerts(device_key, ts);
"#;

#[derive(Debug, Error)]
pub enum HistoryError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("cannot create history directory {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("history schema version {found} is newer than supported ({supported})")]
    SchemaTooNew { found: i64, supported: i64 },
}

/// One stored measurement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sample {
    pub id: i64,
    pub device_key: String,
    pub ts: i64,
    pub health: HealthStatus,
    pub temperature_c: Option<i64>,
    pub power_on_hours: Option<u64>,
    pub power_cycles: Option<u64>,
    pub overall_passed: Option<bool>,
    pub reallocated_sectors: Option<u64>,
    pub pending_sectors: Option<u64>,
    pub offline_uncorrectable: Option<u64>,
    pub udma_crc_errors: Option<u64>,
    pub nvme_percentage_used: Option<u8>,
    pub nvme_available_spare: Option<u8>,
    pub nvme_media_errors: Option<u64>,
    /// Documented wear consumed percentage (schema v2).
    pub wear_consumed: Option<u8>,
    /// Documented lifetime remaining percentage (schema v2).
    pub lifetime_remaining: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_json: Option<String>,
}

impl Sample {
    /// Wear consumed, falling back to the legacy NVMe column for rows written
    /// by schema v1.
    pub fn effective_wear_consumed(&self) -> Option<u8> {
        self.wear_consumed.or(self.nvme_percentage_used)
    }

    /// Lifetime remaining, derived only when a wear figure is known.
    pub fn effective_lifetime_remaining(&self) -> Option<u8> {
        self.lifetime_remaining.or_else(|| {
            self.effective_wear_consumed()
                .map(|w| 100u8.saturating_sub(w))
        })
    }

    pub fn metrics(&self) -> Metrics {
        Metrics {
            health: self.health,
            temperature_c: self.temperature_c,
            reallocated_sectors: self.reallocated_sectors,
            pending_sectors: self.pending_sectors,
            offline_uncorrectable: self.offline_uncorrectable,
            udma_crc_errors: self.udma_crc_errors,
            wear_consumed: self.effective_wear_consumed(),
            lifetime_remaining: self.effective_lifetime_remaining(),
            nvme_available_spare: self.nvme_available_spare,
            nvme_media_errors: self.nvme_media_errors,
            power_on_hours: self.power_on_hours,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoredAlert {
    pub id: i64,
    pub device_key: String,
    pub ts: i64,
    pub severity: Severity,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoredDevice {
    pub device_key: String,
    pub vendor: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub firmware: Option<String>,
    pub first_seen: i64,
    pub last_seen: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diff {
    pub field: String,
    pub old: String,
    pub new: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Comparison {
    pub device_key: String,
    pub older: Sample,
    pub newer: Sample,
    pub diffs: Vec<Diff>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecordOutcome {
    pub sample_id: i64,
    pub alerts: Vec<Alert>,
}

/// Handle to the history database.
pub struct History {
    conn: Connection,
}

fn optional_u64(row: &Row<'_>, idx: usize) -> rusqlite::Result<Option<u64>> {
    let value: Option<i64> = row.get(idx)?;
    Ok(value.map(|v| v.max(0) as u64))
}

fn optional_bool(row: &Row<'_>, idx: usize) -> rusqlite::Result<Option<bool>> {
    let value: Option<i64> = row.get(idx)?;
    Ok(value.map(|v| v != 0))
}

fn sample_from_row(row: &Row<'_>) -> rusqlite::Result<Sample> {
    let health: String = row.get(3)?;
    Ok(Sample {
        id: row.get(0)?,
        device_key: row.get(1)?,
        ts: row.get(2)?,
        health: HealthStatus::parse(&health),
        temperature_c: row.get(4)?,
        power_on_hours: optional_u64(row, 5)?,
        power_cycles: optional_u64(row, 6)?,
        overall_passed: optional_bool(row, 7)?,
        reallocated_sectors: optional_u64(row, 8)?,
        pending_sectors: optional_u64(row, 9)?,
        offline_uncorrectable: optional_u64(row, 10)?,
        udma_crc_errors: optional_u64(row, 11)?,
        nvme_percentage_used: row
            .get::<_, Option<i64>>(12)?
            .map(|v| v.clamp(0, 255) as u8),
        nvme_available_spare: row
            .get::<_, Option<i64>>(13)?
            .map(|v| v.clamp(0, 255) as u8),
        nvme_media_errors: optional_u64(row, 14)?,
        snapshot_json: row.get(15)?,
        wear_consumed: row
            .get::<_, Option<i64>>(16)?
            .map(|v| v.clamp(0, 255) as u8),
        lifetime_remaining: row
            .get::<_, Option<i64>>(17)?
            .map(|v| v.clamp(0, 100) as u8),
    })
}

const SAMPLE_COLUMNS: &str = "id, device_key, ts, health, temperature_c, power_on_hours, \
    power_cycles, overall_passed, reallocated_sectors, pending_sectors, offline_uncorrectable, \
    udma_crc_errors, nvme_percentage_used, nvme_available_spare, nvme_media_errors, snapshot_json, \
    wear_consumed, lifetime_remaining";

impl History {
    /// Open (and initialize) the database at `path`.
    pub fn open(path: &Path) -> Result<Self, HistoryError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| HistoryError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    /// In-memory database for tests and ephemeral use.
    pub fn open_in_memory() -> Result<Self, HistoryError> {
        Self::init(Connection::open_in_memory()?)
    }

    /// Open the XDG database when history is enabled in the config.
    pub fn open_default(config: &Config) -> Result<Option<Self>, HistoryError> {
        if !config.history.enabled {
            return Ok(None);
        }
        Self::open(&config::database_path()).map(Some)
    }

    fn init(conn: Connection) -> Result<Self, HistoryError> {
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        match version {
            0 => {
                conn.execute_batch(SCHEMA)?;
                conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            1 => {
                // v1 -> v2: documented wear figures (raw data preserved).
                conn.execute_batch(
                    "ALTER TABLE samples ADD COLUMN wear_consumed INTEGER;
                     ALTER TABLE samples ADD COLUMN lifetime_remaining INTEGER;",
                )?;
                conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            v if v > SCHEMA_VERSION => {
                return Err(HistoryError::SchemaTooNew {
                    found: v,
                    supported: SCHEMA_VERSION,
                });
            }
            _ => {}
        }
        Ok(Self { conn })
    }

    /// Record a measurement, compute alerts against the previous one and
    /// persist both. Returns the emitted alerts.
    pub fn record(
        &mut self,
        device: &DeviceInfo,
        smart: &SmartData,
        health: &HealthAssessment,
        thresholds: &Thresholds,
        now: i64,
    ) -> Result<RecordOutcome, HistoryError> {
        let key = device.key();
        let metrics = Metrics::from_smart(smart, health);
        let tx = self.conn.transaction()?;

        tx.execute(
            "INSERT INTO devices (device_key, vendor, model, serial, firmware, first_seen, last_seen)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
             ON CONFLICT(device_key) DO UPDATE SET
                last_seen = excluded.last_seen,
                vendor = COALESCE(excluded.vendor, devices.vendor),
                model = COALESCE(excluded.model, devices.model),
                serial = COALESCE(excluded.serial, devices.serial),
                firmware = COALESCE(excluded.firmware, devices.firmware)",
            params![
                key,
                device.vendor,
                device.model,
                device.serial,
                device.firmware,
                now
            ],
        )?;

        let previous = {
            let mut stmt = tx.prepare(&format!(
                "SELECT {SAMPLE_COLUMNS} FROM samples WHERE device_key = ?1 ORDER BY ts DESC, id DESC LIMIT 1"
            ))?;
            stmt.query_row([&key], sample_from_row).optional()?
        };
        let prev_metrics = previous.as_ref().map(Sample::metrics);
        let new_alerts = alerts::evaluate(prev_metrics.as_ref(), &metrics, thresholds);

        let snapshot = serde_json::to_string(smart).ok();
        tx.execute(
            "INSERT INTO samples (device_key, ts, health, temperature_c, power_on_hours,
                power_cycles, overall_passed, reallocated_sectors, pending_sectors,
                offline_uncorrectable, udma_crc_errors, nvme_percentage_used,
                nvme_available_spare, nvme_media_errors, snapshot_json,
                wear_consumed, lifetime_remaining)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                key,
                now,
                metrics.health.as_str(),
                metrics.temperature_c,
                metrics.power_on_hours.map(|v| v as i64),
                smart.power_cycles.map(|v| v as i64),
                smart.overall_passed.map(|b| b as i64),
                metrics.reallocated_sectors.map(|v| v as i64),
                metrics.pending_sectors.map(|v| v as i64),
                metrics.offline_uncorrectable.map(|v| v as i64),
                metrics.udma_crc_errors.map(|v| v as i64),
                smart.nvme_percentage_used().map(|v| v as i64),
                metrics.nvme_available_spare.map(|v| v as i64),
                metrics.nvme_media_errors.map(|v| v as i64),
                snapshot,
                metrics.wear_consumed.map(|v| v as i64),
                metrics.lifetime_remaining.map(|v| v as i64),
            ],
        )?;
        let sample_id = tx.last_insert_rowid();

        for alert in &new_alerts {
            tx.execute(
                "INSERT INTO alerts (device_key, ts, severity, code, message) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![key, now, alert.severity.as_str(), alert.code, alert.message],
            )?;
        }
        tx.commit()?;
        Ok(RecordOutcome {
            sample_id,
            alerts: new_alerts,
        })
    }

    pub fn latest(&self, device_key: &str) -> Result<Option<Sample>, HistoryError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {SAMPLE_COLUMNS} FROM samples WHERE device_key = ?1 ORDER BY ts DESC, id DESC LIMIT 1"
        ))?;
        let sample = stmt.query_row([device_key], sample_from_row).optional()?;
        Ok(sample)
    }

    /// Record a sample at most once per `min_interval_secs` (0 disables
    /// throttling). Returns `None` when the sample was skipped.
    ///
    /// Alerts are computed against the last *recorded* sample: a change that
    /// accumulated between two samples is still reported as a delta.
    pub fn record_throttled(
        &mut self,
        device: &DeviceInfo,
        smart: &SmartData,
        health: &HealthAssessment,
        thresholds: &Thresholds,
        now: i64,
        min_interval_secs: u64,
    ) -> Result<Option<RecordOutcome>, HistoryError> {
        if min_interval_secs > 0 {
            if let Some(latest) = self.latest(&device.key())? {
                if now.saturating_sub(latest.ts) < min_interval_secs as i64 {
                    return Ok(None);
                }
            }
        }
        self.record(device, smart, health, thresholds, now)
            .map(Some)
    }

    /// Chronologically ordered samples (oldest first), limited to the most
    /// recent `limit` entries.
    pub fn samples(&self, device_key: &str, limit: usize) -> Result<Vec<Sample>, HistoryError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {SAMPLE_COLUMNS} FROM samples WHERE device_key = ?1 ORDER BY ts DESC, id DESC LIMIT ?2"
        ))?;
        let mut rows: Vec<Sample> = stmt
            .query_map(params![device_key, limit as i64], sample_from_row)?
            .collect::<Result<_, _>>()?;
        rows.reverse();
        Ok(rows)
    }

    /// (timestamp, temperature) pairs, oldest first.
    pub fn temperature_series(
        &self,
        device_key: &str,
        limit: usize,
    ) -> Result<Vec<(i64, i64)>, HistoryError> {
        let mut stmt = self.conn.prepare(
            "SELECT ts, temperature_c FROM samples
             WHERE device_key = ?1 AND temperature_c IS NOT NULL
             ORDER BY ts DESC, id DESC LIMIT ?2",
        )?;
        let mut rows: Vec<(i64, i64)> = stmt
            .query_map(params![device_key, limit as i64], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })?
            .collect::<Result<_, _>>()?;
        rows.reverse();
        Ok(rows)
    }

    pub fn alerts_for(
        &self,
        device_key: Option<&str>,
        limit: usize,
    ) -> Result<Vec<StoredAlert>, HistoryError> {
        let map = |r: &Row<'_>| -> rusqlite::Result<StoredAlert> {
            let severity: String = r.get(3)?;
            Ok(StoredAlert {
                id: r.get(0)?,
                device_key: r.get(1)?,
                ts: r.get(2)?,
                severity: Severity::parse(&severity),
                code: r.get(4)?,
                message: r.get(5)?,
            })
        };
        let mut out = match device_key {
            Some(key) => {
                let mut stmt = self.conn.prepare(
                    "SELECT id, device_key, ts, severity, code, message FROM alerts
                     WHERE device_key = ?1 ORDER BY ts DESC, id DESC LIMIT ?2",
                )?;
                let rows = stmt
                    .query_map(params![key, limit as i64], map)?
                    .collect::<Result<Vec<_>, _>>()?;
                rows
            }
            None => {
                let mut stmt = self.conn.prepare(
                    "SELECT id, device_key, ts, severity, code, message FROM alerts
                     ORDER BY ts DESC, id DESC LIMIT ?1",
                )?;
                let rows = stmt
                    .query_map(params![limit as i64], map)?
                    .collect::<Result<Vec<_>, _>>()?;
                rows
            }
        };
        out.reverse();
        Ok(out)
    }

    pub fn devices(&self) -> Result<Vec<StoredDevice>, HistoryError> {
        let mut stmt = self.conn.prepare(
            "SELECT device_key, vendor, model, serial, firmware, first_seen, last_seen
             FROM devices ORDER BY last_seen DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(StoredDevice {
                    device_key: r.get(0)?,
                    vendor: r.get(1)?,
                    model: r.get(2)?,
                    serial: r.get(3)?,
                    firmware: r.get(4)?,
                    first_seen: r.get(5)?,
                    last_seen: r.get(6)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }

    /// Compare the two most recent samples. Returns `None` when there are
    /// fewer than two measurements.
    pub fn compare_latest(&self, device_key: &str) -> Result<Option<Comparison>, HistoryError> {
        let samples = self.samples(device_key, 2)?;
        if samples.len() < 2 {
            return Ok(None);
        }
        let older = samples[0].clone();
        let newer = samples[1].clone();
        let diffs = diff_samples(&older, &newer);
        Ok(Some(Comparison {
            device_key: device_key.to_string(),
            older,
            newer,
            diffs,
        }))
    }

    /// Delete samples/alerts older than `retention_days`. Returns deleted
    /// (samples, alerts). A retention of 0 keeps everything.
    pub fn prune(&mut self, retention_days: u32, now: i64) -> Result<(usize, usize), HistoryError> {
        if retention_days == 0 {
            return Ok((0, 0));
        }
        let cutoff = now.saturating_sub(i64::from(retention_days) * 86_400);
        let samples = self
            .conn
            .execute("DELETE FROM samples WHERE ts < ?1", [cutoff])?;
        let alerts = self
            .conn
            .execute("DELETE FROM alerts WHERE ts < ?1", [cutoff])?;
        Ok((samples, alerts))
    }

    #[cfg(test)]
    fn count(&self, table: &str) -> i64 {
        self.conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }
}

fn diff_opt<T: PartialEq + ToString>(
    field: &str,
    old: Option<T>,
    new: Option<T>,
    out: &mut Vec<Diff>,
) {
    if old != new {
        out.push(Diff {
            field: field.to_string(),
            old: old.map(|v| v.to_string()).unwrap_or_else(|| "n/a".into()),
            new: new.map(|v| v.to_string()).unwrap_or_else(|| "n/a".into()),
        });
    }
}

/// Field-by-field differences between two samples.
pub fn diff_samples(older: &Sample, newer: &Sample) -> Vec<Diff> {
    let mut out = Vec::new();
    if older.health != newer.health {
        out.push(Diff {
            field: "health".into(),
            old: older.health.label().into(),
            new: newer.health.label().into(),
        });
    }
    diff_opt(
        "temperature_c",
        older.temperature_c,
        newer.temperature_c,
        &mut out,
    );
    diff_opt(
        "power_on_hours",
        older.power_on_hours,
        newer.power_on_hours,
        &mut out,
    );
    diff_opt(
        "power_cycles",
        older.power_cycles,
        newer.power_cycles,
        &mut out,
    );
    diff_opt(
        "reallocated_sectors",
        older.reallocated_sectors,
        newer.reallocated_sectors,
        &mut out,
    );
    diff_opt(
        "pending_sectors",
        older.pending_sectors,
        newer.pending_sectors,
        &mut out,
    );
    diff_opt(
        "offline_uncorrectable",
        older.offline_uncorrectable,
        newer.offline_uncorrectable,
        &mut out,
    );
    diff_opt(
        "udma_crc_errors",
        older.udma_crc_errors,
        newer.udma_crc_errors,
        &mut out,
    );
    diff_opt(
        "wear_consumed",
        older.effective_wear_consumed(),
        newer.effective_wear_consumed(),
        &mut out,
    );
    diff_opt(
        "lifetime_remaining",
        older.effective_lifetime_remaining(),
        newer.effective_lifetime_remaining(),
        &mut out,
    );
    diff_opt(
        "nvme_available_spare",
        older.nvme_available_spare,
        newer.nvme_available_spare,
        &mut out,
    );
    diff_opt(
        "nvme_media_errors",
        older.nvme_media_errors,
        newer.nvme_media_errors,
        &mut out,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{DiskType, Interface};
    use crate::health::assess;
    use crate::smart::{AttributeKind, SmartAttribute, SmartSource};

    fn device() -> DeviceInfo {
        DeviceInfo {
            path: "/dev/sda".into(),
            name: "sda".into(),
            vendor: Some("Test".into()),
            model: Some("Disk".into()),
            serial: Some("SERIAL1".into()),
            firmware: Some("FW".into()),
            capacity_bytes: Some(1),
            disk_type: DiskType::Ssd,
            interface: Interface::Sata,
            removable: false,
            rotational: Some(false),
            sysfs_path: None,
            smart_type: None,
        }
    }

    fn smart_with(reallocated: u64, temp: Option<i64>) -> SmartData {
        SmartData {
            source: SmartSource::Smartctl,
            available: true,
            overall_passed: Some(true),
            temperature_c: temp,
            attributes: vec![SmartAttribute {
                id: 5,
                name: "Reallocated_Sector_Ct".into(),
                kind: AttributeKind::from_id(5),
                value: Some(100),
                worst: Some(100),
                threshold: Some(10),
                raw_value: Some(reallocated),
                raw_string: Some(reallocated.to_string()),
                prefailure: true,
                failing: false,
            }],
            ..Default::default()
        }
    }

    fn record(h: &mut History, smart: &SmartData, ts: i64) -> RecordOutcome {
        let health = assess(smart, &Thresholds::default());
        h.record(&device(), smart, &health, &Thresholds::default(), ts)
            .unwrap()
    }

    #[test]
    fn records_and_reads_samples() {
        let mut h = History::open_in_memory().unwrap();
        record(&mut h, &smart_with(0, Some(30)), 100);
        record(&mut h, &smart_with(1, Some(31)), 200);
        let samples = h.samples("SERIAL1", 10).unwrap();
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0].ts, 100);
        assert_eq!(samples[1].temperature_c, Some(31));
        assert_eq!(samples[1].reallocated_sectors, Some(1));
        assert!(samples[1]
            .snapshot_json
            .as_deref()
            .unwrap()
            .contains("Reallocated"));
        let latest = h.latest("SERIAL1").unwrap().unwrap();
        assert_eq!(latest.ts, 200);
    }

    #[test]
    fn alerts_fire_on_change_and_are_persisted() {
        let mut h = History::open_in_memory().unwrap();
        let first = record(&mut h, &smart_with(0, Some(30)), 100);
        assert!(first.alerts.is_empty());
        let second = record(&mut h, &smart_with(2, Some(30)), 200);
        assert!(second
            .alerts
            .iter()
            .any(|a| a.code == "reallocated_increased"));
        // The health status also changed (good -> warning), so two alerts.
        assert!(second.alerts.iter().any(|a| a.code == "health_changed"));
        let alerts = h.alerts_for(Some("SERIAL1"), 10).unwrap();
        assert_eq!(alerts.len(), second.alerts.len());
        assert!(alerts.iter().any(|a| a.severity == Severity::Warning));
        assert_eq!(h.alerts_for(None, 10).unwrap().len(), alerts.len());
    }

    #[test]
    fn temperature_series_is_chronological_and_skips_nulls() {
        let mut h = History::open_in_memory().unwrap();
        record(&mut h, &smart_with(0, Some(30)), 100);
        record(&mut h, &smart_with(0, None), 200);
        record(&mut h, &smart_with(0, Some(35)), 300);
        let series = h.temperature_series("SERIAL1", 10).unwrap();
        assert_eq!(series, vec![(100, 30), (300, 35)]);
    }

    #[test]
    fn compare_latest_reports_diffs() {
        let mut h = History::open_in_memory().unwrap();
        record(&mut h, &smart_with(0, Some(30)), 100);
        record(&mut h, &smart_with(3, Some(41)), 200);
        let cmp = h.compare_latest("SERIAL1").unwrap().unwrap();
        assert!(cmp
            .diffs
            .iter()
            .any(|d| d.field == "reallocated_sectors" && d.old == "0" && d.new == "3"));
        assert!(cmp
            .diffs
            .iter()
            .any(|d| d.field == "temperature_c" && d.new == "41"));
    }

    #[test]
    fn compare_requires_two_samples() {
        let mut h = History::open_in_memory().unwrap();
        record(&mut h, &smart_with(0, Some(30)), 100);
        assert!(h.compare_latest("SERIAL1").unwrap().is_none());
    }

    #[test]
    fn devices_are_upserted_once() {
        let mut h = History::open_in_memory().unwrap();
        record(&mut h, &smart_with(0, Some(30)), 100);
        record(&mut h, &smart_with(0, Some(30)), 200);
        assert_eq!(h.devices().unwrap().len(), 1);
        assert_eq!(h.count("devices"), 1);
        assert_eq!(h.count("samples"), 2);
    }

    #[test]
    fn throttled_recording_skips_recent_samples() {
        let mut h = History::open_in_memory().unwrap();
        let smart = smart_with(0, Some(30));
        let health = assess(&smart, &Thresholds::default());
        let dev = device();
        let first = h
            .record_throttled(&dev, &smart, &health, &Thresholds::default(), 1000, 300)
            .unwrap();
        assert!(first.is_some());
        let skipped = h
            .record_throttled(&dev, &smart, &health, &Thresholds::default(), 1100, 300)
            .unwrap();
        assert!(skipped.is_none());
        let later = h
            .record_throttled(&dev, &smart, &health, &Thresholds::default(), 1300, 300)
            .unwrap();
        assert!(later.is_some());
        assert_eq!(h.count("samples"), 2);
    }

    #[test]
    fn throttling_zero_records_everything() {
        let mut h = History::open_in_memory().unwrap();
        let smart = smart_with(0, Some(30));
        let health = assess(&smart, &Thresholds::default());
        let dev = device();
        for ts in [1000, 1001, 1002] {
            let out = h
                .record_throttled(&dev, &smart, &health, &Thresholds::default(), ts, 0)
                .unwrap();
            assert!(out.is_some());
        }
        assert_eq!(h.count("samples"), 3);
    }

    #[test]
    fn prune_removes_old_rows() {
        let mut h = History::open_in_memory().unwrap();
        record(&mut h, &smart_with(0, Some(30)), 0);
        record(&mut h, &smart_with(1, Some(31)), 100 * 86_400);
        let (samples, _) = h.prune(30, 100 * 86_400).unwrap();
        assert_eq!(samples, 1);
        assert_eq!(h.count("samples"), 1);
    }

    #[test]
    fn retention_zero_keeps_everything() {
        let mut h = History::open_in_memory().unwrap();
        record(&mut h, &smart_with(0, Some(30)), 0);
        assert_eq!(h.prune(0, 1_000_000).unwrap(), (0, 0));
    }

    const V1_SCHEMA: &str = r#"
CREATE TABLE devices (
    device_key TEXT PRIMARY KEY, vendor TEXT, model TEXT, serial TEXT, firmware TEXT,
    first_seen INTEGER NOT NULL, last_seen INTEGER NOT NULL
);
CREATE TABLE samples (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    device_key TEXT NOT NULL, ts INTEGER NOT NULL, health TEXT NOT NULL,
    temperature_c INTEGER, power_on_hours INTEGER, power_cycles INTEGER,
    overall_passed INTEGER, reallocated_sectors INTEGER, pending_sectors INTEGER,
    offline_uncorrectable INTEGER, udma_crc_errors INTEGER,
    nvme_percentage_used INTEGER, nvme_available_spare INTEGER,
    nvme_media_errors INTEGER, snapshot_json TEXT
);
CREATE TABLE alerts (
    id INTEGER PRIMARY KEY AUTOINCREMENT, device_key TEXT NOT NULL, ts INTEGER NOT NULL,
    severity TEXT NOT NULL, code TEXT NOT NULL, message TEXT NOT NULL
);
PRAGMA user_version = 1;
"#;

    #[test]
    fn migrates_v1_database_without_losing_rows() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("history.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(V1_SCHEMA).unwrap();
            conn.execute(
                "INSERT INTO samples (device_key, ts, health, nvme_percentage_used)
                 VALUES ('OLD', 10, 'good', 7)",
                [],
            )
            .unwrap();
        }
        let h = History::open(&path).unwrap();
        let samples = h.samples("OLD", 10).unwrap();
        assert_eq!(samples.len(), 1);
        // New columns are absent for old rows, but the legacy NVMe value is
        // still usable and never turned into an invented lifetime.
        assert_eq!(samples[0].wear_consumed, None);
        assert_eq!(samples[0].lifetime_remaining, None);
        assert_eq!(samples[0].effective_wear_consumed(), Some(7));
        assert_eq!(samples[0].effective_lifetime_remaining(), Some(93));
        let version: i64 = h
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
    }

    #[test]
    fn refuses_a_newer_schema() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("history.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(V1_SCHEMA).unwrap();
            conn.pragma_update(None, "user_version", 99).unwrap();
        }
        match History::open(&path) {
            Err(HistoryError::SchemaTooNew { found, .. }) => assert_eq!(found, 99),
            Err(other) => panic!("expected SchemaTooNew, got {other}"),
            Ok(_) => panic!("expected SchemaTooNew, got a successful open"),
        }
    }

    #[test]
    fn documented_wear_is_recorded_separately_from_legacy_nvme_column() {
        let mut h = History::open_in_memory().unwrap();
        let mut smart = smart_with(0, Some(30));
        smart.model_name = Some("CT240BX500SSD1".into());
        smart.attributes.push(SmartAttribute {
            id: 202,
            name: "Percent_Lifetime_Remain".into(),
            kind: AttributeKind::from_id(202),
            value: Some(98),
            worst: Some(98),
            threshold: Some(1),
            raw_value: Some(2),
            raw_string: Some("2".into()),
            prefailure: false,
            failing: false,
        });
        let health = assess(&smart, &Thresholds::default());
        h.record(&device(), &smart, &health, &Thresholds::default(), 500)
            .unwrap();
        let sample = h.latest("SERIAL1").unwrap().unwrap();
        assert_eq!(sample.wear_consumed, Some(2));
        assert_eq!(sample.lifetime_remaining, Some(98));
        assert_eq!(sample.nvme_percentage_used, None);
    }
}
