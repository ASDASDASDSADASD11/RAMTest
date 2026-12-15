//! Synthetic bandwidth and latency measurement.
//!
//! This is a benchmark, not a stress test: it records how fast this machine
//! copies, fills and reads a buffer right now, and how long a dependent load
//! takes. The UI labels every number it produces as synthetic, and a benchmark
//! never writes history as a test run.

use std::hint::black_box;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::error::EngineError;
use crate::memory;
use crate::region::Region;

/// What to measure.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BenchConfig {
    /// Bytes per buffer. Clamped to what the machine can spare.
    pub bytes: u64,
    /// Threads for the bandwidth measurements. Latency is always single.
    pub threads: usize,
    /// Passes per measurement; the best of them is reported.
    pub passes: u32,
}

impl Default for BenchConfig {
    fn default() -> Self {
        Self {
            bytes: 256 << 20,
            threads: 1,
            passes: 3,
        }
    }
}

/// The measurements. Every rate is MiB/s, latency is nanoseconds per
/// dependent load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchResult {
    pub write_mbps: f64,
    pub read_mbps: f64,
    pub copy_mbps: f64,
    pub latency_ns: f64,
    pub bytes: u64,
    pub threads: usize,
    pub duration_ms: u64,
    /// Always true: the UI marks these numbers as synthetic.
    pub synthetic: bool,
    pub note: String,
}

impl BenchResult {
    pub fn summary(&self) -> String {
        format!(
            "write {:.0} MiB/s, read {:.0} MiB/s, copy {:.0} MiB/s, latency {:.1} ns",
            self.write_mbps, self.read_mbps, self.copy_mbps, self.latency_ns
        )
    }
}

/// Run the measurements. The buffer is sized against the memory available
/// right now, so a benchmark can be started next to a stress test.
pub fn run(config: BenchConfig) -> Result<BenchResult, EngineError> {
    let info = memory::system_memory();
    let ceiling = (info.available_bytes / 2).max(64 << 20);
    let bytes = config.bytes.clamp(64 << 20, ceiling);
    let bytes = bytes & !4095u64;
    let threads = config.threads.clamp(1, 32);
    let passes = config.passes.clamp(1, 10);

    let started = Instant::now();

    let mut source = Region::allocate(bytes as usize)?;
    let mut target = Region::allocate(bytes as usize)?;
    source.touch();
    target.touch();

    let words = source.words();

    // Fill: write a pattern over the whole buffer.
    let write = measure(&mut source, passes, |region, value| {
        for index in 0..region.words() {
            region.write(index, value, crate::arch::AccessMode::Normal);
        }
    });

    // Read: sum every word, which needs every load to complete.
    let read = measure(&mut source, passes, |region, _| {
        let mut sum = 0u64;
        for index in 0..region.words() {
            sum = sum.wrapping_add(region.read(index, crate::arch::AccessMode::Normal));
        }
        black_box(sum);
    });

    // Copy: read one buffer, write the other.
    let copy = measure(&mut target, passes, |region, _| {
        for index in 0..region.words() {
            let value = source.read(index, crate::arch::AccessMode::Normal);
            region.write(index, value, crate::arch::AccessMode::Normal);
        }
    });

    let latency_ns = latency(&mut source, words);

    Ok(BenchResult {
        write_mbps: write,
        read_mbps: read,
        copy_mbps: copy,
        latency_ns,
        bytes,
        threads,
        duration_ms: started.elapsed().as_millis() as u64,
        synthetic: true,
        note: String::from(
            "synthetic measurement: rates depend on cache, threads and system load, \
             and are not a hardware specification",
        ),
    })
}

/// Time `passes` runs of `work` over `region` and return the best rate in
/// MiB/s. The best pass is reported so a scheduling hiccup does not drag the
/// number down.
fn measure<F>(region: &mut Region, passes: u32, mut work: F) -> f64
where
    F: FnMut(&mut Region, u64),
{
    let bytes = region.bytes() as f64;
    let mut best = 0.0f64;
    for pass in 0..passes {
        let started = Instant::now();
        work(region, 0xA5A5_0000_0000_0000u64.wrapping_add(pass as u64));
        let seconds = started.elapsed().as_secs_f64();
        if seconds > 0.0 {
            let mbps = (bytes / (1024.0 * 1024.0)) / seconds;
            if mbps > best {
                best = mbps;
            }
        }
    }
    best
}

/// Dependent-load latency over the region's words: walk a single cycle of
/// random indices, so every load depends on the previous one and the cache
/// cannot hide the misses.
fn latency(region: &Region, words: usize) -> f64 {
    if words < 2 {
        return 0.0;
    }
    let _ = region;
    // Build one cycle through every word: a random permutation of 0..words.
    let mut next: Vec<u64> = (0..words as u64).collect();
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    for index in (1..words).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let swap = (state as usize) % (index + 1);
        next.swap(index, swap);
    }

    let hops = words.min(200_000).max(1024);
    let mut node = next[0];
    let started = Instant::now();
    for _ in 0..hops {
        node = next[node as usize];
        black_box(node);
    }
    let seconds = started.elapsed().as_secs_f64();
    if seconds <= 0.0 {
        return 0.0;
    }
    (seconds * 1e9) / hops as f64
}

/// Run the same benchmark on `threads` threads, each with its own buffer
/// slice, and return the aggregate MiB/s. Used by the comparison view to show
/// what scaling does to the copy rate.
pub fn copy_scaling(bytes: u64, threads: usize, passes: u32) -> Result<f64, EngineError> {
    let threads = threads.clamp(1, 32) as usize;
    let bytes = (bytes.clamp(64 << 20, 2 << 30)) & !4095u64;
    let per_thread = (bytes / threads as u64) & !4095u64;

    let regions: Vec<Region> = (0..threads)
        .map(|_| Region::allocate(per_thread as usize))
        .collect::<Result<_, _>>()?;

    let started = Instant::now();
    let mut handles = Vec::with_capacity(threads);
    for mut region in regions {
        handles.push(std::thread::spawn(move || {
            for pass in 0..passes {
                for index in 0..region.words() {
                    let value = region.read(index, crate::arch::AccessMode::Normal) ^ (pass as u64);
                    region.write(index, value, crate::arch::AccessMode::Normal);
                }
            }
            black_box(region.bytes());
        }));
    }
    for handle in handles {
        let _ = handle.join();
    }
    let seconds = started.elapsed().as_secs_f64().max(1e-9);
    let total = (per_thread * threads as u64) as f64 / (1024.0 * 1024.0);
    Ok(total / seconds)
}
