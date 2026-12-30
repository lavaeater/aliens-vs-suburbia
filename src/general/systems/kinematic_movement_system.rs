use crate::control::components::{
    CharacterControl, ControlDirection, ControlRotation, KinematicMovement,
};
use crate::physics::prelude::{AngularVelocity, LinearVelocity, Rotation};
use bevy::prelude::{Query, Vec3, With, Without};

/// Keep sustained pursuit below a full stick. Lunges and knockback have their own velocities.
pub fn chase_speed(speed: f32, player_multiplier: f32) -> f32 {
    // Leave a 20% escape margin even for frenzied hunters.
    speed.min(crate::player::bundle::PLAYER_SPEED * 0.8 * player_multiplier)
}

pub fn kinematic_movement(
    settings: bevy::prelude::Res<crate::settings::resources::GameSettings>,
    mut query: Query<
        (
            &mut LinearVelocity,
            &mut AngularVelocity,
            &Rotation,
            &CharacterControl,
        ),
        (
            With<KinematicMovement>,
            Without<crate::alien::raker::Rake>,
            Without<crate::alien::mimic::Disguised>,
        ),
    >,
) {
    for (mut linear_velocity, mut angular_velocity, rotation, controller) in query.iter_mut() {
        let mut force = Vec3::ZERO;
        let mut torque = Vec3::ZERO;

        if controller.directions.contains(&ControlDirection::Forward) {
            force.z = -1.0;
        }
        if controller.directions.contains(&ControlDirection::Backward) {
            force.z = 1.0;
        }
        if controller.rotations.contains(&ControlRotation::Left) {
            torque.y = -1.0;
        }
        if controller.rotations.contains(&ControlRotation::Right) {
            torque.y = 1.0;
        }
        force = rotation.0.mul_vec3(force);
        linear_velocity.0 =
            force * chase_speed(controller.max_speed, settings.player_speed_multiplier);
        angular_velocity.0 = torque * controller.turn_speed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pursuit_caps_fast_enemies_without_speeding_up_slow_ones() {
        assert_eq!(chase_speed(2.0, 1.0), 2.0);
        assert_eq!(chase_speed(3.5, 1.0), 2.4);
        assert_eq!(chase_speed(2.8, 0.5), 1.2);
    }
}
