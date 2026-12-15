//! Retention: write, hold, read back.
//!
//! DRAM cells need periodic refresh to keep their charge; a weak cell, a bad
//! row or a marginal refresh rate shows up as data that was written correctly
//! and read back wrong after a pause. The other workers keep hammering their
//! own regions while this one holds, so the pause is real thermal and refresh
//! pressure rather than an idle sleep.

use std::time::Duration;

use super::{verify_range, Ctx};
use crate::region::{Region, PAGE_WORDS};
use crate::rng::mix;

const RETENTION_SEED: u64 = 0x5245_5445_4E54_0001;

pub(crate) fn run(mem: &mut Region, ctx: &mut Ctx<'_>) {
    fill(mem, ctx);
    hold(ctx);
    if !refresh(mem, ctx) {
        return;
    }
    verify(mem, ctx);
}

#[inline]
pub(super) fn pattern(seed: u64, index: usize) -> u64 {
    mix(seed ^ RETENTION_SEED, index as u64)
}

pub(super) fn fill(mem: &mut Region, ctx: &mut Ctx<'_>) {
    let len = mem.words();
    let seed = ctx.seed;
    let (access, kernel) = (ctx.access, ctx.kernel);
    mem.fill_with(0, len, |i| pattern(seed, i), access, kernel);
}

/// Hold the data. The pause is skipped when configured at zero, which makes
/// the pattern a plain write/read-back pass.
fn hold(ctx: &Ctx<'_>) {
    if ctx.retention_hold_ms > 0 {
        std::thread::sleep(Duration::from_millis(ctx.retention_hold_ms));
    }
}

/// Read the whole region without comparing: other rows keep needing refresh
/// while this worker's rows simply have to keep their values.
pub(super) fn refresh(mem: &Region, ctx: &mut Ctx<'_>) -> bool {
    let len = mem.words();
    let access = ctx.access;
    let mut done = 0;
    while done < len {
        if ctx.tick() {
            return false;
        }
        let page = core::cmp::min(PAGE_WORDS, len - done);
        for index in done..(done + page) {
            // A volatile read is never removed by the optimiser, so this is
            // real traffic over the region while the values must hold.
            let _ = mem.read(index, access);
        }
        done += page;
    }
    true
}

pub(super) fn verify(mem: &mut Region, ctx: &mut Ctx<'_>) -> bool {
    let len = mem.words();
    let seed = ctx.seed;
    verify_range(mem, ctx, 0, len, &mut |i| pattern(seed, i))
}
