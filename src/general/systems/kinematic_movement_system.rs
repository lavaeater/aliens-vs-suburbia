use crate::control::components::{
    CharacterControl, ControlDirection, ControlRotation, KinematicMovement,
};
use crate::physics::prelude::{AngularVelocity, LinearVelocity, Rotation};
use bevy::prelude::{Query, Vec3, With};

pub fn kinematic_movement(
    mut query: Query<
        (
            &mut LinearVelocity,
            &mut AngularVelocity,
            &Rotation,
            &CharacterControl,
        ),
        With<KinematicMovement>,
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
        linear_velocity.0 = force * controller.max_speed;
        angular_velocity.0 = torque * controller.turn_speed;
    }
}
