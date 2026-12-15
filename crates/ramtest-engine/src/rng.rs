//! Random data.
//!
//! A word's value is a keyed mixed hash of its index (`mix`), not the next
//! item of a stream. That makes every pattern index-addressable: the value a
//! word must hold can be recomputed whenever the verification reaches it, in
//! any order, without replaying the generator — which is what lets a strided
//! or carry-driven pattern be verified at all.
//!
//! The base key comes from the configured RNG: seeded (reproducible), fast
//! (ChaCha8 seeded from the configuration), or system (OS entropy).

use rand::rngs::OsRng;
use rand::{RngCore, SeedableRng};
use rand_chacha::ChaCha8Rng;

use crate::config::RngKind;

/// Mix a seed and an index into a well-distributed 64-bit word.
///
/// Inlined SplitMix64 finaliser: cheap (a few cycles per word), so it does
/// not distort throughput, and it never repeats over a region: distinct
/// indices give distinct values with overwhelming probability, so a fault that
/// duplicates one word is visible.
#[inline]
pub fn mix(seed: u64, index: u64) -> u64 {
    let mut z = seed.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Derive the run's base key from the configured RNG.
pub fn base_seed(kind: RngKind, configured_seed: u64) -> u64 {
    match kind {
        RngKind::Seeded => configured_seed,
        RngKind::Fast => {
            let mut rng = ChaCha8Rng::seed_from_u64(configured_seed);
            rng.next_u64()
        }
        RngKind::System => {
            let mut rng = OsRng;
            rng.next_u64()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_is_deterministic() {
        let a = mix(0x1234_5678_9ABC_DEF0, 42);
        let b = mix(0x1234_5678_9ABC_DEF0, 42);
        assert_eq!(a, b);
    }

    #[test]
    fn mix_differs_by_index_and_seed() {
        let seed = 0xDEAD_BEEF_0000_0001;
        assert_ne!(mix(seed, 0), mix(seed, 1));
        assert_ne!(mix(seed, 7), mix(seed + 1, 7));
    }

    #[test]
    fn mix_does_not_repeat_over_a_region() {
        // 4 Mi bytes is a realistic minimum worker region; a repeat inside it
        // would mean the pattern cannot tell two cells apart.
        let mut seen = std::collections::HashSet::new();
        for i in 0..(4 * 1024 * 1024 / 8) {
            assert!(seen.insert(mix(7, i)), "mix repeated at word {i}");
        }
    }

    #[test]
    fn seeded_runs_are_reproducible() {
        assert_eq!(
            base_seed(RngKind::Seeded, 99),
            base_seed(RngKind::Seeded, 99)
        );
        assert_eq!(
            base_seed(RngKind::Fast, 99),
            base_seed(RngKind::Fast, 99)
        );
    }
}
