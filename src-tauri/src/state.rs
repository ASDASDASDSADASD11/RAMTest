//! Where local data lives, the persisted settings, and the shared app state.

use std::path::PathBuf;
use std::sync::Mutex;

use ramtest_engine::{CoverageSource, EngineConfig, EngineError, History, RunReport, Test};
use serde::{Deserialize, Serialize};

/// The folder holding the history database, the settings and the logs.
///
/// Portable first: if `RAMTEST_DATA_DIR` is set, if `RAMTEST_PORTABLE=1`, if
/// a file named `ramtest.portable` sits next to the executable, or if a
/// `data` folder already does, everything lives there. Otherwise
/// `%APPDATA%\RAMTest`. No account and no cloud are involved either way.
pub fn data_dir() -> PathBuf {
    if let Ok(explicit) = std::env::var("RAMTEST_DATA_DIR") {
        if !explicit.trim().is_empty() {
            return PathBuf::from(explicit);
        }
    }

    if let Ok(executable) = std::env::current_exe() {
        if let Some(folder) = executable.parent() {
            let flagged = std::env::var("RAMTEST_PORTABLE")
                .map(|value| value == "1")
                .unwrap_or(false)
                || folder.join("ramtest.portable").exists()
                || folder.join("data").is_dir();
            if flagged {
                return folder.join("data");
            }
        }
    }

    match std::env::var_os("APPDATA") {
        Some(appdata) => PathBuf::from(appdata).join("RAMTest"),
        None => PathBuf::from(".ramtest"),
    }
}

/// What the app remembers between launches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `dark` by default; `light` is offered but the app is designed dark.
    pub theme: String,
    /// The profile last chosen (`quick`, `standard`, …).
    pub profile: String,
    pub beep_on_error: bool,
    pub beep_on_finish: bool,
    /// Start a test as soon as the app opens.
    pub autostart: bool,
    /// Stop the test after the duration in `config.stop`.
    pub auto_stop_duration: bool,
    /// Stop the test once the coverage target in `config.stop` is reached.
    pub auto_stop_coverage: bool,
    /// Read HWiNFO's shared memory for temperatures, clocks and power.
    pub hwinfo: bool,
    /// Reduce animation in the interface.
    pub reduce_motion: bool,
    /// The full engine configuration: memory, threads, affinity, instruction
    /// set, cache mode, patterns, iterations, seed and stop conditions.
    pub config: EngineConfig,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: String::from("dark"),
            profile: String::from("standard"),
            beep_on_error: true,
            beep_on_finish: false,
            autostart: false,
            auto_stop_duration: false,
            auto_stop_coverage: false,
            hwinfo: false,
            reduce_motion: false,
            config: EngineConfig::standard(),
        }
    }
}

const SETTINGS_KEY: &str = "app.settings";

pub struct AppState {
    pub history: Mutex<History>,
    pub settings: Mutex<Settings>,
    pub run: Mutex<Option<Test>>,
    pub last_report: Mutex<Option<RunReport>>,
    /// The page bitmaps of the last finished run, so the coverage heatmap
    /// stays visible after the workers have released their buffers.
    pub last_coverage: Mutex<Option<CoverageSource>>,
    pub data_dir: PathBuf,
}

impl AppState {
    pub fn new(data_dir: PathBuf) -> Result<Self, EngineError> {
        let history = History::open(&data_dir.join("history.sqlite"))?;
        let settings = match history.get_setting(SETTINGS_KEY)? {
            Some(json) => serde_json::from_str(&json).unwrap_or_default(),
            None => Settings::default(),
        };
        Ok(Self {
            history: Mutex::new(history),
            settings: Mutex::new(settings),
            run: Mutex::new(None),
            last_report: Mutex::new(None),
            last_coverage: Mutex::new(None),
            data_dir,
        })
    }

    /// A state that runs without a database file: used when the history file
    /// cannot be opened, so the tester itself still starts.
    pub fn without_history(data_dir: PathBuf) -> Result<Self, EngineError> {
        Ok(Self {
            history: Mutex::new(History::in_memory()?),
            settings: Mutex::new(Settings::default()),
            run: Mutex::new(None),
            last_report: Mutex::new(None),
            last_coverage: Mutex::new(None),
            data_dir,
        })
    }

    /// The last resort: everything in memory, nothing persisted.
    pub fn in_memory_only() -> Result<Self, EngineError> {
        Self::without_history(std::env::temp_dir().join("RAMTest"))
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<(), EngineError> {        let history = self
            .history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let json = serde_json::to_string(settings)
            .map_err(|error| EngineError::Platform(format!("settings: {error}")))?;
        history.set_setting(SETTINGS_KEY, &json)
    }
}
