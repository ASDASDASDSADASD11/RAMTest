//! Local history: every finished run, its full report, and the settings and
//! custom profile next to it, in one SQLite file.
//!
//! Nothing here is sent anywhere: the database lives next to the executable in
//! portable mode, and in the app's local data folder otherwise. Deleting the
//! file is a complete reset.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::config::EngineConfig;
use crate::error::EngineError;
use crate::report::{Outcome, RunReport};

/// A row in the history list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunSummary {
    pub id: i64,
    pub started_at_ms: u64,
    pub profile: String,
    pub outcome: Outcome,
    pub duration_ms: u64,
    pub bytes_allocated: u64,
    pub coverage_percent: f64,
    pub errors_total: u64,
    pub workers: usize,
    pub kernel: String,
}

fn db_error(error: rusqlite::Error) -> EngineError {
    EngineError::Platform(format!("history: {error}"))
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS runs (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    started_at_ms      INTEGER NOT NULL,
    profile            TEXT    NOT NULL,
    outcome_json       TEXT    NOT NULL,
    duration_ms        INTEGER NOT NULL,
    bytes_allocated    INTEGER NOT NULL,
    bytes_verified     INTEGER NOT NULL,
    coverage_percent   REAL    NOT NULL,
    errors_total       INTEGER NOT NULL,
    errors_truncated   INTEGER NOT NULL,
    workers            INTEGER NOT NULL,
    kernel             TEXT    NOT NULL,
    requested_isa      TEXT    NOT NULL,
    cache_bypass       INTEGER NOT NULL,
    throughput_avg     REAL    NOT NULL,
    config_json        TEXT    NOT NULL,
    report_json        TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS runs_started ON runs (started_at_ms DESC);
CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

/// The history database. Not `Sync`: the app keeps it behind a `Mutex`, so one
/// connection is used by one thread at a time.
pub struct History {
    conn: Connection,
}

impl History {
    pub fn open(path: &Path) -> Result<Self, EngineError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| EngineError::Platform(format!("history: {error}")))?;
        }
        let conn = Connection::open(path).map_err(db_error)?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")
            .map_err(db_error)?;
        conn.execute_batch(SCHEMA).map_err(db_error)?;
        Ok(Self { conn })
    }

    /// Open an in-memory database: used by the tests and by a run that must
    /// not touch the disk.
    pub fn in_memory() -> Result<Self, EngineError> {
        let conn = Connection::open_in_memory().map_err(db_error)?;
        conn.execute_batch(SCHEMA).map_err(db_error)?;
        Ok(Self { conn })
    }

    /// Store a finished run and return its id.
    pub fn remember(&self, profile: &str, report: &RunReport) -> Result<i64, EngineError> {
        let outcome_json = serde_json::to_string(&report.outcome)
            .map_err(|error| EngineError::Platform(format!("history: {error}")))?;
        let config_json = serde_json::to_string(&report.config)
            .map_err(|error| EngineError::Platform(format!("history: {error}")))?;
        let report_json = serde_json::to_string(report)
            .map_err(|error| EngineError::Platform(format!("history: {error}")))?;

        self.conn
            .execute(
                "INSERT INTO runs (started_at_ms, profile, outcome_json, duration_ms,
                                   bytes_allocated, bytes_verified, coverage_percent,
                                   errors_total, errors_truncated, workers, kernel,
                                   requested_isa, cache_bypass, throughput_avg,
                                   config_json, report_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                params![
                    report.started_at_ms as i64,
                    profile,
                    outcome_json,
                    report.duration_ms as i64,
                    report.bytes_allocated as i64,
                    report.bytes_verified as i64,
                    report.coverage_percent,
                    report.errors_total as i64,
                    i64::from(report.errors_truncated),
                    report.workers as i64,
                    report.kernel.id(),
                    report.requested_isa.id(),
                    i64::from(report.cache_bypass),
                    report.throughput_avg_mbps,
                    config_json,
                    report_json,
                ],
            )
            .map_err(db_error)?;

        Ok(self.conn.last_insert_rowid())
    }

    /// The most recent runs, newest first.
    pub fn list(&self, limit: usize) -> Result<Vec<RunSummary>, EngineError> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT id, started_at_ms, profile, outcome_json, duration_ms,
                        bytes_allocated, coverage_percent, errors_total, workers, kernel
                 FROM runs ORDER BY started_at_ms DESC, id DESC LIMIT ?1",
            )
            .map_err(db_error)?;

        let rows = statement
            .query_map(params![limit as i64], |row| {
                let outcome_json: String = row.get(3)?;
                let outcome = serde_json::from_str(&outcome_json).unwrap_or(Outcome::StoppedByUser);
                Ok(RunSummary {
                    id: row.get(0)?,
                    started_at_ms: row.get::<_, i64>(1)? as u64,
                    profile: row.get(2)?,
                    outcome,
                    duration_ms: row.get::<_, i64>(4)? as u64,
                    bytes_allocated: row.get::<_, i64>(5)? as u64,
                    coverage_percent: row.get(6)?,
                    errors_total: row.get::<_, i64>(7)? as u64,
                    workers: row.get::<_, i64>(8)? as usize,
                    kernel: row.get(9)?,
                })
            })
            .map_err(db_error)?;

        let mut summaries = Vec::new();
        for row in rows {
            summaries.push(row.map_err(db_error)?);
        }
        Ok(summaries)
    }

    /// A full report, for the compare and replay views.
    pub fn load(&self, id: i64) -> Result<Option<RunReport>, EngineError> {
        let json: Option<String> = self
            .conn
            .query_row(
                "SELECT report_json FROM runs WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;

        match json {
            Some(json) => {
                let report = serde_json::from_str(&json)
                    .map_err(|error| EngineError::Platform(format!("history: {error}")))?;
                Ok(Some(report))
            }
            None => Ok(None),
        }
    }

    pub fn delete(&self, id: i64) -> Result<bool, EngineError> {
        let changed = self
            .conn
            .execute("DELETE FROM runs WHERE id = ?1", params![id])
            .map_err(db_error)?;
        Ok(changed > 0)
    }

    /// Remove every stored run. Returns how many were deleted.
    pub fn clear(&self) -> Result<usize, EngineError> {
        let changed = self
            .conn
            .execute("DELETE FROM runs", [])
            .map_err(db_error)?;
        Ok(changed)
    }

    pub fn count(&self) -> Result<usize, EngineError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM runs", [], |row| row.get(0))
            .map_err(db_error)?;
        Ok(count as usize)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, EngineError> {
        self.conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), EngineError> {
        self.conn
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(db_error)?;
        Ok(())
    }

    /// Save the user's own configuration as the Custom profile.
    pub fn save_custom_profile(&self, config: &EngineConfig) -> Result<(), EngineError> {
        let json = serde_json::to_string(config)
            .map_err(|error| EngineError::Platform(format!("history: {error}")))?;
        self.set_setting("profile.custom", &json)
    }

    pub fn custom_profile(&self) -> Result<Option<EngineConfig>, EngineError> {
        let Some(json) = self.get_setting("profile.custom")? else {
            return Ok(None);
        };
        match serde_json::from_str(&json) {
            Ok(config) => Ok(Some(config)),
            // A profile written by an older version that no longer parses is
            // ignored rather than crashing the settings page.
            Err(_) => Ok(None),
        }
    }

    /// Remove every stored setting, leaving the run history alone.
    pub fn reset_settings(&self) -> Result<(), EngineError> {
        self.conn
            .execute("DELETE FROM settings", [])
            .map_err(db_error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Algorithm, EngineConfig, Kernel};
    use crate::profiles::Preset;
    use crate::report::{Outcome, RunReport};

    fn report() -> RunReport {
        let config = Preset::Standard.config();
        RunReport {
            config,
            outcome: Outcome::ErrorsFound,
            started_at_ms: 1_700_000_000_000,
            duration_ms: 65_000,
            bytes_allocated: 8 << 30,
            bytes_verified: 12_345_678_901,
            coverage_percent: 87.5,
            workers: 16,
            requested_isa: crate::config::InstructionSet::Auto,
            kernel: Kernel::Avx2,
            note: None,
            cache_bypass: false,
            errors_total: 3,
            errors_truncated: false,
            errors: Vec::new(),
            throughput_min_mbps: 400.0,
            throughput_avg_mbps: 700.0,
            throughput_max_mbps: 1200.0,
            samples: Vec::new(),
            memory_total_mib: 32_768,
            memory_available_mib: 20_000,
            memory_allocated_mib: 8192,
        }
    }

    #[test]
    fn a_run_round_trips() {
        let history = History::in_memory().unwrap();
        let id = history.remember(Preset::Standard.id(), &report()).unwrap();
        assert!(id > 0);

        let summaries = history.list(10).unwrap();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].errors_total, 3);
        assert_eq!(summaries[0].outcome, Outcome::ErrorsFound);

        let loaded = history.load(id).unwrap().expect("stored report");
        assert_eq!(loaded.coverage_percent, 87.5);
        assert_eq!(loaded.config.iterations, 1);
        assert_eq!(loaded.kernel, Kernel::Avx2);
    }

    #[test]
    fn deleting_and_clearing_work() {
        let history = History::in_memory().unwrap();
        let first = history.remember("quick", &report()).unwrap();
        let second = history.remember("quick", &report()).unwrap();
        assert_eq!(history.count().unwrap(), 2);
        assert!(history.delete(first).unwrap());
        assert_eq!(history.count().unwrap(), 1);
        assert!(history.load(second).unwrap().is_some());
        assert_eq!(history.clear().unwrap(), 1);
        assert_eq!(history.count().unwrap(), 0);
        assert!(history.load(second).unwrap().is_none());
    }

    #[test]
    fn settings_and_custom_profile_persist() {
        let history = History::in_memory().unwrap();
        assert!(history.get_setting("theme").unwrap().is_none());
        history.set_setting("theme", "dark").unwrap();
        assert_eq!(
            history.get_setting("theme").unwrap().as_deref(),
            Some("dark")
        );

        let mut config = EngineConfig::standard();
        config.sequence = vec![Algorithm::Checkerboard];
        config.iterations = 4;
        history.save_custom_profile(&config).unwrap();
        let stored = history.custom_profile().unwrap().expect("custom profile");
        assert_eq!(stored.iterations, 4);
        assert_eq!(stored.sequence, vec![Algorithm::Checkerboard]);
    }
}
