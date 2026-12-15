//! Test configuration: memory, threads, affinity, instruction set, patterns.
//!
//! Everything here is plain data, serialisable over IPC and persisted in the
//! history database, so a run can be replayed exactly.

use serde::{Deserialize, Serialize};

use crate::error::EngineError;

pub const MIN_WORKERS: usize = 1;
pub const MAX_WORKERS: usize = 64;
pub const MIN_ITERATIONS: u32 = 1;
pub const MAX_ITERATIONS: u32 = 1024;
pub const MIN_ALLOCATION_MIB: u64 = 16;

/// Verification pattern. Each variant is a full pass over the allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Algorithm {
    /// Write pseudo-random data, then read it back and compare.
    #[default]
    Pseudorandom,
    /// Fill, then invert in place through the memory itself and compare with
    /// the expected inversion. A faulty read corrupts the write, so the fault is
    /// caught even when the cell happens to read as expected afterwards.
    MovingInversions,
    /// Seed with zeros, then walk a single set bit across every bit position.
    WalkingOnes,
    /// Seed with ones, then walk a single clear bit across every bit position.
    WalkingZeros,
    /// Alternating 0x55…/0xAA… cells, phase shifted per word index.
    Checkerboard,
    /// Values derived from the physical address of each word, so aliasing and
    /// address-bit faults show up.
    AddressDependent,
    /// Cover the region in blocks traversed with a stride coprime to the block
    /// length, so each access crosses a new cache set and bank.
    BlockStride,
    /// Write, pause, and read back after other traffic, to expose cells that
    /// hold a value only briefly (refresh / retention sensitivity).
    Retention,
}

impl Algorithm {
    pub const ALL: [Algorithm; 8] = [
        Algorithm::Pseudorandom,
        Algorithm::MovingInversions,
        Algorithm::WalkingOnes,
        Algorithm::WalkingZeros,
        Algorithm::Checkerboard,
        Algorithm::AddressDependent,
        Algorithm::BlockStride,
        Algorithm::Retention,
    ];

    /// Stable identifier used in JSON, CSV, the CLI and the database.
    pub fn id(self) -> &'static str {
        match self {
            Algorithm::Pseudorandom => "pseudorandom",
            Algorithm::MovingInversions => "moving_inversions",
            Algorithm::WalkingOnes => "walking_ones",
            Algorithm::WalkingZeros => "walking_zeros",
            Algorithm::Checkerboard => "checkerboard",
            Algorithm::AddressDependent => "address_dependent",
            Algorithm::BlockStride => "block_stride",
            Algorithm::Retention => "retention",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Algorithm::Pseudorandom => "Pseudorandom",
            Algorithm::MovingInversions => "Moving inversions",
            Algorithm::WalkingOnes => "Walking ones",
            Algorithm::WalkingZeros => "Walking zeros",
            Algorithm::Checkerboard => "Checkerboard",
            Algorithm::AddressDependent => "Address dependent",
            Algorithm::BlockStride => "Block / stride",
            Algorithm::Retention => "Retention",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Algorithm::Pseudorandom => "Writes pseudo-random 64-bit words, then reads them back and compares.",
            Algorithm::MovingInversions => {
                "Fills, inverts each word through memory (read, invert, write), then verifies the inversion \
                 with a carry-propagating increment sweep. Data-dependent writes expose faulty reads."
            }
            Algorithm::WalkingOnes => {
                "Seeds with zero, then writes a single set bit at every one of the 64 bit positions and \
                 verifies it — 64 full passes."
            }
            Algorithm::WalkingZeros => {
                "Seeds with ones, then writes a single clear bit at every one of the 64 bit positions and \
                 verifies it — 64 full passes."
            }
            Algorithm::Checkerboard => {
                "Alternating 0x5555…/0xAAAA… words, flipped on odd word indices, then mirrored in a reverse \
                 sweep so both directions of every data line are exercised."
            }
            Algorithm::AddressDependent => {
                "Every word holds a hash of its own physical address, so a word delivered to the wrong address, \
                 or an address line fault, always mismatches."
            }
            Algorithm::BlockStride => {
                "Blocks of 256 words are walked with a stride of 17 (coprime), so consecutive accesses never \
                 land in the same cache set or bank."
            }
            Algorithm::Retention => {
                "Writes a pattern, holds it while the CPU works elsewhere, then reads it back to expose cells \
                 that cannot hold their charge."
            }
        }
    }
}

/// How much memory the test owns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum MemorySpec {
    /// Leave a generous headroom for Windows and pick a safe fraction.
    #[default]
    Auto,
    /// An explicit size in mebibytes.
    Megabytes { megabytes: u64 },
    /// A percentage of the memory the OS reports as available right now.
    Percent { percent: f64 },
}

/// How many worker threads run the patterns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum WorkerSpec {
    /// One worker per logical processor, capped at [`MAX_WORKERS`].
    #[default]
    Auto,
    /// A fixed thread count.
    Manual { threads: usize },
}

/// CPU affinity for the worker threads (Windows `SetThreadGroupAffinity`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Affinity {
    /// Let the scheduler place workers anywhere.
    #[default]
    All,
    /// A processor bitmask for the first 64 logical processors.
    Mask { mask: u64 },
    /// Pin worker `i` to logical processor `i` (round-robin when there are
    /// more workers than processors).
    OneToOne,
}

/// Requested instruction set. Resolved at runtime against CPUID; the engine
/// never executes an instruction the CPU does not implement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum InstructionSet {
    /// The widest kernel this CPU supports.
    #[default]
    Auto,
    /// Plain 64-bit scalar loop, portable everywhere.
    Scalar,
    Sse2,
    Avx,
    Avx2,
    Avx512,
}

impl InstructionSet {
    pub fn id(self) -> &'static str {
        match self {
            InstructionSet::Auto => "auto",
            InstructionSet::Scalar => "scalar",
            InstructionSet::Sse2 => "sse2",
            InstructionSet::Avx => "avx",
            InstructionSet::Avx2 => "avx2",
            InstructionSet::Avx512 => "avx512",
        }
    }
}

/// The integer kernel actually used once the request met the CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Kernel {
    #[default]
    Scalar,
    Sse2,
    Avx2,
    Avx512,
}

impl Kernel {
    /// Stable identifier used in the database and in exports.
    pub fn id(self) -> &'static str {
        match self {
            Kernel::Scalar => "scalar",
            Kernel::Sse2 => "sse2",
            Kernel::Avx2 => "avx2",
            Kernel::Avx512 => "avx512",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kernel::Scalar => "scalar",
            Kernel::Sse2 => "SSE2 (128-bit)",
            Kernel::Avx2 => "AVX2 (256-bit)",
            Kernel::Avx512 => "AVX-512 (512-bit)",
        }
    }
}

/// Cache handling. Bypass uses non-temporal stores plus CLFLUSH evictions so
/// data is exercised from DRAM rather than from cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum CacheMode {
    /// Normal cached loads and stores.
    #[default]
    Normal,
    /// Non-temporal stores and flushed reads. Best effort: the CPU or a
    /// hypervisor may still retain lines, so it cannot be guaranteed.
    Bypass { require: bool },
}

/// Where the random data comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RngKind {
    /// Seed from the OS entropy source.
    System,
    /// ChaCha8 seeded from the OS, fast but with a reproducible base.
    #[default]
    Fast,
    /// ChaCha8 seeded from the configured seed: identical runs.
    Seeded,
}

/// Conditions that end a run before its iterations are done.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StopConditions {
    /// End the run at the first error. Off means keep counting.
    pub stop_on_error: bool,
    /// End after this many seconds, if set.
    pub max_duration_secs: Option<f64>,
    /// End once this percentage of the allocation has been verified, if set.
    pub target_coverage: Option<f64>,
}

impl Default for StopConditions {
    fn default() -> Self {
        Self {
            stop_on_error: true,
            max_duration_secs: None,
            target_coverage: None,
        }
    }
}

/// A complete, serialisable test description.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineConfig {
    pub memory: MemorySpec,
    pub workers: WorkerSpec,
    pub affinity: Affinity,
    pub instruction_set: InstructionSet,
    pub cache_mode: CacheMode,
    pub sequence: Vec<Algorithm>,
    /// How many times the whole sequence is repeated.
    pub iterations: u32,
    pub rng: RngKind,
    pub seed: u64,
    pub stop: StopConditions,
    /// How long the retention pattern holds its data, in milliseconds.
    pub retention_hold_ms: u64,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self::standard()
    }
}

impl EngineConfig {
    /// The profile the app starts a test with when nothing was configured:
    /// automatic memory and threads, one full sequence, stop on first error.
    pub fn standard() -> Self {
        Self {
            memory: MemorySpec::Auto,
            workers: WorkerSpec::Auto,
            affinity: Affinity::All,
            instruction_set: InstructionSet::Auto,
            cache_mode: CacheMode::Normal,
            sequence: vec![
                Algorithm::Pseudorandom,
                Algorithm::MovingInversions,
                Algorithm::WalkingOnes,
                Algorithm::WalkingZeros,
                Algorithm::Checkerboard,
                Algorithm::AddressDependent,
                Algorithm::BlockStride,
            ],
            iterations: 1,
            rng: RngKind::Fast,
            seed: 0x1A2B_3C4D_5E6F_7081,
            stop: StopConditions::default(),
            retention_hold_ms: 50,
        }
    }

    /// Reject anything that would produce a meaningless or unsafe run.
    pub fn validate(&self) -> Result<(), EngineError> {
        match &self.memory {
            MemorySpec::Megabytes { megabytes } => {
                if *megabytes < MIN_ALLOCATION_MIB {
                    return Err(EngineError::InvalidConfig(format!(
                        "an allocation of {megabytes} MiB is below the {MIN_ALLOCATION_MIB} MiB minimum"
                    )));
                }
            }
            MemorySpec::Percent { percent } => {
                if !(*percent > 0.0 && *percent <= 100.0) {
                    return Err(EngineError::InvalidConfig(
                        "memory percentage must be greater than 0 and at most 100".into(),
                    ));
                }
            }
            MemorySpec::Auto => {}
        }

        match &self.workers {
            WorkerSpec::Manual { threads } => {
                if *threads < MIN_WORKERS || *threads > MAX_WORKERS {
                    return Err(EngineError::InvalidConfig(format!(
                        "worker count {threads} is outside {MIN_WORKERS}-{MAX_WORKERS}"
                    )));
                }
            }
            WorkerSpec::Auto => {}
        }

        if self.iterations < MIN_ITERATIONS || self.iterations > MAX_ITERATIONS {
            return Err(EngineError::InvalidConfig(format!(
                "iteration count {} is outside {MIN_ITERATIONS}-{MAX_ITERATIONS}",
                self.iterations
            )));
        }

        if self.sequence.is_empty() {
            return Err(EngineError::InvalidConfig(
                "the pattern sequence is empty; a run must verify something".into(),
            ));
        }

        if self.sequence.len() > 64 {
            return Err(EngineError::InvalidConfig(
                "the pattern sequence holds more than 64 entries".into(),
            ));
        }

        if let Some(secs) = self.stop.max_duration_secs {
            if !(secs.is_finite() && secs > 0.0) {
                return Err(EngineError::InvalidConfig(
                    "the duration limit must be a positive number of seconds".into(),
                ));
            }
        }

        if let Some(cov) = self.stop.target_coverage {
            if !(cov > 0.0 && cov <= 100.0) {
                return Err(EngineError::InvalidConfig(
                    "the coverage target must be greater than 0 and at most 100 percent".into(),
                ));
            }
        }

        if self.retention_hold_ms > 10_000 {
            return Err(EngineError::InvalidConfig(
                "the retention hold cannot exceed 10 seconds".into(),
            ));
        }

        Ok(())
    }

    /// Human-readable size of the requested allocation, for logs and CLI output.
    pub fn describe(&self) -> String {
        let memory = match &self.memory {
            MemorySpec::Auto => "auto".to_string(),
            MemorySpec::Megabytes { megabytes } => format!("{megabytes} MiB"),
            MemorySpec::Percent { percent } => format!("{percent:.0}% of available"),
        };
        let workers = match &self.workers {
            WorkerSpec::Auto => "auto".to_string(),
            WorkerSpec::Manual { threads } => format!("{threads} threads"),
        };
        format!(
            "{memory}, {workers}, {}, {} passes, seed {:#018x}",
            self.instruction_set_label(),
            self.iterations * self.sequence.len().max(1) as u32,
            self.seed
        )
    }

    pub fn instruction_set_label(&self) -> &'static str {
        match self.instruction_set {
            InstructionSet::Auto => "auto ISA",
            InstructionSet::Scalar => "scalar",
            InstructionSet::Sse2 => "SSE2",
            InstructionSet::Avx => "AVX",
            InstructionSet::Avx2 => "AVX2",
            InstructionSet::Avx512 => "AVX-512",
        }
    }
}
