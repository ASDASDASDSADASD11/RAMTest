//! Walking ones and walking zeros: one bit at a time, across 64 bit positions.
//!
//! Walking ones seeds the region with zero and sets exactly one data bit at a
//! time, so a bit that is stuck at one shows up in the seed and a bit that is
//! stuck at zero shows up in the pattern. Walking zeros is the complement.

use super::{verify_range, Ctx};
use crate::region::Region;

pub(crate) fn run(mem: &mut Region, ctx: &mut Ctx<'_>, ones: bool) {
    for bit in 0..64u32 {
        fill(mem, ctx, bit, ones);
        if !verify(mem, ctx, bit, ones) {
            return;
        }
    }
}

#[inline]
pub(super) fn pattern(bit: u32, ones: bool) -> u64 {
    let mask = 1u64 << bit;
    if ones {
        mask
    } else {
        !mask
    }
}

pub(super) fn fill(mem: &mut Region, ctx: &mut Ctx<'_>, bit: u32, ones: bool) {
    let len = mem.words();
    let (access, kernel) = (ctx.access, ctx.kernel);
    mem.fill_with(0, len, |_| pattern(bit, ones), access, kernel);
}

pub(super) fn verify(mem: &mut Region, ctx: &mut Ctx<'_>, bit: u32, ones: bool) -> bool {
    let len = mem.words();
    verify_range(mem, ctx, 0, len, &mut |_| pattern(bit, ones))
}
