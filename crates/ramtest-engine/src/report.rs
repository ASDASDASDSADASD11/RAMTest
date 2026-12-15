//! Progress, error records and the final report of a run.

use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::config::{Algorithm, EngineConfig, InstructionSet, Kernel};

/// Counters every worker updates as it runs.
#[derive(Debug, Default)]
pub struct Counters {
    bytes_verified: AtomicU64,
    pages_verified: AtomicU64,
    pages_total: AtomicU64,
}

impl Counters {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn add_bytes(&self, bytes: u64) {
        self.bytes_verified.fetch_add(bytes, Ordering::Relaxed);
    }

    #[inline]
    pub fn add_pages(&self, pages: u64) {
        self.pages_verified.fetch_add(pages, Ordering::Relaxed);
    }

    #[inline]
    pub fn add_total_pages(&self, pages: u64) {
        self.pages_total.fetch_add(pages, Ordering::Relaxed);
    }

    #[inline]
    pub fn bytes(&self) -> u64 {
        self.bytes_verified.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn pages_verified(&self) -> u64 {
        self.pages_verified.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn pages_total(&self) -> u64 {
        self.pages_total.load(Ordering::Relaxed)
    }

    /// Verified share of the whole allocation, 0.0..=100.0.
    pub fn coverage_percent(&self) -> f64 {
        let total = self.pages_total();
        if total == 0 {
            return 0.0;
        }
        let verified = self.pages_verified().min(total);
        (verified as f64 / total as f64) * 100.0
    }
}

/// Where a run is right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    /// The buffers are being claimed and touched in.
    Allocating,
    Running,
    Paused,
    /// Workers are unwinding and the report is being assembled.
    Stopping,
    Finished,
}

impl RunState {
    pub fn label(self) -> &'static str {
        match self {
            RunState::Allocating => "allocating",
            RunState::Running => "running",
            RunState::Paused => "paused",
            RunState::Stopping => "stopping",
            RunState::Finished => "finished",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            RunState::Allocating | RunState::Running | RunState::Paused | RunState::Stopping
        )
    }
}

/// Why a run ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Every configured iteration finished, and nothing mismatched.
    Completed,
    /// At least one word read back different from what was written.
    ErrorsFound,
    /// The user stopped the run.
    StoppedByUser,
    /// The configured duration limit was reached.
    DurationReached,
    /// The configured coverage target was reached.
    CoverageReached,
    /// Setup failed (allocation, worker or platform): nothing was verified.
    Failed { reason: String },
}

impl Outcome {
    pub fn label(&self) -> &'static str {
        match self {
            Outcome::Completed => "completed",
            Outcome::ErrorsFound => "errors found",
            Outcome::StoppedByUser => "stopped",
            Outcome::DurationReached => "duration reached",
            Outcome::CoverageReached => "coverage reached",
            Outcome::Failed { .. } => "failed to start",
        }
    }

    /// Only a run that finished every iteration with no errors is a pass.
    /// A stopped, interrupted or failed run is never shown as one.
    pub fn is_pass(&self) -> bool {
        matches!(self, Outcome::Completed)
    }

    pub fn is_stopped(&self) -> bool {
        matches!(
            self,
            Outcome::StoppedByUser | Outcome::DurationReached | Outcome::CoverageReached
        )
    }
}

/// One mismatch, recorded the moment it is found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorRecord {
    /// 1-based error number within the run.
    pub index: u64,
    /// Unix milliseconds when the error was seen.
    pub timestamp_ms: u64,
    /// Milliseconds since the run started.
    pub elapsed_ms: u64,
    /// Coverage of the whole allocation at the moment of the error.
    pub coverage_percent: f64,
    pub worker: usize,
    pub algorithm: Algorithm,
    pub expected: u64,
    pub actual: u64,
    /// The bits that differ (`expected ^ actual`): a single bit points at one
    /// data line, several bits at a bus, a pattern at an address or a block.
    pub xor: u64,
    /// Address of the word, when the platform exposes it.
    pub address: u64,
    /// Word index inside the worker's region.
    pub offset_words: u64,
    /// Page index inside the worker's region.
    pub page: u64,
}

/// A point on the throughput / coverage timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub t_ms: u64,
    pub throughput_mbps: f64,
    pub coverage_percent: f64,
    pub errors: u64,
}

/// A consistent snapshot of an active run, for the dashboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub state: RunState,
    pub elapsed_ms: u64,
    pub bytes_verified: u64,
    pub bytes_total: u64,
    pub throughput_mbps: f64,
    pub coverage_percent: f64,
    pub errors: u64,
    pub sweeps: u64,
    pub pattern: Option<Algorithm>,
    pub workers: usize,
    pub kernel: Kernel,
    /// Anything the run could not honour exactly (an AVX-512 request without
    /// 512-bit kernels, cache bypass without platform support, a reduced
    /// allocation). Shown with the run rather than hidden.
    pub note: Option<String>,
    pub requested_isa: InstructionSet,
    pub cache_bypass: bool,
}

impl Progress {
    /// MiB verified per second since the run started.
    pub fn throughput(bytes_verified: u64, elapsed_ms: u64) -> f64 {
        if elapsed_ms == 0 {
            return 0.0;
        }
        let seconds = elapsed_ms as f64 / 1000.0;
        (bytes_verified as f64 / (1024.0 * 1024.0)) / seconds
    }
}

/// The final result of a run. Written to the history database and exported.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunReport {
    pub config: EngineConfig,
    pub outcome: Outcome,
    pub started_at_ms: u64,
    pub duration_ms: u64,
    pub bytes_allocated: u64,
    pub bytes_verified: u64,
    pub coverage_percent: f64,
    pub workers: usize,
    pub requested_isa: InstructionSet,
    pub kernel: Kernel,
    pub note: Option<String>,
    pub cache_bypass: bool,
    pub errors_total: u64,
    pub errors_truncated: bool,
    pub errors: Vec<ErrorRecord>,
    pub throughput_min_mbps: f64,
    pub throughput_avg_mbps: f64,
    pub throughput_max_mbps: f64,
    pub samples: Vec<Sample>,
    pub memory_total_mib: u64,
    pub memory_available_mib: u64,
    pub memory_allocated_mib: u64,
}

impl RunReport {
    /// One-line summary used by the CLI, the CSV export and the history list.
    pub fn summary(&self) -> String {
        format!(
            "{} — {:.0}% coverage, {} errors, {:.1} MiB/s, {} threads, {}",
            self.outcome.label(),
            self.coverage_percent,
            self.errors_total,
            self.throughput_avg_mbps,
            self.workers,
            self.kernel.label()
        )
    }

    pub fn allocation_mib(&self) -> u64 {
        self.bytes_allocated >> 20
    }
}
