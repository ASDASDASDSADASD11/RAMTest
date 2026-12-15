//! Checkerboard: alternating 0x5555…/0xAAAA… words.
//!
//! Bit patterns with alternating data lines stress neighbouring cells and
//! expose coupling between a cell and its neighbour: a cell that cannot hold a
//! different value from the one next to it shows up here. Two phases flip the
//! whole pattern so every word is written both ways.

use super::{verify_range, Ctx};
use crate::region::Region;

/// 0101…0101 words.
pub(super) const A: u64 = 0x5555_5555_5555_5555;
/// 1010…1010 words.
pub(super) const B: u64 = 0xAAAA_AAAA_AAAA_AAAA;

pub(crate) fn run(mem: &mut Region, ctx: &mut Ctx<'_>) {
    for flip in [false, true] {
        fill(mem, ctx, flip);
        if !verify(mem, ctx, flip) {
            return;
        }
    }
}

#[inline]
pub(super) fn pattern(index: usize, flip: bool) -> u64 {
    let value = if index % 2 == 0 { A } else { B };
    if flip {
        !value
    } else {
        value
    }
}

pub(super) fn fill(mem: &mut Region, ctx: &mut Ctx<'_>, flip: bool) {
    let len = mem.words();
    let (access, kernel) = (ctx.access, ctx.kernel);
    mem.fill_with(0, len, |i| pattern(i, flip), access, kernel);
}

pub(super) fn verify(mem: &mut Region, ctx: &mut Ctx<'_>, flip: bool) -> bool {
    let len = mem.words();
    verify_range(mem, ctx, 0, len, &mut |i| pattern(i, flip))
}
