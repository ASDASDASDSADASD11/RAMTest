//! The desktop host: window, plugins, shared state and the command surface.
//!
//! The engine does all the work; this crate only hosts it, applies the
//! Windows-specific settings (affinity, priority, beeps, HWiNFO) and keeps the
//! interface's state in memory.

mod commands;
mod hwinfo;
mod state;
mod win32;

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::Manager;
use tracing_subscriber::EnvFilter;

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// Open the app state. A database that cannot be opened is moved aside and
/// retried, and a state without history is used as the last resort: a broken
/// history file must never stop the tester from running.
fn open_state(data_dir: &Path) -> state::AppState {
    match state::AppState::new(data_dir.to_path_buf()) {
        Ok(app_state) => app_state,
        Err(error) => {
            tracing::error!(%error, "the history database could not be opened");
            let _ = std::fs::create_dir_all(data_dir);
            let database = data_dir.join("history.sqlite");
            let backup: PathBuf = data_dir.join(format!("history.sqlite.broken-{}", unix_now()));
            if database.exists() {
                let _ = std::fs::rename(&database, &backup);
            }
            match state::AppState::new(data_dir.to_path_buf()) {
                Ok(app_state) => app_state,
                Err(error) => {
                    tracing::error!(%error, "history is unavailable for this session");
                    match state::AppState::without_history(data_dir.to_path_buf()) {
                        Ok(app_state) => app_state,
                        Err(error) => {
                            tracing::error!(%error, "no state at all; starting with defaults");
                            state::AppState::in_memory_only()
                                .expect("in-memory state must be constructible")
                        }
                    }
                }
            }
        }
    }
}

pub fn run() {
    let filter = EnvFilter::try_from_env("RAMTEST_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();

    let data_dir = state::data_dir();
    tracing::info!(folder = %data_dir.display(), "local data");

    let app_state = open_state(&data_dir);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            app.manage(app_state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::system_info,
            commands::cpu_capabilities,
            commands::memory_info,
            commands::presets,
            commands::algorithms,
            commands::profile_config,
            commands::save_custom_profile,
            commands::settings_get,
            commands::settings_set,
            commands::start_test,
            commands::pause_test,
            commands::resume_test,
            commands::stop_test,
            commands::test_status,
            commands::finish_test,
            commands::coverage_snapshot,
            commands::last_report,
            commands::history_list,
            commands::history_load,
            commands::history_delete,
            commands::history_clear,
            commands::export_report,
            commands::export_history,
            commands::run_benchmark,
            commands::benchmark_scaling,
            commands::sensors,
            commands::open_data_dir,
        ])
        .run(tauri::generate_context!())
        .expect("RAMTest failed to start");
}
