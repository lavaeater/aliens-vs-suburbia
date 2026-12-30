//! A prone civilian silhouette conceals a hunter. It cannot bite or move until
//! its warning twitch and unfolding animation have both finished.
use crate::fx::{FxKind, SpawnFx};
use crate::general::components::{CollisionLayer, Health, TouchDamage};
use crate::physics::prelude::{
    AngularVelocity, LinearVelocity, Position, SpatialQuery, SpatialQueryFilter,
};
use crate::player::components::{Player, PlayerDead};
use crate::player::systems::spawn_players::PlayerModelRoot;
use bevy::prelude::*;
use bevy::world_serialization::WorldAssetRoot;

const TWITCH: f32 = 0.65;
const RISE: f32 = 0.55;
const RANGE: f32 = 1.85;

#[derive(Component)]
pub struct Disguised {
    decoy: Entity,
    age: f32,
    waking: Option<f32>,
    dps: f32,
}

pub fn disguise(commands: &mut Commands, owner: Entity, server: &AssetServer, dps: f32) {
    // Explicit visibility lets only the decoy show through the hidden parent.
    let decoy = commands
        .spawn((
            Name::new("Discarded skin"),
            ChildOf(owner),
            Visibility::Visible,
            WorldAssetRoot(
                server.load(GltfAssetLabel::Scene(0).from_asset("npcs/man_blue_jeans.glb")),
            ),
            prone(0.),
        ))
        .id();
    commands
        .entity(owner)
        .insert((
            Visibility::Hidden,
            Disguised {
                decoy,
                age: 0.,
                waking: None,
                dps,
            },
        ))
        .remove::<TouchDamage>();
}

fn prone(t: f32) -> Transform {
    let twitch = (t * 36.).sin() * 0.06;
    Transform::from_xyz(0., -0.18 + twitch.abs() * 0.35, 0.22)
        .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2 + twitch))
        .with_scale(Vec3::splat(0.25))
}

#[allow(clippy::type_complexity)]
pub fn wake(
    mut commands: Commands,
    time: Res<Time>,
    spatial: SpatialQuery,
    players: Query<&Position, (With<Player>, Without<PlayerDead>)>,
    mut hosts: Query<(
        Entity,
        &Position,
        &Health,
        &mut Disguised,
        &mut LinearVelocity,
        &mut AngularVelocity,
        Option<&Children>,
    )>,
    mut models: Query<(&mut Transform, Has<PlayerModelRoot>)>,
    mut fx: MessageWriter<SpawnFx>,
) {
    let walls = SpatialQueryFilter::from_mask([CollisionLayer::ImpassableAll]);
    for (entity, pos, health, mut mimic, mut velocity, mut spin, children) in &mut hosts {
        velocity.x = 0.;
        velocity.z = 0.;
        spin.0 = Vec3::ZERO;
        if health.is_dead() {
            continue;
        }
        mimic.age += time.delta_secs();
        if mimic.waking.is_none() {
            // A forgotten ambush must not hold up level completion.
            let nearby = mimic.age >= 2.
                && players.iter().any(|at| {
                    let delta = at.0 - pos.0;
                    let distance = delta.length();
                    distance <= RANGE
                        && Dir3::new(delta).map_or(true, |dir| {
                            spatial
                                .cast_ray(pos.0, dir, distance, true, &walls)
                                .is_none()
                        })
                });
            if health.health == health.max_health && mimic.age < 18. && !nearby {
                continue;
            }
            mimic.waking = Some(0.);
            info!("Mimic: disguise disturbed");
        }
        let previous = mimic.waking.unwrap_or_default();
        let age = previous + time.delta_secs();
        mimic.waking = Some(age);
        if age < TWITCH {
            if let Ok((mut t, _)) = models.get_mut(mimic.decoy) {
                *t = prone(age);
            }
            continue;
        }
        if previous < TWITCH {
            commands.entity(mimic.decoy).try_despawn();
            commands.entity(entity).insert(Visibility::Inherited);
            fx.write(SpawnFx::at(FxKind::BloodHit, pos.0));
        }
        let progress = ((age - TWITCH) / RISE).clamp(0., 1.);
        if let Some(children) = children {
            for child in children.iter() {
                if let Ok((mut t, true)) = models.get_mut(child) {
                    t.rotation = Quat::from_rotation_y(std::f32::consts::PI)
                        * Quat::from_rotation_x((1. - progress) * std::f32::consts::FRAC_PI_2);
                }
            }
        }
        if progress >= 1. {
            commands
                .entity(entity)
                .remove::<Disguised>()
                .insert(TouchDamage { dps: mimic.dps });
            info!("Mimic: hunting");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::jolt::tests::{app, run};

    fn sleeping(app: &mut App) -> (Entity, Entity) {
        app.add_message::<SpawnFx>().add_systems(Update, wake);
        let world = app.world_mut();
        let decoy = world.spawn(prone(0.)).id();
        let host = world
            .spawn((
                Disguised {
                    decoy,
                    age: 0.,
                    waking: None,
                    dps: 12.,
                },
                Visibility::Hidden,
                Health::full(65),
                Position(Vec3::ZERO),
                LinearVelocity(Vec3::X),
                AngularVelocity::default(),
            ))
            .id();
        (host, decoy)
    }

    #[test]
    fn only_a_visible_player_triggers_the_warning_and_damage_waits_for_the_rise() {
        use crate::physics::prelude::{Collider, CollisionLayers, RigidBody};
        let mut app = app();
        let (host, decoy) = sleeping(&mut app);
        let world = app.world_mut();
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(0.2, 2., 2.),
            Transform::from_xyz(0.6, 0., 0.),
            CollisionLayers::new([CollisionLayer::ImpassableAll], [CollisionLayer::Player]),
        ));
        world.spawn((Player, Position(Vec3::X)));
        let other = world.spawn((Player, Position(Vec3::Z * 5.))).id();
        run(&mut app, 50);
        assert!(app.world().get::<Disguised>(host).unwrap().waking.is_none());
        assert_eq!(
            app.world().get::<LinearVelocity>(host).unwrap().0,
            Vec3::ZERO
        );
        app.world_mut().entity_mut(other).insert(Position(Vec3::Z));
        run(&mut app, 8);
        assert!(app.world().get_entity(decoy).is_ok());
        assert!(app.world().get::<TouchDamage>(host).is_none());
        run(&mut app, 8);
        assert!(app.world().get_entity(decoy).is_err());
        assert_eq!(
            app.world().get::<Visibility>(host),
            Some(&Visibility::Inherited)
        );
        assert!(app.world().get::<TouchDamage>(host).is_none());
        run(&mut app, 10);
        assert_eq!(app.world().get::<TouchDamage>(host).unwrap().dps, 12.);
        assert!(app.world().get::<Disguised>(host).is_none());
    }

    #[test]
    fn an_injury_or_timeout_breaks_the_disguise() {
        for hurt in [true, false] {
            let mut app = app();
            let (host, _) = sleeping(&mut app);
            if hurt {
                app.world_mut().get_mut::<Health>(host).unwrap().health -= 1;
            } else {
                app.world_mut().get_mut::<Disguised>(host).unwrap().age = 18.;
            }
            run(&mut app, 27);
            assert!(app.world().get::<Disguised>(host).is_none());
        }
    }
}
