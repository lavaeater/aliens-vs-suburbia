use crate::animation::animation_plugin::{AnimationEvent, AnimationEventType, AnimationKey};
use crate::assets::assets_plugin::GameAssets;
use crate::control::components::{CharacterControl, ControlCommand};
use crate::game_state::score_keeper::GameTrackingEvent;
use crate::general::components::map_components::CoolDown;
use crate::general::components::{Ball, CollisionLayer};
use crate::physics::prelude::{
    Collider, CollisionEventsEnabled, CollisionLayers, LinearVelocity, Position, RigidBody,
    SweptCcd,
};
use crate::player::components::{AutoAim, Player, PlayerDead};
use crate::player::systems::abilities::AbilityCooldown;
use crate::player::systems::equip::EquippedWeapon;
use bevy::math::Vec3;
use bevy::prelude::{Commands, Entity, MessageWriter, Query, Res, Transform, Without};
use bevy::time::Time;
use bevy::world_serialization::WorldAssetRoot;
use bevy_wind_waker_shader::WindWakerShaderBuilder;

#[allow(clippy::type_complexity)]
pub fn throwing(
    time_res: Res<Time>,
    // Players holding a gun fire it (see shoot_weapons) instead of throwing balls.
    mut query: Query<
        (
            Entity,
            &Player,
            &Position,
            &AutoAim,
            &mut CharacterControl,
            &mut AbilityCooldown,
        ),
        (Without<PlayerDead>, Without<EquippedWeapon>),
    >,
    mut commands: Commands,
    game_assets: Res<GameAssets>,
    mut game_mw: MessageWriter<GameTrackingEvent>,
    mut anim_ew: MessageWriter<AnimationEvent>,
) {
    for (entity, _player, position, auto_aim, mut controller, mut meter) in query.iter_mut() {
        if controller.triggers.contains(&ControlCommand::Throw) {
            if controller.cool_down(time_res.delta_secs()) {
                let launch_p = position.0 + auto_aim.0 * 0.5 + Vec3::new(0.0, 0.25, 0.0);
                game_mw.write(GameTrackingEvent::ShotFired(entity));
                controller.has_thrown = true;
                meter.add_throw();
                commands.spawn((
                    Ball::new(entity),
                    WorldAssetRoot(game_assets.ball_scene.clone()),
                    Transform::from_xyz(launch_p.x, launch_p.y, launch_p.z),
                    RigidBody::Dynamic,
                    Collider::sphere(1.0 / 16.0),
                    // Small and fast: without it the ball fell through the terrain.
                    SweptCcd,
                    CollisionEventsEnabled,
                    WindWakerShaderBuilder::default().build(),
                    LinearVelocity(auto_aim.0 * 12.0),
                    CollisionLayers::new(
                        [CollisionLayer::Ball],
                        [
                            CollisionLayer::ImpassableAll,
                            CollisionLayer::Floor,
                            CollisionLayer::Alien,
                            CollisionLayer::Player,
                            CollisionLayer::AlienSpawnPoint,
                            CollisionLayer::AlienGoal,
                        ],
                    ),
                ));
                anim_ew.write(AnimationEvent(
                    AnimationEventType::GotoAnimState,
                    entity,
                    AnimationKey::Throwing,
                ));
            }
        } else {
            if controller.has_thrown {
                // Ball just left throw mode — clear throwing animation.
                anim_ew.write(AnimationEvent(
                    AnimationEventType::LeaveAnimState,
                    entity,
                    AnimationKey::Throwing,
                ));
                controller.has_thrown = false;
            }
            controller.fire_cool_down = 0.0;
        }
    }
}
