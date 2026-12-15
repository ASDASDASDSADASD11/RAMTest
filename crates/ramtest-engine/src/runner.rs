//! The run: worker threads, the monitor that samples them, and the handle
//! the UI and the CLI drive.
//!
//! Workers own their buffers and never share them, so no locks sit in the hot
//! path: progress travels through relaxed atomics (bytes, pages, errors), and
//! pause/stop through the gate checked at page boundaries. The UI thread is
//! therefore never blocked by a running test, and a test never freezes the UI.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::algorithms::{self, Ctx, Fault, FaultSink};
use crate::arch::{self, AccessMode, CpuCapabilities};
use crate::config::{Algorithm, CacheMode, EngineConfig, InstructionSet, Kernel};
use crate::control::Gate;
use crate::coverage::{CoverageMap, CoverageSnapshot, CoverageSource};
use crate::error::EngineError;
use crate::memory::{self, MemoryInfo, Plan};
use crate::region::{Region, PAGE_WORDS};
use crate::report::{Counters, ErrorRecord, Outcome, Progress, RunReport, RunState, Sample};
use crate::rng;

/// How often the monitor samples the run.
pub const SAMPLE_INTERVAL: Duration = Duration::from_millis(250);

/// How many mismatches are kept as full records. Every mismatch is counted;
/// past this limit the run is marked truncated instead of growing without bound.
pub const MAX_ERROR_RECORDS: usize = 200;

/// Per-thread setup run on each worker before it touches memory: affinity and
/// priority on Windows, nothing in tests.
pub type ThreadHook = Arc<dyn Fn(usize) -> Result<(), EngineError> + Send + Sync>;

/// What the engine tells the caller while it runs.
#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    /// Buffers are claimed, threads created, the run is starting.
    Started {
        plan: Plan,
        config: EngineConfig,
        cpu: CpuCapabilities,
    },
    Progress(Progress),
    Error(ErrorRecord),
    Finished(Box<RunReport>),
}

pub type Emitter = Arc<dyn Fn(EngineEvent) + Send + Sync>;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// Deliver an event without letting a panicking listener kill the monitor: a
/// UI that throws must never leave a test running forever.
fn deliver(shared: &Shared, event: EngineEvent) {
    let emitter = Arc::clone(&shared.emit);
    let _ = catch_unwind(AssertUnwindSafe(move || emitter(event)));
}

struct Shared {
    gate: Gate,
    counters: Counters,
    emit: Emitter,
    hook: Option<ThreadHook>,
    config: EngineConfig,
    plan: Plan,
    memory: MemoryInfo,
    requested_isa: InstructionSet,
    kernel: Kernel,
    note: Option<String>,
    cache_bypass: bool,
    started: Instant,
    started_at_ms: u64,
    bytes_total: u64,
    workers: usize,
    alive: AtomicU64,
    sweeps: AtomicU64,
    current: Mutex<Option<Algorithm>>,
    error_log: Mutex<Vec<ErrorRecord>>,
    truncated: AtomicBool,
    state: Mutex<RunState>,
    outcome: Mutex<Option<Outcome>>,
    samples: Mutex<Vec<Sample>>,
    report: Mutex<Option<RunReport>>,
    /// The per-worker page bitmaps, shared with the heatmap snapshot.
    coverage: CoverageSource,
}

impl Shared {
    fn coverage(&self) -> f64 {
        self.counters.coverage_percent()
    }

    fn set_outcome(&self, outcome: Outcome) -> bool {
        let mut slot = self.outcome.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return false;
        }
        *slot = Some(outcome);
        true
    }

    fn set_state(&self, state: RunState) {
        let mut slot = self.state.lock().unwrap_or_else(|e| e.into_inner());
        *slot = state;
    }

    fn state(&self) -> RunState {
        *self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn progress(&self) -> Progress {
        let elapsed_ms = self.started.elapsed().as_millis() as u64;
        let bytes = self.counters.bytes();
        Progress {
            state: self.state(),
            elapsed_ms,
            bytes_verified: bytes,
            bytes_total: self.bytes_total,
            throughput_mbps: Progress::throughput(bytes, elapsed_ms),
            coverage_percent: self.coverage(),
            errors: self.gate.errors(),
            sweeps: self.sweeps.load(Ordering::Relaxed),
            pattern: *self.current.lock().unwrap_or_else(|e| e.into_inner()),
            workers: self.workers,
            kernel: self.kernel,
            note: self.note.clone(),
            requested_isa: self.requested_isa,
            cache_bypass: self.cache_bypass,
        }
    }

    fn fail(&self, reason: String) {
        self.set_outcome(Outcome::Failed {
            reason: reason.clone(),
        });
        self.gate.stop();
        self.set_state(RunState::Stopping);
    }
}

/// A worker's fault sink: counts every mismatch, keeps the first
/// [`MAX_ERROR_RECORDS`] as full records, and tells the caller immediately.
struct WorkerSink {
    shared: Arc<Shared>,
    worker: usize,
}

impl FaultSink for WorkerSink {
    fn fault(&mut self, fault: Fault) {
        let index = self.shared.gate.note_error();
        let algorithm = self
            .shared
            .current
            .lock()
            .map(|slot| *slot)
            .unwrap_or(None)
            .unwrap_or(Algorithm::Pseudorandom);
        let record = ErrorRecord {
            index,
            timestamp_ms: now_ms(),
            elapsed_ms: self.shared.started.elapsed().as_millis() as u64,
            coverage_percent: self.shared.coverage(),
            worker: self.worker,
            algorithm,
            expected: fault.expected,
            actual: fault.actual,
            xor: fault.expected ^ fault.actual,
            address: fault.address,
            offset_words: fault.offset_words as u64,
            page: (fault.offset_words / PAGE_WORDS) as u64,
        };

        let kept = {
            let mut log = self
                .shared
                .error_log
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if log.len() < MAX_ERROR_RECORDS {
                log.push(record.clone());
                true
            } else {
                self.shared.truncated.store(true, Ordering::Relaxed);
                false
            }
        };

        if kept {
            deliver(&self.shared, EngineEvent::Error(record));
        }
    }
}

/// One worker's body: claim its buffer, touch it in, then walk the pattern
/// sequence until its iterations are done or the gate stops it.
fn worker_body(
    index: usize,
    region: &mut Region,
    shared: &Arc<Shared>,
    access: AccessMode,
    kernel: Kernel,
) {
    let words = region.words();
    let pages = words.div_ceil(PAGE_WORDS) as u64;
    shared.counters.add_total_pages(pages);

    if let Some(hook) = &shared.hook {
        if let Err(error) = hook(index) {
            shared.fail(format!("worker {index}: {error}"));
            return;
        }
    }

    // Commit every page before the clock matters, so the first sweep is not
    // dominated by page faults.
    region.touch();

    // The coverage bitmap is shared with the run, so the interface can draw
    // the per-page heatmap while the worker marks pages lock-free.
    let map = Arc::clone(&shared.coverage.maps[index]);
    let base_address = region.base_address();
    let iterations = shared.config.iterations.max(1);
    let sequence = shared.config.sequence.clone();
    let seed = rng::base_seed(shared.config.rng, shared.config.seed);
    let mut sink = WorkerSink {
        shared: Arc::clone(shared),
        worker: index,
    };

    'iterations: for _iteration in 0..iterations {
        for (position, algorithm) in sequence.iter().copied().enumerate() {
            if shared.gate.checkpoint() {
                break 'iterations;
            }
            {
                let mut current = shared.current.lock().unwrap_or_else(|e| e.into_inner());
                *current = Some(algorithm);
            }

            let mut ctx = Ctx::new(
                access,
                kernel,
                &shared.gate,
                map.as_ref(),
                &mut sink,
                &shared.counters,
                index,
                rng::mix(seed, position as u64),
                base_address,
                iterations,
                shared.config.retention_hold_ms,
            );
            algorithms::run(algorithm, region, &mut ctx);
        }
        shared.sweeps.fetch_add(1, Ordering::Relaxed);
    }
}

fn worker(index: usize, mut region: Region, shared: Arc<Shared>, access: AccessMode, kernel: Kernel) {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        worker_body(index, &mut region, &shared, access, kernel)
    }));

    if outcome.is_err() {
        // A pattern panicked (an engine bug rather than a hardware fault):
        // end the run and say so, instead of leaving the monitor waiting.
        shared.fail(format!(
            "worker {index} panicked; the run was stopped and its memory released"
        ));
        shared.set_state(RunState::Stopping);
    }

    // The buffer is released here, on the worker, when this function returns.
    shared.alive.fetch_sub(1, Ordering::SeqCst);
}

/// Sample the run, apply the duration and coverage limits, and finish when
/// every worker has returned.
fn monitor(shared: Arc<Shared>) {
    let mut last_bytes = 0u64;
    let mut last_at = Instant::now();

    loop {
        std::thread::sleep(SAMPLE_INTERVAL);

        let elapsed = shared.started.elapsed();
        let bytes = shared.counters.bytes();
        let coverage = shared.coverage();
        let errors = shared.gate.errors();

        if let Some(limit) = shared.config.stop.max_duration_secs {
            if elapsed.as_secs_f64() >= limit && shared.set_outcome(Outcome::DurationReached) {
                shared.gate.stop();
                shared.set_state(RunState::Stopping);
            }
        }
        if let Some(target) = shared.config.stop.target_coverage {
            if coverage + 1e-9 >= target && shared.set_outcome(Outcome::CoverageReached) {
                shared.gate.stop();
                shared.set_state(RunState::Stopping);
            }
        }

        // Instantaneous throughput for the timeline: MiB added over the
        // interval that passed.
        let now = Instant::now();
        let seconds = now.duration_since(last_at).as_secs_f64();
        if seconds > 0.0 {
            let delta_mib = (bytes.saturating_sub(last_bytes)) as f64 / (1024.0 * 1024.0);
            let instant = delta_mib / seconds;
            last_bytes = bytes;
            last_at = now;

            let mut samples = shared.samples.lock().unwrap_or_else(|e| e.into_inner());
            if samples.len() < 7200 {
                samples.push(Sample {
                    t_ms: elapsed.as_millis() as u64,
                    throughput_mbps: instant,
                    coverage_percent: coverage,
                    errors,
                });
            }
        }

        deliver(&shared, EngineEvent::Progress(shared.progress()));

        if shared.alive.load(Ordering::SeqCst) == 0 {
            break;
        }
    }

    let report = assemble(&shared);
    {
        let mut slot = shared.report.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(report.clone());
    }
    shared.set_state(RunState::Finished);
    deliver(&shared, EngineEvent::Finished(Box::new(report)));
}

fn assemble(shared: &Arc<Shared>) -> RunReport {
    let duration_ms = shared.started.elapsed().as_millis() as u64;
    let errors_total = shared.gate.errors();

    let recorded = shared
        .outcome
        .lock()
        .map(|slot| slot.clone())
        .unwrap_or(None);
    let outcome = match recorded {
        Some(outcome) if matches!(outcome, Outcome::Failed { .. }) => outcome,
        Some(outcome) if errors_total > 0 => {
            if outcome.is_stopped() {
                outcome
            } else {
                Outcome::ErrorsFound
            }
        }
        Some(outcome) => outcome,
        None => {
            if errors_total > 0 {
                Outcome::ErrorsFound
            } else {
                Outcome::Completed
            }
        }
    };

    let bytes_verified = shared.counters.bytes();
    let samples = shared
        .samples
        .lock()
        .map(|list| list.clone())
        .unwrap_or_default();

    let mut min = f64::MAX;
    let mut max = 0.0f64;
    let mut counted = 0usize;
    for sample in &samples {
        if sample.throughput_mbps.is_finite() {
            min = min.min(sample.throughput_mbps);
            max = max.max(sample.throughput_mbps);
            counted += 1;
        }
    }
    if counted == 0 || !min.is_finite() {
        min = 0.0;
    }

    let errors = shared
        .error_log
        .lock()
        .map(|log| log.clone())
        .unwrap_or_default();
    let truncated = shared.truncated.load(Ordering::Relaxed) || errors.len() as u64 != errors_total;

    RunReport {
        config: shared.config.clone(),
        outcome,
        started_at_ms: shared.started_at_ms,
        duration_ms,
        bytes_allocated: shared.plan.bytes,
        bytes_verified,
        coverage_percent: shared.coverage(),
        workers: shared.workers,
        requested_isa: shared.requested_isa,
        kernel: shared.kernel,
        note: shared.note.clone(),
        cache_bypass: shared.cache_bypass,
        errors_total,
        errors_truncated: truncated,
        errors,
        throughput_min_mbps: min,
        throughput_avg_mbps: Progress::throughput(bytes_verified, duration_ms),
        throughput_max_mbps: max,
        samples,
        memory_total_mib: shared.memory.total_mib(),
        memory_available_mib: shared.memory.available_mib(),
        memory_allocated_mib: shared.plan.bytes >> 20,
    }
}

/// A running (or finished) test.
pub struct Test {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
    monitor: Option<JoinHandle<()>>,
    plan: Plan,
    cpu: CpuCapabilities,
}

impl Test {
    /// Start a test with this machine's capabilities and no thread hook.
    pub fn start(config: EngineConfig, emit: Emitter) -> Result<Self, EngineError> {
        let cpu = arch::detect();
        Self::start_with(config, cpu, None, emit)
    }

    /// Start a test. Buffers are allocated before any thread runs, so an out
    /// of memory condition is reported here rather than surfacing as a worker
    /// that silently did nothing.
    pub fn start_with(
        config: EngineConfig,
        cpu: CpuCapabilities,
        hook: Option<ThreadHook>,
        emit: Emitter,
    ) -> Result<Self, EngineError> {
        config.validate()?;
        let resolved = arch::resolve(config.instruction_set, &cpu)?;

        let (access, bypass_note) = match &config.cache_mode {
            CacheMode::Normal => (AccessMode::Normal, None),
            CacheMode::Bypass { require } => {
                if cpu.streaming {
                    (AccessMode::Streaming, None)
                } else if *require {
                    return Err(EngineError::CacheBypassUnavailable(
                        "; uncheck \"require\" to run with cached access",
                    ));
                } else {
                    (
                        AccessMode::Normal,
                        Some(String::from(
                            "cache bypass is not available on this platform: running with normal cached access",
                        )),
                    )
                }
            }
        };

        let info = memory::system_memory();
        let plan = memory::plan(&config, info, cpu.logical_cpus)?;

        let mut regions = Vec::with_capacity(plan.per_worker.len());
        for share in &plan.per_worker {
            regions.push(Region::allocate(*share as usize)?);
        }

        // One page bitmap per worker, created here so the run and the
        // interface share them from the first page onwards.
        let coverage = CoverageSource {
            maps: plan
                .per_worker
                .iter()
                .map(|share| Arc::new(CoverageMap::new((*share as usize) / 8)))
                .collect(),
            bases: regions
                .iter()
                .map(|region| region.base_address())
                .collect(),
            shares: plan.per_worker.clone(),
        };

        let mut notes = Vec::new();
        if let Some(note) = &resolved.note {
            notes.push(note.clone());
        }
        if let Some(note) = &plan.note {
            notes.push(note.clone());
        }
        if let Some(note) = &bypass_note {
            notes.push(note.clone());
        }
        let note = if notes.is_empty() {
            None
        } else {
            Some(notes.join("; "))
        };

        let workers = plan.workers;
        let bytes_total = plan.bytes;

        let shared = Arc::new(Shared {
            gate: Gate::new(config.stop.stop_on_error),
            counters: Counters::new(),
            emit: Arc::clone(&emit),
            hook,
            config: config.clone(),
            plan: plan.clone(),
            memory: info,
            requested_isa: config.instruction_set,
            kernel: resolved.kernel,
            note,
            cache_bypass: matches!(access, AccessMode::Streaming),
            started: Instant::now(),
            started_at_ms: now_ms(),
            bytes_total,
            workers,
            alive: AtomicU64::new(workers as u64),
            sweeps: AtomicU64::new(0),
            current: Mutex::new(None),
            error_log: Mutex::new(Vec::new()),
            truncated: AtomicBool::new(false),
            state: Mutex::new(RunState::Allocating),
            outcome: Mutex::new(None),
            samples: Mutex::new(Vec::new()),
            report: Mutex::new(None),
            coverage,
        });

        deliver(
            &shared,
            EngineEvent::Started {
                plan: plan.clone(),
                config: config.clone(),
                cpu: cpu.clone(),
            },
        );

        shared.set_state(RunState::Running);

        let mut handles = Vec::with_capacity(workers);
        for (index, region) in regions.into_iter().enumerate() {
            let worker_shared = Arc::clone(&shared);
            let handle = std::thread::Builder::new()
                .name(format!("ramtest-worker-{index}"))
                .spawn(move || worker(index, region, worker_shared, access, resolved.kernel));
            match handle {
                Ok(handle) => handles.push(handle),
                Err(error) => {
                    // Undo cleanly: stop the workers already running, let
                    // them return, then report why the test could not start.
                    shared.gate.stop();
                    shared.set_state(RunState::Stopping);
                    for started in handles.drain(..) {
                        let _ = started.join();
                    }
                    return Err(EngineError::Platform(format!(
                        "could not start worker {index}: {error}"
                    )));
                }
            }
        }

        let monitor_shared = Arc::clone(&shared);
        let monitor = std::thread::Builder::new()
            .name(String::from("ramtest-monitor"))
            .spawn(move || monitor(monitor_shared));

        let monitor = match monitor {
            Ok(monitor) => monitor,
            Err(error) => {
                shared.gate.stop();
                shared.set_state(RunState::Stopping);
                for started in handles.drain(..) {
                    let _ = started.join();
                }
                return Err(EngineError::Platform(format!(
                    "could not start the monitor: {error}"
                )));
            }
        };

        Ok(Self {
            shared,
            workers: handles,
            monitor: Some(monitor),
            plan,
            cpu,
        })
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    pub fn cpu(&self) -> &CpuCapabilities {
        &self.cpu
    }

    pub fn pause(&self) {
        if self.shared.gate.is_stopped() {
            return;
        }
        self.shared.gate.pause();
        self.shared.set_state(RunState::Paused);
        let progress = self.shared.progress();
        deliver(&self.shared, EngineEvent::Progress(progress));
    }

    pub fn resume(&self) {
        if self.shared.gate.is_stopped() {
            return;
        }
        self.shared.gate.resume();
        self.shared.set_state(RunState::Running);
        let progress = self.shared.progress();
        deliver(&self.shared, EngineEvent::Progress(progress));
    }

    /// Stop the run and keep what was verified so far. The report says it was
    /// stopped; it is never recorded as a pass.
    pub fn stop(&self) {
        self.shared.set_outcome(Outcome::StoppedByUser);
        self.shared.gate.stop();
        self.shared.set_state(RunState::Stopping);
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.shared.state(), RunState::Finished)
    }

    pub fn progress(&self) -> Progress {
        self.shared.progress()
    }

    /// The per-worker page bitmaps of this run. Cloning is cheap: the maps
    /// are shared with the workers, so a snapshot taken after the run ends
    /// still sees the final state.
    pub fn coverage_source(&self) -> CoverageSource {
        self.shared.coverage.clone()
    }

    /// The heatmap grid: page states per worker, grouped into at most
    /// `max_cells` cells.
    pub fn coverage_snapshot(&self, columns: usize, max_cells: usize) -> CoverageSnapshot {
        self.shared.coverage.snapshot(columns, max_cells)
    }

    pub fn errors(&self) -> Vec<ErrorRecord> {
        self.shared
            .error_log
            .lock()
            .map(|log| log.clone())
            .unwrap_or_default()
    }

    /// The finished report, if the run has already finished.
    pub fn report(&self) -> Option<RunReport> {
        self.shared
            .report
            .lock()
            .map(|slot| slot.clone())
            .unwrap_or(None)
    }

    /// Join the monitor and the workers. Returns the report, which every
    /// shutdown path produces (stopped, failed or completed).
    pub fn join(mut self) -> Option<RunReport> {
        self.join_inner()
    }

    fn join_inner(&mut self) -> Option<RunReport> {
        if let Some(monitor) = self.monitor.take() {
            let _ = monitor.join();
        }
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
        self.report()
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        // Dropping the handle never leaves a thread running: stop the run,
        // join every worker, and release the buffers with it.
        if self.monitor.is_some() || !self.workers.is_empty() {
            self.shared.set_outcome(Outcome::StoppedByUser);
            self.shared.gate.stop();
            let _ = self.join_inner();
        }
    }
}
