//! Moving inversions.
//!
//! Three phases, all of them data-dependent:
//!
//! 1. Fill with an address-seeded pattern.
//! 2. Invert every word *through memory*: read the word, invert it, write it
//!    back. A faulty read therefore corrupts the value that is written, and
//!    the verification compares against the pure inverted pattern — so a cell
//!    that reads wrong *and then* happens to read right is still caught.
//! 3. Add one to the whole region as a little-endian big integer, carrying
//!    across word boundaries, so a cell that cannot carry is caught.
//!
//! This is the classic moving-inversions strategy that catches faults that
//! plain write-then-read misses, because the written data depends on what was
//! read.

use super::{verify_range, Ctx};
use crate::region::{PAGE_WORDS, Region};
use crate::rng::mix;

const INVERT_SEED: u64 = 0x494E_5645_5254_0001;

pub(crate) fn run(mem: &mut Region, ctx: &mut Ctx<'_>) {
    fill(mem, ctx);
    if !invert(mem, ctx) {
        return;
    }
    if !verify_inverted(mem, ctx) {
        return;
    }
    if !carry(mem, ctx) {
        return;
    }
    verify_carry(mem, ctx);
}

/// The fill value of a word, before inversion.
#[inline]
pub(super) fn pattern(seed: u64, index: usize) -> u64 {
    mix(seed ^ INVERT_SEED, index as u64)
}

pub(super) fn fill(mem: &mut Region, ctx: &mut Ctx<'_>) {
    let len = mem.words();
    let seed = ctx.seed;
    let (access, kernel) = (ctx.access, ctx.kernel);
    mem.fill_with(0, len, |i| pattern(seed, i), access, kernel);
}

/// Read-invert-write every word through memory.
pub(super) fn invert(mem: &mut Region, ctx: &mut Ctx<'_>) -> bool {
    let len = mem.words();
    let access = ctx.access;
    let mut done = 0;
    while done < len {
        if ctx.tick() {
            return false;
        }
        let page = core::cmp::min(PAGE_WORDS, len - done);
        for index in done..(done + page) {
            let value = mem.read(index, access);
            mem.write(index, !value, access);
        }
        done += page;
    }
    true
}

/// Compare the inverted state with the pure inverted pattern.
pub(super) fn verify_inverted(mem: &mut Region, ctx: &mut Ctx<'_>) -> bool {
    let len = mem.words();
    let seed = ctx.seed;
    verify_range(mem, ctx, 0, len, &mut |i| !pattern(seed, i))
}

/// Add one to the whole region, carrying across words.
pub(super) fn carry(mem: &mut Region, ctx: &mut Ctx<'_>) -> bool {
    let len = mem.words();
    let access = ctx.access;
    let mut carry = 1u64;
    let mut done = 0;
    while done < len {
        if ctx.tick() {
            return false;
        }
        let page = core::cmp::min(PAGE_WORDS, len - done);
        for index in done..(done + page) {
            let previous = mem.read(index, access);
            let (value, overflow) = previous.overflowing_add(carry);
            mem.write(index, value, access);
            carry = u64::from(overflow);
        }
        done += page;
    }
    true
}

/// Compare with `!pattern + 1`, replaying the carry chain over the pure
/// pattern so no expected value depends on a value already read.
pub(super) fn verify_carry(mem: &mut Region, ctx: &mut Ctx<'_>) -> bool {
    let len = mem.words();
    let seed = ctx.seed;
    let access = ctx.access;
    let mut carry = 1u64;
    let mut done = 0;
    while done < len {
        if ctx.tick() {
            return false;
        }
        let page = core::cmp::min(PAGE_WORDS, len - done);
        for index in done..(done + page) {
            let previous = !pattern(seed, index);
            let expected = previous.wrapping_add(carry);
            carry = u64::from(expected < previous);
            let actual = mem.read(index, access);
            ctx.compare(index, expected, actual);
        }
        done += page;
    }
    true
}
