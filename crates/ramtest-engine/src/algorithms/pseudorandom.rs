//! Pseudo-random pattern: write random data, read it back, compare.

use super::{verify_range, Ctx};
use crate::region::Region;
use crate::rng::mix;

pub(crate) fn run(mem: &mut Region, ctx: &mut Ctx<'_>) {
    fill(mem, ctx);
    verify(mem, ctx);
}

/// The value a word at `index` holds for this pattern. Pure: recomputable at
/// any index, so the verification never depends on the order of writes.
#[inline]
pub(super) fn pattern(seed: u64, index: usize) -> u64 {
    mix(seed, index as u64)
}

pub(super) fn fill(mem: &mut Region, ctx: &mut Ctx<'_>) {
    let len = mem.words();
    let seed = ctx.seed;
    let (access, kernel) = (ctx.access, ctx.kernel);
    mem.fill_with(0, len, |i| pattern(seed, i), access, kernel);
}

pub(super) fn verify(mem: &mut Region, ctx: &mut Ctx<'_>) {
    let len = mem.words();
    let seed = ctx.seed;
    verify_range(mem, ctx, 0, len, &mut |i| pattern(seed, i));
}
