//! The commands the interface calls, and the events it listens to.
//!
//! Every command returns `Result<_, String>` so a failure is shown in the
//! interface with its reason rather than swallowed: a refused allocation, a
//! CPU without AVX2, an affinity mask with no allowed processor, or a history
//! database that cannot be written.

use std::sync::Arc;

use ramtest_engine::bench::{self, BenchConfig, BenchResult};
use ramtest_engine::{
    arch, export, memory, Affinity, Algorithm, CoverageSnapshot, CpuCapabilities, EngineConfig,
    EngineError, EngineEvent, Emitter, ErrorRecord, MemoryInfo, Plan, Preset, Progress, RunReport,
    Test,
};
use ramtest_engine::history::RunSummary;
use serde::Serialize;
use tauri::{AppHandle, Emitter as _, Manager, State};

use crate::state::{AppState, Settings};
use crate::win32;

/// The event name the interface listens to.
pub const ENGINE_EVENT: &str = "engine://event";

#[derive(Debug, Clone, Serialize)]
pub struct SystemInfo {
    pub cpu: CpuCapabilities,
    pub memory_total_mib: u64,
    pub memory_available_mib: u64,
    pub engine_version: String,
    pub data_dir: String,
    pub history_count: usize,
    pub sensors_available: bool,
    pub logical_cpus: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct StartInfo {
    pub plan: Plan,
    pub cpu: CpuCapabilities,
    pub memory: MemoryInfo,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunStatus {
    pub active: bool,
    pub finished: bool,
    pub progress: Option<Progress>,
}

/// One message on `engine://event`.
#[derive(Debug, Clone, Serialize)]
pub struct EngineNotice {
    /// `started`, `progress`, `error` or `finished`.
    pub kind: String,
    pub progress: Option<Progress>,
    pub error: Option<ErrorRecord>,
    pub report: Option<RunReport>,
    pub plan: Option<Plan>,
    pub cpu: Option<CpuCapabilities>,
    pub config: Option<EngineConfig>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PresetInfo {
    pub id: String,
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AlgorithmInfo {
    pub id: String,
    pub label: String,
    pub description: String,
}

fn lock<'a, T>(mutex: &'a std::sync::Mutex<T>) -> std::sync::MutexGuard<'a, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn notice_of(event: EngineEvent) -> EngineNotice {
    let empty = || EngineNotice {
        kind: String::new(),
        progress: None,
        error: None,
        report: None,
        plan: None,
        cpu: None,
        config: None,
    };

    match event {
        EngineEvent::Started { plan, config, cpu } => EngineNotice {
            kind: String::from("started"),
            plan: Some(plan),
            cpu: Some(cpu),
            config: Some(config),
            ..empty()
        },
        EngineEvent::Progress(progress) => EngineNotice {
            kind: String::from("progress"),
            progress: Some(progress),
            ..empty()
        },
        EngineEvent::Error(error) => EngineNotice {
            kind: String::from("error"),
            error: Some(error),
            ..empty()
        },
        EngineEvent::Finished(report) => EngineNotice {
            kind: String::from("finished"),
            report: Some(*report),
            ..empty()
        },
    }
}

/// Store a report, beep, and keep the history row.
fn persist_report(state: &AppState, report: &RunReport) {
    {
        let mut last = lock(&state.last_report);
        *last = Some(report.clone());
    }

    let profile = lock(&state.settings).profile.clone();
    {
        let history = lock(&state.history);
        if let Err(error) = history.remember(&profile, report) {
            tracing::error!(%error, "could not store the run in the history");
        }
    }

    let beep_finish = lock(&state.settings).beep_on_finish;
    if beep_finish {
        win32::beep_information();
    }
}

fn make_emitter(app: &AppHandle) -> Emitter {
    let handle = app.clone();
    Arc::new(move |event: EngineEvent| {
        let notice = notice_of(event);
        let kind = notice.kind.clone();
        let beep = if kind == "error" {
            let state = handle.state::<AppState>();
            let value = lock(&state.settings).beep_on_error;
            value
        } else {
            false
        };

        if kind == "finished" {
            if let Some(report) = notice.report.clone() {
                let state = handle.state::<AppState>();
                persist_report(&state, &report);
            }
        }

        let _ = handle.emit(ENGINE_EVENT, notice);

        if beep {
            win32::beep_error();
        }
    })
}

/// Affinity and priority for the workers, applied on their own threads.
fn thread_hook(config: &EngineConfig, cpu: &CpuCapabilities) -> Option<ramtest_engine::ThreadHook> {
    let affinity = config.affinity.clone();
    if matches!(affinity, Affinity::All) {
        return None;
    }
    let processors = cpu.logical_cpus.clamp(1, 64);

    Some(Arc::new(move |index: usize| {
        let mask: u64 = match affinity {
            Affinity::All => return Ok(()),
            Affinity::OneToOne => 1u64 << (index % processors),
            Affinity::Mask { mask } => mask,
        };
        if mask == 0 {
            return Ok(());
        }
        if !win32::pin_current_thread(mask as usize) {
            return Err(EngineError::Platform(format!(
                "could not pin worker {index} to {mask:#x}; the mask needs at least one processor this process may use"
            )));
        }
        // Best effort: a rejected priority is not a reason to stop a test.
        let _ = win32::raise_current_thread_priority();
        Ok(())
    }))
}

#[tauri::command]
pub fn system_info(state: State<'_, AppState>) -> SystemInfo {
    let cpu = arch::detect();
    let info = memory::system_memory();
    let history_count = {
        let history = lock(&state.history);
        history.count().unwrap_or(0)
    };
    SystemInfo {
        memory_total_mib: info.total_mib(),
        memory_available_mib: info.available_mib(),
        cpu,
        engine_version: String::from(ramtest_engine::version()),
        data_dir: state.data_dir.to_string_lossy().to_string(),
        history_count,
        sensors_available: crate::hwinfo::available(),
        logical_cpus: std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1),
    }
}

#[tauri::command]
pub fn cpu_capabilities() -> CpuCapabilities {
    arch::detect()
}

#[tauri::command]
pub fn memory_info() -> MemoryInfo {
    memory::system_memory()
}

#[tauri::command]
pub fn presets() -> Vec<PresetInfo> {
    Preset::ALL
        .iter()
        .map(|preset| PresetInfo {
            id: String::from(preset.id()),
            label: String::from(preset.label()),
            description: String::from(preset.description()),
        })
        .collect()
}

#[tauri::command]
pub fn algorithms() -> Vec<AlgorithmInfo> {
    Algorithm::ALL
        .iter()
        .map(|algorithm| AlgorithmInfo {
            id: String::from(algorithm.id()),
            label: String::from(algorithm.label()),
            description: String::from(algorithm.description()),
        })
        .collect()
}

#[tauri::command]
pub fn profile_config(state: State<'_, AppState>, profile: String) -> Result<EngineConfig, String> {
    if profile == "custom" {
        let history = lock(&state.history);
        if let Some(config) = history.custom_profile().map_err(|error| error.to_string())? {
            return Ok(config);
        }
        return Ok(Preset::Custom.config());
    }

    Ok(Preset::ALL
        .iter()
        .copied()
        .find(|preset| preset.id() == profile)
        .unwrap_or(Preset::Standard)
        .config())
}

#[tauri::command]
pub fn save_custom_profile(state: State<'_, AppState>, config: EngineConfig) -> Result<(), String> {
    config.validate().map_err(|error| error.to_string())?;
    let history = lock(&state.history);
    history
        .save_custom_profile(&config)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn settings_get(state: State<'_, AppState>) -> Settings {
    lock(&state.settings).clone()
}

#[tauri::command]
pub fn settings_set(state: State<'_, AppState>, settings: Settings) -> Result<(), String> {
    state
        .save_settings(&settings)
        .map_err(|error| error.to_string())?;
    *lock(&state.settings) = settings;
    Ok(())
}

#[tauri::command]
pub fn start_test(
    app: AppHandle,
    state: State<'_, AppState>,
    config: EngineConfig,
) -> Result<StartInfo, String> {
    let mut slot = lock(&state.run);

    if let Some(existing) = slot.as_ref() {
        if !existing.is_finished() {
            return Err(String::from(
                "a test is already running: stop it before starting another",
            ));
        }
    }
    if let Some(finished) = slot.take() {
        // Keep the finished run's page bitmaps for the heatmap before its
        // buffers are released.
        let source = finished.coverage_source();
        let _ = finished.join();
        *lock(&state.last_coverage) = Some(source);
    }

    let cpu = arch::detect();
    let hook = thread_hook(&config, &cpu);
    let emitter = make_emitter(&app);
    let test = Test::start_with(config, cpu.clone(), hook, emitter)
        .map_err(|error| error.to_string())?;
    let plan = test.plan().clone();
    *slot = Some(test);

    Ok(StartInfo {
        plan,
        cpu,
        memory: memory::system_memory(),
    })
}

#[tauri::command]
pub fn pause_test(state: State<'_, AppState>) {
    if let Some(test) = lock(&state.run).as_ref() {
        test.pause();
    }
}

#[tauri::command]
pub fn resume_test(state: State<'_, AppState>) {
    if let Some(test) = lock(&state.run).as_ref() {
        test.resume();
    }
}

#[tauri::command]
pub fn stop_test(state: State<'_, AppState>) {
    if let Some(test) = lock(&state.run).as_ref() {
        test.stop();
    }
}

#[tauri::command]
pub fn test_status(state: State<'_, AppState>) -> RunStatus {
    let slot = lock(&state.run);
    match slot.as_ref() {
        Some(test) => RunStatus {
            active: true,
            finished: test.is_finished(),
            progress: Some(test.progress()),
        },
        None => RunStatus {
            active: false,
            finished: false,
            progress: None,
        },
    }
}

/// Join the finished run and release its buffers. Called by the interface
/// once it has seen the `finished` event.
#[tauri::command]
pub fn finish_test(state: State<'_, AppState>) -> Result<Option<RunReport>, String> {
    let finished = {
        let slot = lock(&state.run);
        match slot.as_ref() {
            Some(test) => test.is_finished(),
            None => false,
        }
    };
    if !finished {
        return Ok(None);
    }

    let test = lock(&state.run).take();
    let Some(test) = test else {
        return Ok(None);
    };

    // The bitmaps stay available after the join, so the heatmap keeps showing
    // the final state once the workers have released their memory.
    let source = test.coverage_source();
    let report = test.join();
    *lock(&state.last_coverage) = Some(source);
    Ok(report)
}

/// The per-page coverage heatmap: the state of every 4 KiB page, grouped
/// into a grid of at most `max_cells` cells. While a test runs the data comes
/// live from the workers' coverage maps; after it ends, from the last run.
#[tauri::command]
pub fn coverage_snapshot(
    state: State<'_, AppState>,
    columns: usize,
    max_cells: usize,
) -> Option<CoverageSnapshot> {
    {
        let slot = lock(&state.run);
        if let Some(test) = slot.as_ref() {
            return Some(test.coverage_snapshot(columns, max_cells));
        }
    }
    let last = lock(&state.last_coverage);
    last.as_ref().map(|source| source.snapshot(columns, max_cells))
}

#[tauri::command]
pub fn last_report(state: State<'_, AppState>) -> Option<RunReport> {
    lock(&state.last_report).clone()
}

#[tauri::command]
pub fn history_list(state: State<'_, AppState>, limit: usize) -> Result<Vec<RunSummary>, String> {
    let history = lock(&state.history);
    history
        .list(limit.clamp(1, 1000))
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn history_load(state: State<'_, AppState>, id: i64) -> Result<Option<RunReport>, String> {
    let history = lock(&state.history);
    history.load(id).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn history_delete(state: State<'_, AppState>, id: i64) -> Result<bool, String> {
    let history = lock(&state.history);
    history.delete(id).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn history_clear(state: State<'_, AppState>) -> Result<usize, String> {
    let history = lock(&state.history);
    history.clear().map_err(|error| error.to_string())
}

/// Write one run to `path` as CSV or JSON. `id` selects a stored run; leave
/// it out for the last run.
#[tauri::command]
pub fn export_report(
    state: State<'_, AppState>,
    id: Option<i64>,
    path: String,
    format: String,
) -> Result<String, String> {
    let report = match id {
        Some(id) => {
            let history = lock(&state.history);
            history
                .load(id)
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("no stored run with id {id}"))?
        }
        None => lock(&state.last_report)
            .clone()
            .ok_or_else(|| String::from("no finished run to export"))?,
    };

    let content = if format.eq_ignore_ascii_case("json") {
        export::report_json(&report).map_err(|error| error.to_string())?
    } else {
        export::report_csv(&report)
    };

    std::fs::write(&path, content)
        .map_err(|error| format!("could not write {path}: {error}"))?;
    Ok(path)
}

#[tauri::command]
pub fn export_history(
    state: State<'_, AppState>,
    path: String,
    format: String,
) -> Result<String, String> {
    let summaries = {
        let history = lock(&state.history);
        history.list(1000).map_err(|error| error.to_string())?
    };

    let content = if format.eq_ignore_ascii_case("json") {
        export::history_json(&summaries).map_err(|error| error.to_string())?
    } else {
        export::history_csv(&summaries)
    };

    std::fs::write(&path, content)
        .map_err(|error| format!("could not write {path}: {error}"))?;
    Ok(path)
}

/// The benchmark runs off the interface thread: it allocates its own buffers
/// and times them.
#[tauri::command]
pub async fn run_benchmark(config: BenchConfig) -> Result<BenchResult, String> {
    tauri::async_runtime::spawn_blocking(move || bench::run(config))
        .await
        .map_err(|error| format!("the benchmark task failed: {error}"))?
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn benchmark_scaling(
    bytes: u64,
    threads: usize,
    passes: u32,
) -> Result<f64, String> {
    tauri::async_runtime::spawn_blocking(move || bench::copy_scaling(bytes, threads, passes))
        .await
        .map_err(|error| format!("the benchmark task failed: {error}"))?
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn sensors() -> Option<crate::hwinfo::Sensors> {
    crate::hwinfo::read()
}

/// Open the folder that holds the history database and the settings.
#[tauri::command]
pub fn open_data_dir(state: State<'_, AppState>) -> Result<String, String> {
    let path = state.data_dir.clone();
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&path)
            .spawn()
            .map_err(|error| format!("could not open {}: {error}", path.display()))?;
    }
    Ok(path.to_string_lossy().to_string())
}
