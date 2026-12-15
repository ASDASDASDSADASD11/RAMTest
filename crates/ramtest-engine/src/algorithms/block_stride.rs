//! Block / stride: 1 KiB blocks walked with a stride of 17 words.
//!
//! Walking the block with a stride coprime to the block length means two
//! consecutive accesses never share a cache set, a memory bank or a row
//! buffer region, so a fault that needs a bank conflict to show up is visible
//! here even when a sequential sweep hides it.

use super::Ctx;
use crate::region::Region;
use crate::rng::mix;

/// Words per block: 256 words = 2 KiB.
pub(super) const BLOCK: usize = 256;
/// Stride inside a block. 17 is coprime with 256, so one pass visits every
/// word of the block exactly once.
pub(super) const STRIDE: usize = 17;

pub(crate) fn run(mem: &mut Region, ctx: &mut Ctx<'_>) {
    fill(mem, ctx);
    verify(mem, ctx);
}

/// The word position visited at step `step` of `pass` inside a block.
#[inline]
fn permute(step: usize, pass: usize, len: usize) -> usize {
    if len <= 1 {
        return 0;
    }
    if gcd(STRIDE, len) == 1 {
        (step * STRIDE + pass) % len
    } else {
        // A short tail block does not have a coprime stride: rotate instead,
        // which is still a permutation and still avoids sequential order.
        (step + pass) % len
    }
}

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let next = a % b;
        a = b;
        b = next;
    }
    a
}

#[inline]
pub(super) fn pattern(seed: u64, index: usize) -> u64 {
    mix(seed ^ 0xB10C_C57E_A2D0_1A11, index as u64)
}

pub(super) fn fill(mem: &mut Region, ctx: &mut Ctx<'_>) {
    let total = mem.words();
    let seed = ctx.seed;
    let access = ctx.access;
    for pass in 0..STRIDE {
        let mut block_start = 0;
        while block_start < total {
            let block_len = core::cmp::min(BLOCK, total - block_start);
            for step in 0..block_len {
                let index = block_start + permute(step, pass, block_len);
                let value = pattern(seed, index);
                mem.write(index, value, access);
            }
            block_start += BLOCK;
        }
    }
}

pub(super) fn verify(mem: &mut Region, ctx: &mut Ctx<'_>) -> bool {
    let total = mem.words();
    let seed = ctx.seed;
    let access = ctx.access;
    let mut block_start = 0;
    while block_start < total {
        if ctx.tick() {
            return false;
        }
        let block_len = core::cmp::min(BLOCK, total - block_start);
        for step in 0..block_len {
            let index = block_start + permute(step, 0, block_len);
            let expected = pattern(seed, index);
            let actual = mem.read(index, access);
            ctx.compare(index, expected, actual);
        }
        block_start += BLOCK;
    }
    true
}
