//! What sets the monsters apart beyond their numbers: the `traits` of an enemy def
//! ([`EnemyTrait`]), each on its own cooldown. They work on goal walkers and hunters alike.
//!
//! [`use_traits`] decides (every frame, against the nearest player or neighbour); a lunge is
//! carried out by [`lunge`] in `FixedUpdate`, after the brains have set their velocities and
//! before physics steps, like a panic.

use bevy::prelude::*;

use crate::ai::components::move_towards_goal_components::MoveTowardsGoalData;
use crate::alien::components::general::{Alien, AlienCounter};
use crate::assets::asset_definition::EnemyTrait;
use crate::camera::components::CameraShake;
use crate::control::components::CharacterControl;
use crate::fx::{FxKind, SpawnFx};
use crate::game_state::score_keeper::LevelTracker;
use crate::general::components::{CollisionLayer, Health};
use crate::general::damage::ApplyDamage;
use crate::general::events::map_events::SpawnAlien;
use crate::general::resources::map_resources::MapGraph;
use crate::gore::components::DamageKind;
use crate::infestation::Neighbour;
use crate::infestation::hunters::{Hunter, tile_of};
use crate::physics::prelude::{LinearVelocity, Position, SpatialQuery, SpatialQueryFilter};
use crate::player::components::{Player, PlayerDead};
use crate::status::panic::Panicking;
use crate::townsfolk::Indoors;

/// How near a blink lands to its prey, in metres.
const BLINK_TO: (f32, f32) = (2.5, 4.5);

#[derive(Debug, Clone)]
struct Slot {
    what: EnemyTrait,
    /// Seconds until it can be used again.
    wait: f32,
    /// Used up for good.
    spent: bool,
    /// Monsters a `Summon` has called so far.
    called: u32,
}

/// A monster's traits and their cooldowns.
#[derive(Component, Debug, Clone)]
pub struct Traits {
    slots: Vec<Slot>,
    rng: u32,
}

impl Traits {
    pub fn new(traits: &[EnemyTrait], seed: u32) -> Self {
        let mut this = Self {
            slots: Vec::new(),
            rng: seed.wrapping_mul(0x9E37_79B9) | 1,
        };
        for what in traits {
            // Not all of a wave on the same beat.
            let wait = if matches!(what, EnemyTrait::Rake { .. }) {
                0.0
            } else {
                every(what) * this.next()
            };
            this.slots.push(Slot {
                what: what.clone(),
                wait,
                spent: false,
                called: 0,
            });
        }
        this
    }

    /// In `[0, 1)`.
    const fn next(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// Seconds between two uses.
const fn every(what: &EnemyTrait) -> f32 {
    match what {
        EnemyTrait::Rake { every }
        | EnemyTrait::Lunge { every, .. }
        | EnemyTrait::Blink { every, .. }
        | EnemyTrait::Slam { every, .. }
        | EnemyTrait::Summon { every, .. } => *every,
        EnemyTrait::Mend { .. } => 1.0,
        EnemyTrait::Mimic | EnemyTrait::Frenzy { .. } | EnemyTrait::Split { .. } => 0.0,
    }
}

/// Leaping at something, or knocked back by a shot ([`Lunging::knocked`]).
#[derive(Component, Debug, Clone, Copy)]
pub struct Lunging {
    velocity: Vec2,
    left: f32,
}

/// Seconds a knock back lasts.
const KNOCK_SECS: f32 = 0.15;

impl Lunging {
    /// Thrown back at `velocity`, for a moment.
    pub const fn knocked(velocity: Vec2) -> Self {
        Self {
            velocity,
            left: KNOCK_SECS,
        }
    }
}

/// Where a blink towards `prey` comes out: the first `open` spot of a few tried round it.
fn blink_spot(
    prey: Vec2,
    rolls: &mut dyn FnMut() -> f32,
    open: &dyn Fn(Vec2) -> bool,
) -> Option<Vec2> {
    (0..8).find_map(|_| {
        let away = BLINK_TO.0 + rolls() * (BLINK_TO.1 - BLINK_TO.0);
        let at = prey + Vec2::from_angle(rolls() * std::f32::consts::TAU) * away;
        open(at).then_some(at)
    })
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn use_traits(
    time: Res<Time>,
    mut commands: Commands,
    spatial: SpatialQuery,
    map_graph: Res<MapGraph>,
    counter: Res<AlienCounter>,
    mut tracker: ResMut<LevelTracker>,
    mut shake: ResMut<CameraShake>,
    mut monsters: Query<
        (
            Entity,
            &mut Traits,
            &mut Position,
            &mut CharacterControl,
            Option<&mut Hunter>,
            Option<&mut MoveTowardsGoalData>,
        ),
        (
            With<Alien>,
            Without<Panicking>,
            Without<Lunging>,
            Without<super::mimic::Disguised>,
        ),
    >,
    mut healths: Query<&mut Health, With<Alien>>,
    prey: Query<
        (Entity, &Position),
        (
            Or<(With<Player>, With<Neighbour>)>,
            Without<Alien>,
            Without<PlayerDead>,
            Without<Indoors>,
        ),
    >,
    mut damage: MessageWriter<ApplyDamage>,
    mut spawn: MessageWriter<SpawnAlien>,
    mut fx: MessageWriter<SpawnFx>,
) {
    let dt = time.delta_secs();
    let walls = SpatialQueryFilter::from_mask([CollisionLayer::ImpassableAll]);
    let open = |at: Vec2| {
        at.x >= 0.0
            && at.y >= 0.0
            && map_graph
                .path_finding_grid
                .has_vertex(tile_of(Vec3::new(at.x, 0.0, at.y)))
    };
    // Who can be mended: gathered first, as the loop holds the positions.
    let pack: Vec<(Entity, Vec2)> = monsters
        .iter()
        .map(|(entity, _, position, ..)| (entity, position.0.xz()))
        .collect();
    let mut room = counter.max_count.saturating_sub(counter.count);

    for (entity, mut traits, mut position, mut control, mut hunter, mut walk) in &mut monsters {
        let Ok(health) = healths.get(entity).copied() else {
            continue;
        };
        if health.is_dead() {
            continue;
        }
        let here = position.0;
        let nearest = prey
            .iter()
            .map(|(target, at)| (target, at.0, at.0.xz().distance(here.xz())))
            .min_by(|a, b| a.2.total_cmp(&b.2));

        for i in 0..traits.slots.len() {
            let Some(slot) = traits.slots.get_mut(i) else {
                continue;
            };
            slot.wait -= dt;
            if slot.spent || slot.wait > 0.0 {
                continue;
            }
            let what = slot.what.clone();
            let within = |range: f32| nearest.filter(|&(_, _, away)| away <= range);
            let used = match what {
                EnemyTrait::Rake { .. } => nearest.is_some_and(|(_, at, _)| {
                    let Some(rake) = super::raker::Rake::start(here, at, &spatial) else {
                        return false;
                    };
                    commands.entity(entity).insert(rake);
                    true
                }),
                EnemyTrait::Lunge {
                    range, speed, secs, ..
                } => within(range).is_some_and(|(_, at, away)| {
                    let way = (at - here).with_y(0.0);
                    let Ok(dir) = Dir3::new(way) else {
                        return false;
                    };
                    if away < 0.8
                        || spatial
                            .cast_ray(here + Vec3::Y * 0.3, dir, away, true, &walls)
                            .is_some()
                    {
                        return false;
                    }
                    commands.entity(entity).insert(Lunging {
                        velocity: dir.as_vec3().xz() * speed,
                        left: secs,
                    });
                    fx.write(SpawnFx::at(FxKind::DustBurst, here));
                    true
                }),
                EnemyTrait::Blink { range, .. } => within(range).is_some_and(|(_, at, away)| {
                    if away < BLINK_TO.1 {
                        return false;
                    }
                    let mut rolls = || traits.next();
                    let Some(to) = blink_spot(at.xz(), &mut rolls, &open) else {
                        return false;
                    };
                    fx.write(SpawnFx::at(FxKind::DustBurst, here));
                    position.0 = Vec3::new(to.x, at.y, to.y);
                    fx.write(SpawnFx::at(FxKind::DustBurst, position.0));
                    if let Some(hunter) = hunter.as_mut() {
                        hunter.path.clear();
                        hunter.rethink = 0.0;
                    }
                    true
                }),
                EnemyTrait::Frenzy { below, speed } => {
                    let hurt = (health.health as f32) < health.max_health as f32 * below;
                    if hurt {
                        control.max_speed *= speed;
                        if let Some(hunter) = hunter.as_mut() {
                            hunter.speed *= speed;
                        }
                    }
                    hurt
                }
                EnemyTrait::Mend { radius, amount } => {
                    for &(other, at) in &pack {
                        if other != entity
                            && at.distance(here.xz()) <= radius
                            && let Ok(mut health) = healths.get_mut(other)
                            && !health.is_dead()
                            && health.health < health.max_health
                        {
                            health.heal(amount);
                        }
                    }
                    true
                }
                EnemyTrait::Slam {
                    radius,
                    damage: hit,
                    ..
                } => within(radius).is_some_and(|_| {
                    for (target, at) in &prey {
                        if at.0.xz().distance(here.xz()) <= radius {
                            damage.write(
                                ApplyDamage::at(
                                    target,
                                    hit,
                                    DamageKind::Blunt,
                                    at.0 + Vec3::Y * 0.4,
                                )
                                .from(entity)
                                .along(at.0 - here),
                            );
                        }
                    }
                    fx.write(SpawnFx::at(FxKind::DustBurst, here));
                    shake.add(0.35);
                    true
                }),
                EnemyTrait::Mimic | EnemyTrait::Split { .. } => continue,
                EnemyTrait::Summon {
                    def,
                    count,
                    range,
                    most,
                    ..
                } => within(range).is_some_and(|_| {
                    let left = traits
                        .slots
                        .get(i)
                        .map_or(0, |slot| most.saturating_sub(slot.called));
                    let count = count.min(left).min(u32::try_from(room).unwrap_or(0));
                    for _ in 0..count {
                        let round = Vec2::from_angle(traits.next() * std::f32::consts::TAU) * 1.5;
                        let at = here.xz() + round;
                        let at = if open(at) { at } else { here.xz() };
                        spawn.write(SpawnAlien {
                            enemy_def: Some(def.clone()),
                            position: Vec3::new(at.x, here.y, at.y),
                            hunts: hunter.is_some(),
                            for_wave: false,
                        });
                        fx.write(SpawnFx::at(
                            FxKind::DustBurst,
                            Vec3::new(at.x, here.y, at.y),
                        ));
                    }
                    // They must die for the level to clear, like a story's.
                    let called = i32::try_from(count).unwrap_or(0);
                    tracker.story_aliens = tracker.story_aliens.saturating_add(called);
                    tracker.aliens_to_spawn = tracker.aliens_to_spawn.saturating_add(called);
                    room = room.saturating_sub(called);
                    if let Some(slot) = traits.slots.get_mut(i) {
                        slot.called = slot.called.saturating_add(count);
                        slot.spent = slot.called >= most;
                    }
                    count > 0
                }),
            };
            if !used {
                continue;
            }
            // Moved off its way: a goal walker reads the flow field afresh.
            if let Some(walk) = walk.as_mut() {
                walk.next = None;
            }
            // A little ragged, so a pack does not move as one.
            let ragged = 0.85 + traits.next() * 0.3;
            if let Some(slot) = traits.slots.get_mut(i) {
                slot.wait = every(&slot.what) * ragged;
                slot.spent |= matches!(slot.what, EnemyTrait::Frenzy { .. });
            }
        }
    }
}

/// Consume the first lethal hit before the host disappears. A later pellet in the
/// same frame must neither produce another pair nor undo a fire kill.
pub fn split_on_death(
    mut hits: MessageReader<crate::gore::components::DamageDealt>,
    mut hosts: Query<(&Position, &mut Traits, Has<Hunter>)>,
    graph: Res<MapGraph>,
    counter: Res<AlienCounter>,
    mut tracker: ResMut<LevelTracker>,
    mut spawn: MessageWriter<SpawnAlien>,
    mut fx: MessageWriter<SpawnFx>,
) {
    let mut room = counter.max_count.saturating_sub(counter.count);
    for hit in hits.read().filter(|hit| hit.lethal) {
        let Ok((pos, mut traits, hunts)) = hosts.get_mut(hit.target) else {
            continue;
        };
        let Some(slot) = traits
            .slots
            .iter_mut()
            .find(|s| matches!(s.what, EnemyTrait::Split { .. }))
        else {
            continue;
        };
        if slot.spent {
            continue;
        }
        slot.spent = true;
        if hit.kind == DamageKind::Fire || room < 2 {
            continue;
        }
        let EnemyTrait::Split { def } = &slot.what else {
            continue;
        };
        let sideways = hit.normal.cross(Vec3::Y).try_normalize().unwrap_or(Vec3::X);
        for sign in [-1., 1.] {
            let at = pos.0 + sign * 0.6 * sideways;
            let position = if graph.path_finding_grid.has_vertex(tile_of(at)) {
                at
            } else {
                pos.0
            };
            spawn.write(SpawnAlien {
                enemy_def: Some(def.clone()),
                position,
                hunts,
                for_wave: false,
            });
            fx.write(SpawnFx::at(FxKind::BloodKill, pos.0).along(sideways * sign));
        }
        room -= 2;
        tracker.story_aliens = tracker.story_aliens.saturating_add(2);
        tracker.aliens_to_spawn = tracker.aliens_to_spawn.saturating_add(2);
    }
}

/// Carry leaping monsters forward.
pub fn lunge(
    time: Res<Time>,
    mut commands: Commands,
    mut leaping: Query<(Entity, &mut Lunging, &mut LinearVelocity)>,
) {
    for (entity, mut leap, mut velocity) in &mut leaping {
        leap.left -= time.delta_secs();
        if leap.left <= 0.0 {
            velocity.0 = Vec3::new(0.0, velocity.0.y, 0.0);
            commands.entity(entity).remove::<Lunging>();
            continue;
        }
        velocity.0 = Vec3::new(leap.velocity.x, velocity.0.y, leap.velocity.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_lethal_blow_can_release_a_pair() {
        use crate::gore::components::DamageDealt;
        for (kind, room, expected) in [
            (DamageKind::Ballistic, 2, 2),
            (DamageKind::Fire, 2, 0),
            (DamageKind::Blunt, 1, 0),
        ] {
            let mut app = App::new();
            let mut grid = pathfinding::grid::Grid::new(8, 8);
            grid.fill();
            app.add_message::<DamageDealt>()
                .add_message::<SpawnAlien>()
                .add_message::<SpawnFx>()
                .insert_resource(MapGraph {
                    path_finding_grid: grid,
                    occupied_tiles: default(),
                    goal: (0, 0),
                    path_reopened: false,
                    flow: default(),
                })
                .insert_resource(AlienCounter::new(room))
                .init_resource::<LevelTracker>()
                .add_systems(Update, split_on_death);
            let world = app.world_mut();
            let position = Vec3::new(3., 0., 3.);
            let target = world
                .spawn((
                    Position(position),
                    Hunter::default(),
                    Traits::new(
                        &[EnemyTrait::Split {
                            def: "defs/brood_shard.ron".into(),
                        }],
                        0,
                    ),
                ))
                .id();
            for kind in [kind, DamageKind::Ballistic] {
                world.write_message(DamageDealt {
                    target,
                    position,
                    kind,
                    amount: 50,
                    normal: Vec3::Z,
                    lethal: true,
                });
            }
            app.update();
            let world = app.world_mut();
            let children: Vec<_> = world
                .resource_mut::<Messages<SpawnAlien>>()
                .drain()
                .collect();
            assert_eq!(children.len(), expected);
            assert!(
                children
                    .iter()
                    .all(|c| c.hunts && !c.for_wave && c.position != position)
            );
            assert_eq!(
                world.resource::<LevelTracker>().story_aliens,
                expected as i32
            );
        }
    }

    #[test]
    fn a_blink_lands_near_its_prey_and_never_in_a_wall() {
        let prey = Vec2::new(10.0, 10.0);
        let mut traits = Traits::new(&[], 7);
        // Everything east of the prey is wall.
        let open = |at: Vec2| at.x < 10.0;
        let mut landed = 0;
        for _ in 0..50 {
            let mut rolls = || traits.next();
            if let Some(at) = blink_spot(prey, &mut rolls, &open) {
                landed += 1;
                let away = at.distance(prey);
                assert!(
                    open(at) && (BLINK_TO.0..=BLINK_TO.1).contains(&away),
                    "{at}"
                );
            }
        }
        assert!(landed > 40, "{landed} of 50 found a way through");
        assert_eq!(blink_spot(prey, &mut || 0.3, &|_| false), None);
    }

    #[test]
    fn a_wave_does_not_act_as_one() {
        let lunge = EnemyTrait::Lunge {
            range: 4.0,
            speed: 8.0,
            secs: 0.3,
            every: 3.0,
        };
        let waits: Vec<f32> = (1..6)
            .map(|seed| Traits::new(std::slice::from_ref(&lunge), seed).slots[0].wait)
            .collect();
        assert!(waits.iter().all(|w| (0.0..3.0).contains(w)), "{waits:?}");
        assert!(
            waits.windows(2).any(|w| (w[0] - w[1]).abs() > 0.1),
            "{waits:?}"
        );
    }
}
