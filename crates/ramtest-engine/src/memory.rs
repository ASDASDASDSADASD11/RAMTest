//! Physical memory discovery and allocation planning.
//!
//! The engine never takes memory Windows asks for. Everything here leaves a
//! reserve behind (at least 512 MiB, and 1/8 of what is available), and an
//! explicit request larger than that safe ceiling is refused with the numbers
//! before a single page is claimed.

use serde::{Deserialize, Serialize};
use sysinfo::System;

use crate::config::{EngineConfig, MemorySpec, WorkerSpec, MAX_WORKERS, MIN_ALLOCATION_MIB};
use crate::error::EngineError;

/// Never leave less than this to Windows, whatever the percentage says.
pub const HEADROOM_BYTES: u64 = 512 << 20;

/// Never use more than this share of what the OS reports as available.
pub const MAX_USE_FRACTION: f64 = 0.85;

/// Never hand a worker less than this: a tiny buffer fits in cache and would
/// verify cache instead of RAM.
pub const MIN_WORKER_BYTES: u64 = 4 << 20;

const PAGE: u64 = 4096;

/// Memory as the operating system reports it right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

impl MemoryInfo {
    pub fn total_mib(&self) -> u64 {
        self.total_bytes >> 20
    }

    pub fn available_mib(&self) -> u64 {
        self.available_bytes >> 20
    }
}

/// Ask the OS. `available_memory` already accounts for what other processes
/// hold, so a test can start next to a full working set.
pub fn system_memory() -> MemoryInfo {
    let mut system = System::new();
    system.refresh_memory();
    let total = system.total_memory();
    let available = system.available_memory().min(total);
    MemoryInfo {
        total_bytes: total,
        available_bytes: available,
    }
}

/// The resolved allocation: how many bytes, and how they are split.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub bytes: u64,
    pub workers: usize,
    /// Bytes per worker, each a multiple of 4096.
    pub per_worker: Vec<u64>,
    /// Bytes left to Windows by this plan.
    pub reserve_bytes: u64,
    pub available_bytes: u64,
    pub total_bytes: u64,
    /// Set when the plan had to be reduced from what was asked.
    pub note: Option<String>,
}

/// How many workers to run for a worker specification.
pub fn worker_count(spec: &WorkerSpec, logical_cpus: usize) -> usize {
    let cpus = logical_cpus.max(1);
    match spec {
        WorkerSpec::Auto => cpus.min(MAX_WORKERS).max(1),
        WorkerSpec::Manual { threads } => (*threads).clamp(1, MAX_WORKERS),
    }
}

fn round_down_page(bytes: u64) -> u64 {
    bytes & !(PAGE - 1)
}

/// Turn a memory specification into a concrete, page-aligned split.
pub fn plan(config: &EngineConfig, info: MemoryInfo, logical_cpus: usize) -> Result<Plan, EngineError> {
    let available = info.available_bytes.max(PAGE);
    // Keep at least 1/8 of available, and never less than 512 MiB, for
    // Windows itself (kernel, cache, page file headroom).
    let reserve = core::cmp::max(
        HEADROOM_BYTES,
        ((available as f64) * (1.0 - MAX_USE_FRACTION)) as u64,
    )
    .min(available.saturating_sub(PAGE));
    // Safe ceiling: whatever is left after the reserve.
    let ceiling = round_down_page(available.saturating_sub(reserve));

    let mut note = None;

    let mut bytes = match &config.memory {
        MemorySpec::Auto => ((available as f64) * 0.55) as u64,
        MemorySpec::Megabytes { megabytes } => megabytes.saturating_mul(1 << 20),
        MemorySpec::Percent { percent } => {
            ((available as f64) * (percent / 100.0)) as u64
        }
    };

    if bytes > ceiling {
        let requested_mib = bytes >> 20;
        let is_explicit = matches!(config.memory, MemorySpec::Megabytes { .. });
        if is_explicit {
            return Err(EngineError::InsufficientMemory {
                requested_mib,
                available_mib: available >> 20,
                reserve_mib: reserve >> 20,
            });
        }
        bytes = ceiling;
        note = Some(format!(
            "reduced to {} MiB: Windows keeps {} MiB of the {} MiB available",
            bytes >> 20,
            reserve >> 20,
            available >> 20
        ));
    }

    let minimum = MIN_ALLOCATION_MIB << 20;
    if bytes < minimum {
        return Err(EngineError::InsufficientMemory {
            requested_mib: minimum >> 20,
            available_mib: available >> 20,
            reserve_mib: reserve >> 20,
        });
    }

    bytes = round_down_page(bytes);

    // Worker count, reduced until every worker still gets a meaningful share.
    let mut workers = worker_count(&config.workers, logical_cpus);
    while workers > 1 && bytes / (workers as u64) < MIN_WORKER_BYTES {
        workers -= 1;
    }

    let per = round_down_page(bytes / workers as u64);
    let mut per_worker = Vec::with_capacity(workers);
    let mut left = bytes;
    for index in 0..workers {
        let share = if index + 1 == workers {
            round_down_page(left)
        } else {
            per
        };
        per_worker.push(share);
        left = left.saturating_sub(share);
    }

    let allocated: u64 = per_worker.iter().sum();
    if per_worker.iter().any(|&shared| shared < MIN_WORKER_BYTES) && workers > 1 {
        // Fall back to a single worker rather than hand out cache-sized splits.
        per_worker = vec![round_down_page(bytes)];
        workers = 1;
        note = Some(String::from(
            "a single worker: the allocation is too small to split into meaningful shares",
        ));
    }

    Ok(Plan {
        bytes: allocated,
        workers: per_worker.len(),
        per_worker,
        reserve_bytes: reserve,
        available_bytes: available,
        total_bytes: info.total_bytes,
        note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MemorySpec;

    fn info(mib: u64) -> MemoryInfo {
        MemoryInfo {
            total_bytes: 16 << 30,
            available_bytes: mib << 20,
        }
    }

    #[test]
    fn auto_leaves_headroom_and_splits_evenly() {
        let mut config = EngineConfig::standard();
        config.workers = WorkerSpec::Manual { threads: 4 };
        let plan = plan(&config, info(8192), 16).unwrap();
        assert_eq!(plan.workers, 4);
        assert!(plan.bytes < 8192 << 20);
        assert_eq!(plan.per_worker.len(), 4);
        for share in &plan.per_worker {
            assert_eq!(share % 4096, 0);
        }
        assert_eq!(plan.per_worker.iter().sum::<u64>(), plan.bytes);
    }

    #[test]
    fn explicit_size_above_the_ceiling_is_refused() {
        let mut config = EngineConfig::standard();
        config.memory = MemorySpec::Megabytes { megabytes: 32_000 };
        let error = plan(&config, info(8192), 8).expect_err("must refuse");
        match error {
            EngineError::InsufficientMemory { .. } => {}
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn percentages_of_available_are_clamped() {
        let mut config = EngineConfig::standard();
        config.memory = MemorySpec::Percent { percent: 100.0 };
        let plan = plan(&config, info(8192), 8).unwrap();
        assert!(plan.note.is_some());
        assert!(plan.bytes + plan.reserve_bytes <= 8192 << 20);
    }

    #[test]
    fn small_allocations_are_split_safely() {
        let mut config = EngineConfig::standard();
        config.memory = MemorySpec::Megabytes { megabytes: 9 };
        config.workers = WorkerSpec::Manual { threads: 8 };
        let plan = plan(&config, info(4096), 8).unwrap();
        assert!(plan.workers < 8, "workers should be reduced");
        assert!(plan.per_worker.iter().all(|share| *share >= MIN_WORKER_BYTES));
        assert_eq!(plan.per_worker.iter().sum::<u64>(), plan.bytes);
    }

    #[test]
    fn auto_worker_count_is_capped() {
        assert_eq!(worker_count(&WorkerSpec::Auto, 256), MAX_WORKERS);
        assert_eq!(worker_count(&WorkerSpec::Auto, 0), 1);
        assert_eq!(worker_count(&WorkerSpec::Manual { threads: 3 }, 16), 3);
    }
}
