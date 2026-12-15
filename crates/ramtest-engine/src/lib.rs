//! The RAMTest engine: a real memory stress tester, with no UI and no Tauri
//! dependency, so every part of it can be unit tested on any platform.
//!
//! ```no_run
//! use ramtest_engine::{EngineConfig, EngineEvent, Test};
//! use std::sync::Arc;
//!
//! let config = EngineConfig::standard();
//! let test = Test::start(config, Arc::new(|event: EngineEvent| {
//!     if let EngineEvent::Progress(progress) = event {
//!         println!("{:.1}% verified", progress.coverage_percent);
//!     }
//! }))
//! .expect("start");
//!
//! std::thread::sleep(std::time::Duration::from_secs(5));
//! test.stop();
//! let report = test.join().expect("report");
//! println!("{}", report.summary());
//! ```
//!
//! What the engine guarantees:
//!
//! * every access is a volatile or vector memory operation over a real
//!   allocation, never a simulated loop;
//! * coverage is only earned by a page that was read back and compared;
//! * a stopped, interrupted or failed run is never reported as a pass;
//! * the scalar kernel always exists, and a wider kernel is only called after
//!   the CPU has reported that it implements it.

pub mod algorithms;
pub mod arch;
pub mod bench;
pub mod config;
pub mod control;
pub mod coverage;
pub mod error;
pub mod export;
pub mod history;
pub mod memory;
pub mod profiles;
pub mod region;
pub mod report;
pub mod rng;
pub mod runner;

pub use arch::CpuCapabilities;
pub use config::{
    Affinity, Algorithm, CacheMode, EngineConfig, InstructionSet, Kernel, MemorySpec, RngKind,
    StopConditions, WorkerSpec, MAX_WORKERS,
};
pub use coverage::{CoverageMap, CoverageSnapshot, CoverageSource, WorkerCoverage};
pub use error::EngineError;
pub use history::{History, RunSummary};
pub use memory::{MemoryInfo, Plan};
pub use profiles::Preset;
pub use region::Region;
pub use report::{
    Counters, ErrorRecord, Outcome, Progress, RunReport, RunState, Sample,
};
pub use runner::{EngineEvent, Emitter, Test, ThreadHook};

/// The engine version, shown in the About page.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
