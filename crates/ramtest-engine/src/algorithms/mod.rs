//! Verification patterns. Each one is a real read/write pass over the whole
//! allocation; the dispatcher runs them in the configured order.
//!
//! Every pattern stops at page boundaries when the gate says pause or stop,
//! and every verification marks the pages it compared, so coverage is counted
//! only for data that was actually read back and checked.

use crate::arch::AccessMode;
use crate::config::{Algorithm, Kernel};
use crate::control::Gate;
use crate::coverage::CoverageMap;
use crate::region::{Region, PAGE_WORDS};
use crate::report::Counters;

mod address_dependent;
mod block_stride;
mod checkerboard;
mod moving_inversions;
mod pseudorandom;
mod retention;
mod walking;

#[cfg(test)]
mod tests;

/// A mismatch found while verifying.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fault {
    /// Word index inside the worker's region.
    pub offset_words: usize,
    /// Address of the word, when the platform exposes it.
    pub address: u64,
    pub expected: u64,
    pub actual: u64,
}

/// Receives faults as they are found. The runner turns them into records and
/// events; the tests collect them in a vector.
pub trait FaultSink {
    fn fault(&mut self, fault: Fault);
}

impl<F> FaultSink for F
where
    F: FnMut(Fault),
{
    fn fault(&mut self, fault: Fault) {
        self(fault);
    }
}

/// Per-worker state handed to every pattern.
pub struct Ctx<'a> {
    pub access: AccessMode,
    pub kernel: Kernel,
    pub gate: &'a Gate,
    pub map: &'a CoverageMap,
    pub sink: &'a mut dyn FaultSink,
    pub counters: &'a Counters,
    pub algorithm: Algorithm,
    pub worker: usize,
    pub seed: u64,
    pub iterations: u32,
    pub retention_hold_ms: u64,
    pub base_address: u64,
    /// Faults this worker saw in the current pattern.
    pub faults: u64,
    pending_bytes: u64,
    published_pages: usize,
}

impl<'a> Ctx<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        access: AccessMode,
        kernel: Kernel,
        gate: &'a Gate,
        map: &'a CoverageMap,
        sink: &'a mut dyn FaultSink,
        counters: &'a Counters,
        worker: usize,
        seed: u64,
        base_address: u64,
        iterations: u32,
        retention_hold_ms: u64,
    ) -> Self {
        // Pages already verified by earlier patterns were published then;
        // start from the map's current count so a page is counted once, not
        // once per pattern.
        let published_pages = map.verified_pages();
        Self {
            access,
            kernel,
            gate,
            map,
            sink,
            counters,
            algorithm: Algorithm::Pseudorandom,
            worker,
            seed,
            iterations,
            retention_hold_ms,
            base_address,
            faults: 0,
            pending_bytes: 0,
            published_pages,
        }
    }

    /// Compare one word: marks coverage, counts the verified byte and reports
    /// a mismatch. Returns true when the word differs.
    #[inline]
    pub(crate) fn compare(&mut self, offset: usize, expected: u64, actual: u64) -> bool {
        self.map.mark(offset);
        self.pending_bytes += 8;
        if self.pending_bytes >= (1 << 16) {
            self.flush();
        }
        if expected == actual {
            return false;
        }
        self.map.mark_error(offset);
        self.faults += 1;
        let fault = Fault {
            offset_words: offset,
            address: self.base_address.wrapping_add((offset as u64) * 8),
            expected,
            actual,
        };
        self.sink.fault(fault);
        true
    }

    /// Record a mismatch and mark the page it sits in.
    #[inline]
    pub(crate) fn report(&mut self, offset: usize, expected: u64, actual: u64) {
        self.map.mark(offset);
        self.map.mark_error(offset);
        self.faults += 1;
        let fault = Fault {
            offset_words: offset,
            address: self.base_address.wrapping_add((offset as u64) * 8),
            expected,
            actual,
        };
        self.sink.fault(fault);
    }

    /// Count words that were read back and compared.
    #[inline]
    pub(crate) fn mark_verified(&mut self, offset: usize, words: usize) {
        self.map.mark(offset);
        self.pending_bytes += (words as u64) * 8;
        if self.pending_bytes >= (1 << 16) {
            self.flush();
        }
    }

    /// Publish the bytes and pages verified so far, so the dashboard's
    /// throughput and coverage are never far behind the workers.
    pub(crate) fn flush(&mut self) {
        if self.pending_bytes > 0 {
            self.counters.add_bytes(self.pending_bytes);
            self.pending_bytes = 0;
        }
        let verified = self.map.verified_pages();
        if verified > self.published_pages {
            self.counters
                .add_pages((verified - self.published_pages) as u64);
            self.published_pages = verified;
        }
    }

    /// Pause/stop check, run at page boundaries so a pattern stops promptly.
    #[inline]
    pub(crate) fn tick(&mut self) -> bool {
        self.flush();
        self.gate.checkpoint()
    }

    pub fn faults(&self) -> u64 {
        self.faults
    }
}

impl Drop for Ctx<'_> {
    fn drop(&mut self) {
        self.flush();
    }
}

/// Run one pattern over one worker's region.
pub fn run(algorithm: Algorithm, mem: &mut Region, ctx: &mut Ctx<'_>) {
    ctx.algorithm = algorithm;
    ctx.faults = 0;
    match algorithm {
        Algorithm::Pseudorandom => pseudorandom::run(mem, ctx),
        Algorithm::MovingInversions => moving_inversions::run(mem, ctx),
        Algorithm::WalkingOnes => walking::run(mem, ctx, true),
        Algorithm::WalkingZeros => walking::run(mem, ctx, false),
        Algorithm::Checkerboard => checkerboard::run(mem, ctx),
        Algorithm::AddressDependent => address_dependent::run(mem, ctx),
        Algorithm::BlockStride => block_stride::run(mem, ctx),
        Algorithm::Retention => retention::run(mem, ctx),
    }
    ctx.flush();
}

/// Verify `len` words from `start`, generating expected values by absolute
/// index. Reads go through the vector kernel; the first mismatch of a page is
/// reported, and the page is marked as verified.
///
/// Returns false when the pattern had to stop (pause/stop request).
pub(crate) fn verify_range<G>(
    mem: &Region,
    ctx: &mut Ctx<'_>,
    start: usize,
    len: usize,
    generate: &mut G,
) -> bool
where
    G: FnMut(usize) -> u64,
{
    let access = ctx.access;
    let kernel = ctx.kernel;
    let mut done = 0;
    while done < len {
        if ctx.tick() {
            return false;
        }
        let page = core::cmp::min(PAGE_WORDS, len - done);
        let base = start + done;
        if let Some(mismatch) = mem.verify_with(base, page, |i| generate(i), access, kernel) {
            let expected = generate(mismatch);
            let actual = mem.read(mismatch, access);
            ctx.report(mismatch, expected, actual);
        }
        ctx.mark_verified(base, page);
        done += page;
    }
    true
}
