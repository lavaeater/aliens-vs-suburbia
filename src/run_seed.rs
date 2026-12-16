//! Where the game's randomness starts. Normally a fresh seed from the clock on every call, so
//! every play is different. With a run seed (`--seed <n>`, `AVS_SEED`, or a playtest's bot
//! seed under the `playtest` feature) the calls give the same numbers, in the same order,
//! every run: a bot's run replays exactly (`docs/bevy-playtest.md`).
//!
//! Everything that would seed itself from the clock asks [`fresh`] instead. The gore and
//! generators that seed from entities or a map's own seed need nothing.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

static RUN_SEED: OnceLock<Option<u64>> = OnceLock::new();
/// How many seeds each use (by salt) has drawn: counted apart, so two systems that run in
/// either order still get their own sequences.
static DRAWN: Mutex<BTreeMap<u64, u64>> = Mutex::new(BTreeMap::new());

/// Sets the run seed from the arguments (`--seed <n>`) or `AVS_SEED`; under a playtest
/// scenario without either, from the harness's seed (`BEVY_PLAYTEST_SEED`, set in seed
/// sweeps), else a fixed one. Call once, first thing.
pub fn init(args: &[String]) {
    let given = args
        .iter()
        .skip_while(|a| *a != "--seed")
        .nth(1)
        .and_then(|s| s.parse().ok())
        .or_else(|| std::env::var("AVS_SEED").ok()?.parse().ok());
    let seed = given.or_else(|| {
        std::env::var_os("BEVY_PLAYTEST_SCENARIO").map(|_| {
            std::env::var("BEVY_PLAYTEST_SEED")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(1)
        })
    });
    let _ = RUN_SEED.set(seed);
}

/// The run seed, if there is one.
pub fn seed() -> Option<u64> {
    RUN_SEED.get().copied().flatten()
}

/// A seed for one use (`salt` tells the uses apart): from the run seed and how many that use
/// drew before, or from the clock without a run seed.
pub fn fresh(salt: u64) -> u64 {
    match seed() {
        Some(seed) => {
            let n = DRAWN.lock().map_or(0, |mut drawn| {
                let count = drawn.entry(salt).or_insert(0);
                *count += 1;
                *count
            });
            mix(mix(seed, salt), n)
        }
        None => {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64)
                ^ salt
        }
    }
}

/// splitmix64 of `a` and `b`.
const fn mix(a: u64, b: u64) -> u64 {
    let mut z = a ^ b.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixing_spreads_neighbouring_inputs() {
        assert_ne!(mix(1, 0), mix(1, 1));
        assert_ne!(mix(1, 0), mix(2, 0));
        assert_eq!(mix(7, 3), mix(7, 3));
    }
}
