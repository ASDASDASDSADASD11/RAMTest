//! Engine failures. Every variant carries enough context for the UI to explain
//! what was refused, and none of them is a silent fallback.

use thiserror::Error;

/// Anything that can stop a test before it runs, or end it abnormally.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum EngineError {
    /// Configuration was rejected before any memory was touched.
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),

    /// The requested allocation is larger than what is safe to take.
    #[error(
        "cannot allocate {requested_mib} MiB: {available_mib} MiB available, {reserve_mib} MiB kept for Windows"
    )]
    InsufficientMemory {
        requested_mib: u64,
        available_mib: u64,
        reserve_mib: u64,
    },

    /// `alloc_zeroed` returned null (out of memory, fragmentation, or a
    /// commit limit such as a page file cap).
    #[error("the operating system refused a {requested_mib} MiB allocation (out of memory or commit limit)")]
    AllocationFailed { requested_mib: u64 },

    /// A worker could not place its buffer: the allocation succeeded but the
    /// first touch faulted in no pages, or the region was too small to split.
    #[error("worker {worker} could not claim its {mib} MiB share: {reason}")]
    WorkerSetup {
        worker: usize,
        mib: u64,
        reason: String,
    },

    /// An instruction set was requested that this CPU does not implement.
    #[error("this CPU does not support {0}; refusing to run instructions it cannot execute")]
    UnsupportedInstruction(&'static str),

    /// Cache-bypass was requested with `require` and is not available here.
    #[error("cache bypass is not available on this platform{0}")]
    CacheBypassUnavailable(&'static str),

    /// An OS call (affinity, priority, timing) failed.
    #[error("platform call failed: {0}")]
    Platform(String),

    /// A measurement run failed to produce a usable sample.
    #[error("benchmark could not complete: {0}")]
    Benchmark(String),
}
