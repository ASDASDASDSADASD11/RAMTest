//! Address-dependent pattern: each word holds a hash of its own address.
//!
//! Two failures show up here that random data misses: a word delivered to the
//! wrong address (a broken address line aliasing two cells), and data that
//! follows the bus while the address changes.

use super::{verify_range, Ctx};
use crate::region::Region;
use crate::rng::mix;

pub(crate) fn run(mem: &mut Region, ctx: &mut Ctx<'_>) {
    fill(mem, ctx);
    verify(mem, ctx);
}

#[inline]
pub(super) fn pattern(seed: u64, base_address: u64, index: usize) -> u64 {
    let address = base_address.wrapping_add((index as u64) * 8);
    mix(seed ^ address, index as u64)
}

pub(super) fn fill(mem: &mut Region, ctx: &mut Ctx<'_>) {
    let len = mem.words();
    let seed = ctx.seed;
    let base = ctx.base_address;
    let (access, kernel) = (ctx.access, ctx.kernel);
    mem.fill_with(0, len, |i| pattern(seed, base, i), access, kernel);
}

pub(super) fn verify(mem: &mut Region, ctx: &mut Ctx<'_>) {
    let len = mem.words();
    let seed = ctx.seed;
    let base = ctx.base_address;
    verify_range(mem, ctx, 0, len, &mut |i| pattern(seed, base, i));
}
