//! Advance the lower-body loop by distance travelled on screen. Using the
//! interpolated root also accounts for collisions and analog speed changes.
use super::animation_plugin::{
    AnimationKey, AnimationStore, CurrentAnimationKey, get_parent_recursive,
};
use crate::player::systems::{leg_ik::LegIkEnabled, spawn_players::FixSceneTransform};
use bevy::prelude::*;

/// Model-space distance per full cycle, before applying the model scale.
/// Mesh2Motion estimates from the horizontal speed of foot_l during stance
/// times clip duration. Unknown rigs use the typical walk/run for that key.
pub fn stride(key: AnimationKey, clip: &str) -> Option<f32> {
    use AnimationKey::*;
    let fallback = match key {
        Walk | WalkShoot | WalkBack | WalkBackShoot => 1.33,
        StrafeLeft | StrafeLeftShoot | StrafeRight | StrafeRightShoot => 0.85,
        Run | RunShoot | RunGun => 2.5,
        _ => return None,
    };
    Some(match clip.rsplit('|').next().unwrap_or_default() {
        "Walk" | "Walk_Formal" | "Walk_Female" => 1.33,
        "Walk_Backwards" | "Walk_Happy" | "Walk_Large" => 1.19,
        "Walk_Injured" => 0.99,
        "Walk_Stealth" => 1.30,
        "Zombie_Walk" => 1.35,
        "Zombie_Run" => 2.99,
        "Sprint" => 2.14,
        "Jog" => 4.45,
        "Run_Stealth" => 2.55,
        _ => fallback,
    })
}

#[derive(Component, Default)]
pub struct Travel {
    previous: Option<Vec2>,
    phase: f32,
}

impl Travel {
    fn advance(&mut self, here: Vec2, cycle: f32, sign: f32) {
        let Some(last) = self.previous.replace(here) else {
            return;
        };
        let distance = here.distance(last);
        // Ignore respawns, teleports and tiny contact jitter.
        if (0.0001..=1.5).contains(&distance) && cycle > 0.0 {
            self.phase = (self.phase + sign * distance / cycle).rem_euclid(1.);
        }
    }
}

#[allow(clippy::type_complexity)]
pub fn sync(
    store: Res<AnimationStore>,
    clips: Res<Assets<AnimationClip>>,
    ik: Res<LegIkEnabled>,
    parents: Query<&ChildOf>,
    mut characters: Query<(
        &CurrentAnimationKey,
        &Transform,
        &FixSceneTransform,
        &mut Travel,
        Has<crate::alien::traits::Lunging>,
    )>,
    mut players: Query<(Entity, &mut AnimationPlayer)>,
) {
    for (entity, mut player) in &mut players {
        let Some(root) = get_parent_recursive(entity, &parents) else {
            continue;
        };
        let Ok((current, at, model, mut travel, lunging)) = characters.get_mut(root) else {
            continue;
        };
        let group = &current.group;
        let key = current.key;
        let Some(&node) = store.nodes(group, key).first() else {
            continue;
        };
        let Some(active) = player.animation_mut(node) else {
            continue;
        };
        let sign = store.speed(group, key);
        let Some((clip, distance)) = store.strides.get(group).and_then(|s| s.get(&node)) else {
            travel.previous = None;
            continue;
        };
        if (ik.0 && group == "players") || lunging {
            active.set_speed(sign);
            travel.previous = None;
            continue;
        }
        let Some(clip) = clips.get(clip) else {
            continue;
        };
        travel.advance(at.translation.xz(), distance * model.scale.x, sign);
        // Seek only the legs. Upper-body aim and non-locomotion clips keep their clock.
        active
            .set_speed(0.)
            .set_seek_time(travel.phase * clip.duration());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steps_track_distance_even_when_blocked_or_reversed() {
        let mut travel = Travel::default();
        for x in [0., 0.25, 0.5, 0.5] {
            travel.advance(Vec2::new(x, 0.), 1., 1.);
        }
        assert_eq!(travel.phase, 0.5);
        travel.advance(Vec2::new(0.75, 0.), 1., -1.);
        travel.advance(Vec2::new(10., 0.), 1., 1.);
        assert_eq!(travel.phase, 0.25);
        assert!(stride(AnimationKey::Punch, "Walk").is_none());
    }
}
