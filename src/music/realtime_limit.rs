//! Keeps Linux from killing the game over its realtime audio thread.
//!
//! cpal makes the audio thread realtime, and to be allowed to it lowers the process's
//! `RLIMIT_RTTIME`: the CPU time a realtime thread may use without a pause. It sets the soft
//! limit to one audio buffer (about 21 ms); past that the kernel sends `SIGXCPU`, which ends the
//! process. Mixing stays far below it, but the same thread also closes the stream, on quitting
//! and when the audio restarts, and `PipeWire` then hands the freed heap back to the system
//! (`malloc_trim`), which with a game's heap can take longer.
//!
//! So the soft limit is raised to the hard one (200 ms, the most rtkit allows). Checked every
//! frame, as cpal sets it from a thread of its own, some time after each start of the stream.

use bevy::prelude::*;
use rustix::process::{Resource as Limit, Rlimit, getrlimit, setrlimit};

pub struct RealtimeLimitPlugin;

impl Plugin for RealtimeLimitPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(First, raise_realtime_limit);
    }
}

fn raise_realtime_limit(mut failed: Local<bool>) {
    if *failed {
        return;
    }
    let Some(raised) = raised(&getrlimit(Limit::Rttime)) else {
        return;
    };
    if let Err(error) = setrlimit(Limit::Rttime, raised) {
        *failed = true;
        warn!("could not raise the realtime limit, quitting may end in SIGXCPU: {error}");
    }
}

/// The limit with its soft half raised to the hard one, or `None` when it is there already.
/// (`None` inside an `Rlimit` is unlimited.)
fn raised(limit: &Rlimit) -> Option<Rlimit> {
    (limit.current != limit.maximum).then_some(Rlimit {
        current: limit.maximum,
        maximum: limit.maximum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_soft_limit_goes_up_to_the_hard_one() {
        let set_by_cpal = Rlimit {
            current: Some(21_333),
            maximum: Some(200_000),
        };
        let raised_limit = raised(&set_by_cpal);
        assert_eq!(
            raised_limit.as_ref().map(|l| (l.current, l.maximum)),
            Some((Some(200_000), Some(200_000)))
        );
        assert!(raised_limit.is_some_and(|l| raised(&l).is_none()));
    }

    #[test]
    fn no_limit_is_left_alone() {
        let unlimited = Rlimit {
            current: None,
            maximum: None,
        };
        assert!(raised(&unlimited).is_none());
    }
}
