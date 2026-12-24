use crate::alien::components::general::Alien;
use crate::general::components::{Health, TouchDamage};
use crate::general::damage::ApplyDamage;
use crate::gore::components::DamageKind;
use crate::physics::prelude::{CollidingEntities, Position};
use crate::player::components::Player;
use crate::player::components::PlayerDead;
use bevy::math::Vec3;
use bevy::prelude::{Entity, Local, MessageWriter, Or, Query, Res, Time, With, Without};

/// Seconds between bites. Damage is in whole points, so it is dealt in bites rather than
/// frame by frame.
const BITE_SECS: f32 = 0.25;

/// Anything with [`TouchDamage`] grinds down the creatures it overlaps. Which creatures
/// it may hurt (an alien mauling a player, a whirlwinding player shredding aliens, never a
/// teammate) is the damage rules' decision, not this system's. Neighbours
/// (`infestation`) can be mauled too.
#[allow(clippy::type_complexity)]
pub fn touch_damage_system(
    time: Res<Time>,
    damagers: Query<(Entity, &CollidingEntities, &TouchDamage, Option<&Position>)>,
    creatures: Query<
        Option<&Position>,
        (
            With<Health>,
            Or<(
                With<Player>,
                With<Alien>,
                With<crate::infestation::Neighbour>,
            )>,
            Without<PlayerDead>,
        ),
    >,
    mut damage_mw: MessageWriter<ApplyDamage>,
    mut held: Local<f32>,
) {
    *held += time.delta_secs();
    if *held < BITE_SECS {
        return;
    }
    let secs = std::mem::take(&mut *held);
    for (damager, colliding, touch, damager_pos) in damagers.iter() {
        let amount = (touch.dps * secs).round() as i32;
        if amount <= 0 {
            continue;
        }
        for &hit in colliding.iter() {
            if hit == damager {
                continue;
            }
            let Ok(target_pos) = creatures.get(hit) else {
                continue;
            };
            // Blood sprays off the victim, away from the thing mauling them.
            let vpos = target_pos.map_or(Vec3::ZERO, |p| p.0);
            let apos = damager_pos.map_or(vpos, |p| p.0);
            damage_mw.write(
                ApplyDamage::at(hit, amount, DamageKind::Blunt, vpos + Vec3::Y * 0.4)
                    .from(damager)
                    .along(vpos - apos),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::touch_damage_system;
    use crate::game_state::score_keeper::GameTrackingEvent;
    use crate::general::components::{Health, TouchDamage};
    use crate::general::damage::{ApplyDamage, DamageRules, apply_damage};
    use crate::gore::components::{DamageDealt, DamageKind};
    use crate::physics::prelude::{CollidingEntities, Position};
    use crate::player::components::Player;
    use bevy::ecs::entity::EntityHashSet;
    use bevy::prelude::*;
    use std::time::Duration;

    #[derive(Resource, Default)]
    struct Caught(Vec<DamageDealt>);

    fn catch(mut r: MessageReader<DamageDealt>, mut c: ResMut<Caught>) {
        for d in r.read() {
            c.0.push(*d);
        }
    }

    fn overlapping(targets: impl IntoIterator<Item = Entity>) -> CollidingEntities {
        let mut set = EntityHashSet::default();
        set.extend(targets);
        CollidingEntities(set)
    }

    #[test]
    fn hunter_contact_uses_real_physics_and_stops_after_separation() {
        use crate::alien::components::general::Alien;
        use crate::general::components::CollisionLayer;
        use crate::general::damage::Faction;
        use crate::infestation::{Neighbour, hunters::Hunter};
        use crate::physics::jolt::tests::{app, run};
        use crate::physics::prelude::{Collider, CollisionLayers, RigidBody};

        let mut game = app();
        game.add_message::<DamageDealt>()
            .add_message::<ApplyDamage>()
            .add_message::<GameTrackingEvent>()
            .init_resource::<DamageRules>()
            .add_systems(Update, (touch_damage_system, apply_damage).chain());
        let target = |x| {
            (
                Transform::from_xyz(x, 0.0, 0.0),
                RigidBody::Static,
                Collider::cuboid(1.0, 1.0, 1.0),
                CollisionLayers::new([CollisionLayer::Player], [CollisionLayer::Alien]),
                Health::full(100),
                Faction::Player,
            )
        };
        let player = game.world_mut().spawn((Player, target(-0.49))).id();
        let neighbour = game
            .world_mut()
            .spawn((Neighbour::default(), target(0.49)))
            .id();
        let hunter = game
            .world_mut()
            .spawn((
                Alien,
                Hunter::default(),
                Faction::Alien,
                Collider::sphere(0.25),
                Transform::from_xyz(0.0, 0.74, 0.0),
            ))
            .id();
        run(&mut game, 14);
        let health = |game: &App| {
            [player, neighbour].map(|id| game.world().get::<Health>(id).unwrap().health)
        };
        let bitten = health(&game);
        assert!(bitten.iter().all(|hp| *hp < 100), "{bitten:?}");
        game.world_mut().despawn(hunter);
        run(&mut game, 12);
        assert_eq!(health(&game), bitten);
    }

    #[test]
    fn a_toucher_damages_the_player_it_overlaps() {
        let mut app = App::new();
        app.add_message::<DamageDealt>();
        app.add_message::<ApplyDamage>();
        app.add_message::<GameTrackingEvent>();
        app.init_resource::<DamageRules>();
        app.init_resource::<Caught>();
        app.init_resource::<Time>();
        app.add_systems(Update, (touch_damage_system, apply_damage, catch).chain());

        let player = app
            .world_mut()
            .spawn((
                Player,
                Health {
                    health: 100,
                    max_health: 100,
                },
                Position(Vec3::ZERO),
            ))
            .id();
        app.world_mut().spawn((
            TouchDamage { dps: 100.0 },
            overlapping([player]),
            Position(Vec3::new(1.0, 0.0, 0.0)),
        ));

        // 0.3s at 100 dps -> 30 damage.
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(300));
        app.update();

        assert_eq!(app.world().get::<Health>(player).unwrap().health, 70);
        let caught = &app.world().resource::<Caught>().0;
        assert_eq!(caught.len(), 1);
        assert_eq!(caught[0].kind, DamageKind::Blunt);
        assert_eq!(caught[0].target, player);
    }

    /// Damage is in whole points: dealt frame by frame, a slow gnawer's rounded down to
    /// nothing, and the faster the machine the more monsters were harmless.
    #[test]
    fn a_fast_machine_does_not_make_monsters_harmless() {
        for fps in [15_u32, 60, 144] {
            let mut app = App::new();
            app.add_message::<DamageDealt>();
            app.add_message::<ApplyDamage>();
            app.add_message::<GameTrackingEvent>();
            app.init_resource::<DamageRules>();
            app.init_resource::<Time>();
            app.add_systems(Update, (touch_damage_system, apply_damage).chain());
            let player = app
                .world_mut()
                .spawn((Player, Health::full(100), Position(Vec3::ZERO)))
                .id();
            app.world_mut().spawn((
                TouchDamage { dps: 8.0 },
                overlapping([player]),
                Position(Vec3::X),
            ));
            for _ in 0..fps * 5 {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(Duration::from_secs(1) / fps);
                app.update();
            }
            let lost = 100 - app.world().get::<Health>(player).unwrap().health;
            assert!(
                (34..=46).contains(&lost),
                "{lost} in 5 s at {fps} fps, not 40"
            );
        }
    }

    #[test]
    fn no_damage_without_overlap() {
        let mut app = App::new();
        app.add_message::<DamageDealt>();
        app.add_message::<ApplyDamage>();
        app.add_message::<GameTrackingEvent>();
        app.init_resource::<DamageRules>();
        app.init_resource::<Caught>();
        app.init_resource::<Time>();
        app.add_systems(Update, (touch_damage_system, apply_damage, catch).chain());

        let player = app
            .world_mut()
            .spawn((
                Player,
                Health {
                    health: 100,
                    max_health: 100,
                },
                Position(Vec3::ZERO),
            ))
            .id();
        // Toucher overlaps nobody.
        app.world_mut().spawn((
            TouchDamage { dps: 100.0 },
            overlapping([]),
            Position(Vec3::ZERO),
        ));

        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(300));
        app.update();

        assert_eq!(app.world().get::<Health>(player).unwrap().health, 100);
        assert!(app.world().resource::<Caught>().0.is_empty());
    }
}
