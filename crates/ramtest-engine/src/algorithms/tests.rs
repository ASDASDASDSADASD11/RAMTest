//! Unit tests for every verification pattern: each one must be silent on
//! healthy memory (no false positives) and must catch a single flipped bit
//! that is injected between the write and the read-back.

use super::*;
use crate::config::Algorithm;

const WORDS: usize = (64 * 1024) / 8;

const SEED: u64 = 0x0BAD_C0FF_EE00_1234;

#[derive(Clone, Copy)]
enum Phase {
    Full,
    Fill,
    Verify,
    Carry,
    VerifyCarry,
}

struct Bench {
    region: Region,
    map: CoverageMap,
    counters: Counters,
    faults: Vec<Fault>,
    gate: Gate,
}

impl Bench {
    fn new(words: usize) -> Self {
        let mut region = Region::allocate(words * 8).expect("test allocation");
        region.touch();
        Self {
            map: CoverageMap::new(region.words()),
            region,
            counters: Counters::new(),
            faults: Vec::new(),
            gate: Gate::new(false),
        }
    }

    fn drive(&mut self, algorithm: Algorithm, phase: Phase) {
        let Bench {
            region,
            map,
            counters,
            faults,
            gate,
        } = self;
        let mut sink = |fault: Fault| faults.push(fault);
        let mut ctx = Ctx::new(
            AccessMode::Normal,
            Kernel::Scalar,
            gate,
            map,
            &mut sink,
            counters,
            0,
            SEED,
            region.base_address(),
            1,
            0,
        );
        match (algorithm, phase) {
            (_, Phase::Full) => super::run(algorithm, region, &mut ctx),
            (Algorithm::Pseudorandom, Phase::Fill) => pseudorandom::fill(region, &mut ctx),
            (Algorithm::Pseudorandom, Phase::Verify) => pseudorandom::verify(region, &mut ctx),
            (Algorithm::MovingInversions, Phase::Fill) => moving_inversions::fill(region, &mut ctx),
            (Algorithm::MovingInversions, Phase::Verify) => {
                // The verification compares the inverted state.
                moving_inversions::invert(region, &mut ctx);
                moving_inversions::verify_inverted(region, &mut ctx);
            }
            (Algorithm::MovingInversions, Phase::Carry) => {
                moving_inversions::carry(region, &mut ctx);
            }
            (Algorithm::MovingInversions, Phase::VerifyCarry) => {
                moving_inversions::verify_carry(region, &mut ctx);
            }
            (Algorithm::WalkingOnes, Phase::Fill) => walking::fill(region, &mut ctx, 13, true),
            (Algorithm::WalkingOnes, Phase::Verify) => {
                walking::verify(region, &mut ctx, 13, true);
            }
            (Algorithm::WalkingZeros, Phase::Fill) => walking::fill(region, &mut ctx, 7, false),
            (Algorithm::WalkingZeros, Phase::Verify) => {
                walking::verify(region, &mut ctx, 7, false);
            }
            (Algorithm::Checkerboard, Phase::Fill) => checkerboard::fill(region, &mut ctx, false),
            (Algorithm::Checkerboard, Phase::Verify) => {
                checkerboard::verify(region, &mut ctx, false);
            }
            (Algorithm::AddressDependent, Phase::Fill) => address_dependent::fill(region, &mut ctx),
            (Algorithm::AddressDependent, Phase::Verify) => {
                address_dependent::verify(region, &mut ctx);
            }
            (Algorithm::BlockStride, Phase::Fill) => block_stride::fill(region, &mut ctx),
            (Algorithm::BlockStride, Phase::Verify) => {
                block_stride::verify(region, &mut ctx);
            }
            (Algorithm::Retention, Phase::Fill) => retention::fill(region, &mut ctx),
            (Algorithm::Retention, Phase::Verify) => {
                retention::verify(region, &mut ctx);
            }
            _ => panic!("no such phase for {algorithm:?}"),
        }
        ctx.flush();
    }

    fn corrupt(&mut self, index: usize) {
        let value = self.region.read(index, AccessMode::Normal);
        self.region.write(index, value ^ 1, AccessMode::Normal);
    }

    fn coverage(&self) -> f64 {
        self.map.fraction()
    }
}

#[test]
fn every_pattern_is_silent_on_healthy_memory() {
    for algorithm in Algorithm::ALL {
        let mut bench = Bench::new(WORDS);
        bench.drive(algorithm, Phase::Full);
        assert!(
            bench.faults.is_empty(),
            "{} reported false positives: {:?}",
            algorithm.id(),
            bench.faults
        );
        assert!(
            bench.coverage() > 0.99,
            "{} only verified {:.1}% of the region",
            algorithm.id(),
            bench.coverage() * 100.0
        );
    }
}

#[test]
fn writes_alone_earn_no_coverage() {
    let mut bench = Bench::new(WORDS);
    bench.drive(Algorithm::Pseudorandom, Phase::Fill);
    assert_eq!(bench.coverage(), 0.0);
}

#[test]
fn pseudorandom_detects_a_flipped_bit() {
    let target = WORDS / 2 + 3;
    let mut bench = Bench::new(WORDS);
    bench.drive(Algorithm::Pseudorandom, Phase::Fill);
    bench.corrupt(target);
    bench.drive(Algorithm::Pseudorandom, Phase::Verify);

    assert_eq!(bench.faults.len(), 1);
    assert_eq!(bench.faults[0].offset_words, target);
    assert_eq!(bench.faults[0].expected ^ bench.faults[0].actual, 1);
    assert_ne!(bench.faults[0].address, 0);
}

#[test]
fn checkerboard_detects_a_flipped_bit() {
    let target = 517;
    let mut bench = Bench::new(WORDS);
    bench.drive(Algorithm::Checkerboard, Phase::Fill);
    bench.corrupt(target);
    bench.drive(Algorithm::Checkerboard, Phase::Verify);
    assert_eq!(bench.faults.len(), 1);
    assert_eq!(bench.faults[0].offset_words, target);
}

#[test]
fn walking_ones_detects_a_flipped_bit() {
    let target = 99;
    let mut bench = Bench::new(WORDS);
    bench.drive(Algorithm::WalkingOnes, Phase::Fill);
    bench.corrupt(target);
    bench.drive(Algorithm::WalkingOnes, Phase::Verify);
    assert_eq!(bench.faults.len(), 1);
    assert_eq!(bench.faults[0].offset_words, target);
}

#[test]
fn walking_zeros_detects_a_flipped_bit() {
    let target = 1234;
    let mut bench = Bench::new(WORDS);
    bench.drive(Algorithm::WalkingZeros, Phase::Fill);
    bench.corrupt(target);
    bench.drive(Algorithm::WalkingZeros, Phase::Verify);
    assert_eq!(bench.faults.len(), 1);
    assert_eq!(bench.faults[0].offset_words, target);
}

#[test]
fn address_dependent_detects_a_flipped_bit() {
    let target = 2048;
    let mut bench = Bench::new(WORDS);
    bench.drive(Algorithm::AddressDependent, Phase::Fill);
    bench.corrupt(target);
    bench.drive(Algorithm::AddressDependent, Phase::Verify);
    assert_eq!(bench.faults.len(), 1);
    assert_eq!(bench.faults[0].offset_words, target);
}

#[test]
fn block_stride_detects_a_flipped_bit() {
    let target = 4096;
    let mut bench = Bench::new(WORDS);
    bench.drive(Algorithm::BlockStride, Phase::Fill);
    bench.corrupt(target);
    bench.drive(Algorithm::BlockStride, Phase::Verify);
    assert_eq!(bench.faults.len(), 1);
    assert_eq!(bench.faults[0].offset_words, target);
}

#[test]
fn retention_detects_a_flipped_bit() {
    let target = 4096 + 4096 + 17;
    let mut bench = Bench::new(WORDS);
    bench.drive(Algorithm::Retention, Phase::Fill);
    bench.corrupt(target);
    bench.drive(Algorithm::Retention, Phase::Verify);
    assert_eq!(bench.faults.len(), 1);
    assert_eq!(bench.faults[0].offset_words, target);
}

#[test]
fn moving_inversions_detects_a_flipped_bit() {
    let target = 3000;
    let mut bench = Bench::new(WORDS);
    bench.drive(Algorithm::MovingInversions, Phase::Fill);
    bench.drive(Algorithm::MovingInversions, Phase::Verify);
    assert!(bench.faults.is_empty());

    bench.corrupt(target);
    bench.faults.clear();

    // Compare the inverted state again, this time with the flipped bit.
    {
        let Bench {
            region,
            map,
            counters,
            faults,
            gate,
        } = &mut bench;
        let mut sink = |fault: Fault| faults.push(fault);
        let mut ctx = Ctx::new(
            AccessMode::Normal,
            Kernel::Scalar,
            gate,
            map,
            &mut sink,
            counters,
            0,
            SEED,
            region.base_address(),
            1,
            0,
        );
        moving_inversions::verify_inverted(region, &mut ctx);
        drop(ctx);
        drop(sink);
    }

    assert_eq!(bench.faults.len(), 1);
    assert_eq!(bench.faults[0].offset_words, target);
}

#[test]
fn moving_inversions_carry_chain_detects_a_flipped_bit() {
    let target = 77;
    let mut bench = Bench::new(WORDS);
    bench.drive(Algorithm::MovingInversions, Phase::Fill);
    bench.drive(Algorithm::MovingInversions, Phase::Verify);
    bench.drive(Algorithm::MovingInversions, Phase::Carry);
    assert!(bench.faults.is_empty());

    bench.corrupt(target);
    bench.faults.clear();
    bench.drive(Algorithm::MovingInversions, Phase::VerifyCarry);
    assert_eq!(bench.faults.len(), 1);
    assert_eq!(bench.faults[0].offset_words, target);
}

#[test]
fn patterns_are_pure_and_recomputable() {
    let seed = 0x1122_3344_5566_7788;
    assert_eq!(pseudorandom::pattern(seed, 9), pseudorandom::pattern(seed, 9));
    assert_ne!(pseudorandom::pattern(seed, 9), pseudorandom::pattern(seed, 10));
    assert_ne!(
        pseudorandom::pattern(seed, 9),
        pseudorandom::pattern(seed + 1, 9)
    );
    assert_eq!(checkerboard::pattern(0, false), checkerboard::A);
    assert_eq!(checkerboard::pattern(1, false), checkerboard::B);
    assert_eq!(checkerboard::pattern(0, true), !checkerboard::A);
    assert_eq!(walking::pattern(3, true), 1 << 3);
    assert_eq!(walking::pattern(3, false), !(1 << 3));
    assert_eq!(
        address_dependent::pattern(seed, 0x1000, 4),
        address_dependent::pattern(seed, 0x1000, 4)
    );
    assert_ne!(
        address_dependent::pattern(seed, 0x1000, 4),
        address_dependent::pattern(seed, 0x2000, 4)
    );
}

#[test]
fn gate_stops_a_pattern_midway() {
    let mut bench = Bench::new(WORDS);
    bench.gate.stop();
    bench.drive(Algorithm::Pseudorandom, Phase::Full);
    // Nothing was verified: the first page boundary returned immediately.
    assert_eq!(bench.coverage(), 0.0);
    assert!(bench.faults.is_empty());
}
