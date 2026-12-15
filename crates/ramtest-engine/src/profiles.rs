//! The named profiles the app and the CLI offer.
//!
//! A profile is a starting configuration, not a lock: anything it sets can be
//! changed before or during the settings. `Custom` is whatever the user saved
//! last (see `History::custom_profile`).

use serde::{Deserialize, Serialize};

use crate::config::{Algorithm, EngineConfig, InstructionSet, MemorySpec, StopConditions};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    /// A short check: one random and one checkerboard pass.
    Quick,
    /// The default: auto memory and threads, the standard pattern set.
    Standard,
    /// Everything, twice, including retention.
    Extended,
    /// Every pattern over every byte, with no time limit.
    MaximumCoverage,
    /// Whatever the user configured.
    Custom,
}

impl Preset {
    pub const ALL: [Preset; 5] = [
        Preset::Quick,
        Preset::Standard,
        Preset::Extended,
        Preset::MaximumCoverage,
        Preset::Custom,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Preset::Quick => "quick",
            Preset::Standard => "standard",
            Preset::Extended => "extended",
            Preset::MaximumCoverage => "maximum_coverage",
            Preset::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Preset::Quick => "Quick",
            Preset::Standard => "Standard",
            Preset::Extended => "Extended",
            Preset::MaximumCoverage => "Maximum Coverage",
            Preset::Custom => "Custom",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Preset::Quick => {
                "A few minutes: automatic memory and threads, pseudo-random and checkerboard \
                 passes. Good for a sanity check after new memory."
            }
            Preset::Standard => {
                "The recommended run: automatic memory and threads, seven patterns, one pass, \
                 stops at the first error."
            }
            Preset::Extended => {
                "Two passes of every pattern, including retention. Takes hours on a large \
                 allocation."
            }
            Preset::MaximumCoverage => {
                "Every pattern, three passes, retention holds of 250 ms, no time limit. Intended \
                 to be left running."
            }
            Preset::Custom => "Your own configuration: memory, threads, instruction set, patterns.",
        }
    }

    pub fn config(self) -> EngineConfig {
        let base = EngineConfig::standard();
        match self {
            Preset::Quick => EngineConfig {
                sequence: vec![Algorithm::Pseudorandom, Algorithm::Checkerboard],
                iterations: 1,
                stop: StopConditions {
                    stop_on_error: true,
                    max_duration_secs: Some(15.0 * 60.0),
                    target_coverage: Some(100.0),
                },
                ..base
            },
            Preset::Standard => base,
            Preset::Extended => EngineConfig {
                sequence: vec![
                    Algorithm::Pseudorandom,
                    Algorithm::MovingInversions,
                    Algorithm::WalkingOnes,
                    Algorithm::WalkingZeros,
                    Algorithm::Checkerboard,
                    Algorithm::AddressDependent,
                    Algorithm::BlockStride,
                    Algorithm::Retention,
                ],
                iterations: 2,
                ..base
            },
            Preset::MaximumCoverage => EngineConfig {
                sequence: vec![
                    Algorithm::Pseudorandom,
                    Algorithm::MovingInversions,
                    Algorithm::WalkingOnes,
                    Algorithm::WalkingZeros,
                    Algorithm::Checkerboard,
                    Algorithm::AddressDependent,
                    Algorithm::BlockStride,
                    Algorithm::Retention,
                ],
                iterations: 3,
                retention_hold_ms: 250,
                memory: MemorySpec::Auto,
                instruction_set: InstructionSet::Auto,
                ..base
            },
            Preset::Custom => base,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_is_valid() {
        for preset in Preset::ALL {
            let config = preset.config();
            assert!(
                config.validate().is_ok(),
                "{} produced an invalid configuration",
                preset.id()
            );
        }
    }

    #[test]
    fn extended_runs_more_than_standard() {
        let standard = Preset::Standard.config();
        let extended = Preset::Extended.config();
        assert!(extended.iterations > standard.iterations);
        assert!(extended.sequence.len() >= standard.sequence.len());
    }

    #[test]
    fn quick_is_bounded() {
        let quick = Preset::Quick.config();
        assert!(quick.stop.max_duration_secs.is_some());
        assert_eq!(quick.stop.target_coverage, Some(100.0));
    }
}
