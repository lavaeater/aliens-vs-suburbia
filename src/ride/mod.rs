//! The ride (`docs/ride.md`): a level played from the roof of a car (`MapFile::ride`, the
//! `[ride]` section of a `.map`). The car drives a set route through the map by itself; the
//! players stand on it, look around and shoot. The map's `waves` come at it from up the
//! road and the side streets, over and over; the ones that get hold of the car slow it down,
//! the ones in front of it are run over. The level is won when the car gets there, and lost
//! as always, when nobody is left standing.
//!
//! With `RideRules::driven` a player drives instead (`wheel.rs`): their walk controls steer,
//! the others shoot, and arrows on the road show the route. The driver's Interact hands
//! the wheel to the next one along, and so does going down.
//!
//! The monsters are an infestation's hunters (`SpawnAlien { hunts: true }`), so they chase
//! by themselves. The players keep their bodies: each fixed step gives them the speed that
//! takes them to their seat, after everything else that moves them.

pub mod route;
pub mod wheel;

use bevy::app::RunFixedMainLoop;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::alien::components::general::{Alien, AlienCounter};
use crate::alien::traits::Lunging;
use crate::alien::wave_manager::WaveManager;
use crate::camera::components::{CameraShake, CameraTarget};
use crate::control::components::{CharacterControl, ControlCommand};
use crate::facts::messages::StoryEffect;
use crate::game_state::GameState;
use crate::game_state::score_keeper::{LevelState, LevelTracker};
use crate::general::components::CollisionLayer;
use crate::general::components::map_components::WaveDef;
use crate::general::damage::ApplyDamage;
use crate::general::events::map_events::{LoadMap, SpawnAlien};
use crate::general::resources::map_resources::MapGraph;
use crate::general::systems::ground_follow::{FollowsGround, follow_ground};
use crate::general::systems::map_systems::{TileDefinitions, map_loader};
use crate::gore::components::DamageKind;
use crate::infestation::hunters::tile_of;
use crate::map::ground::GroundHeight;
use crate::physics::prelude::{CollisionLayers, LinearVelocity, Position, TransformInterpolation};
use crate::player::components::{Player, PlayerDead, PlayerSlot};
use route::{Route, dragged};
use turbofacts::Facts;
use wheel::Car;

/// The car's size, of a model in metres: the characters are half a metre tall.
const CAR_SCALE: f32 = 0.5;
/// Where the players stand on it: across, up and forward, by player slot.
const SEATS: [Vec3; 4] = [
    Vec3::new(-0.24, 0.74, 0.12),
    Vec3::new(0.24, 0.74, -0.62),
    Vec3::new(0.24, 0.74, 0.12),
    Vec3::new(-0.24, 0.74, -0.62),
];
/// Further than this from their seat a player is put there outright: the start, a respawn.
const CATCH_UP: f32 = 2.0;
/// Seconds before it drives off: everybody is on, look around.
const IDLING: f32 = 4.0;
/// How fast it gets up to speed and brakes, in m/s².
const PULL: f32 = 2.5;
/// A monster this near the middle of the car has hold of it.
const HOLD: f32 = 1.25;
/// What being run over costs.
const RUN_OVER: i32 = 40;
/// How far up the road the monsters come from.
const AHEAD: (f32, f32) = (9.0, 17.0);
/// And how far off to the side of that, at most.
const ASIDE: f32 = 8.0;
/// Monsters this far from the car have lost it, and are taken away.
const LOST: f32 = 38.0;
const MAX_MONSTERS: i32 = 60;
/// How far out of the end of the route a driver may be and have made it.
const THERE: f32 = 4.0;
/// Off the road, this much slower.
const ON_GRASS: f32 = 0.7;
const ROAD_HALF_WIDTH: f32 = 3.5;
/// The arrows that show the way: how many, how far apart, and from where.
const ARROWS: usize = 4;
const ARROW_EVERY: f32 = 1.25;
const ARROW_FROM: f32 = 1.5;
/// How far ahead of the car the camera looks as well, and how much that counts (a player is 1).
const LOOK_AHEAD: f32 = 3.0;
const LOOK_WEIGHT: f32 = 1.0;

/// The level's car. Default (no route) on a level without one.
#[derive(Resource, Default)]
pub struct Ride {
    route: Route,
    top_speed: f32,
    waves: Vec<WaveDef>,
    /// The wave coming, how many of it have, and seconds to the next monster.
    wave: usize,
    sent: u32,
    next_in: f32,
    rng: u32,

    /// How far along the route the car is (with a driver: the nearest point of it).
    along: f32,
    car: Car,
    driven: bool,
    /// Who drives, by slot, where they want to go, and whether they held Interact.
    driver: usize,
    wish: Vec2,
    handing_over: bool,
    idled: f32,
    arrived: bool,
}

impl Ride {
    pub fn is_on(&self) -> bool {
        self.route.length() > 0.0
    }

    /// Put the car where the route is, `along`.
    fn follow_route(&mut self) {
        let (at, dir) = self.route.at(self.along);
        self.car = Car {
            at,
            dir,
            ..self.car
        };
    }

    /// Which way a driver should steer to follow the route (`--demo` and `--smoke`).
    pub fn way(&self) -> Vec2 {
        (self.route.at(self.along + 3.5).0 - self.car.at).normalize_or_zero()
    }

    /// In `[0, 1)`.
    const fn roll(&mut self) -> f32 {
        let mut x = self.rng | 1;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    /// The next monster's def, when one is due. The waves go round for as long as it takes.
    fn due(&mut self, dt: f32) -> Option<Option<String>> {
        self.next_in -= dt;
        if self.next_in > 0.0 {
            return None;
        }
        let wave = self.waves.get(self.wave)?;
        let def = (!wave.enemy_def.is_empty()).then(|| wave.enemy_def.clone());
        self.next_in = 60.0 / wave.spawn_rate_per_minute.max(1.0);
        self.sent = self.sent.saturating_add(1);
        if self.sent >= wave.count {
            self.sent = 0;
            self.wave = self
                .wave
                .saturating_add(1)
                .checked_rem(self.waves.len())
                .unwrap_or(0);
        }
        Some(def)
    }

    /// Somewhere `open` up the road or beside it, for a monster to come from.
    fn ambush(&mut self, open: &dyn Fn(Vec2) -> bool) -> Option<Vec2> {
        (0..10).find_map(|_| {
            let ahead = AHEAD.0 + self.roll() * (AHEAD.1 - AHEAD.0);
            let (on_road, dir) = self.route.at(self.along + ahead);
            let at = on_road + dir.perp() * (self.roll() * 2.0 - 1.0) * ASIDE;
            open(at).then_some(at)
        })
    }
}

#[derive(Component)]
pub struct RideCar;

/// A point up the road that the camera keeps in the picture.
#[derive(Component)]
pub struct LookAhead;

/// A player on the car: their feet are off the ground, and nothing on the way stops them.
#[derive(Component)]
pub struct Riding;

pub struct RidePlugin;

impl Plugin for RidePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ride>()
            .add_systems(
                Update,
                (
                    start_ride.after(map_loader),
                    send_monsters,
                    ride_facts,
                    show_way,
                )
                    .chain()
                    .run_if(in_state(GameState::InGame)),
            )
            .add_systems(
                RunFixedMainLoop,
                take_wheel
                    .in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop)
                    .run_if(in_state(GameState::InGame))
                    .run_if(|ride: Res<Ride>| ride.is_on() && ride.driven),
            )
            .add_systems(
                FixedUpdate,
                (drive, run_over, hold_on)
                    .chain()
                    .after(follow_ground)
                    .run_if(in_state(GameState::InGame))
                    .run_if(|ride: Res<Ride>| ride.is_on()),
            )
            .add_systems(OnExit(GameState::InGame), |mut ride: ResMut<Ride>| {
                *ride = Ride::default();
            });
    }
}

/// The car's place `along` the route: on the ground, tipped with the slope.
fn place(ride: &Ride, ground: &GroundHeight, tiles: &TileDefinitions) -> Transform {
    let Car { at, dir, .. } = ride.car;
    let height = |p: Vec2| tiles.floor_level + ground.height(p.x, p.y);
    let (front, back) = (height(at + dir), height(at - dir));
    let nose = Vec3::new(dir.x * 2.0, front - back, dir.y * 2.0);
    Transform::from_xyz(at.x, f32::midpoint(front, back), at.y)
        // The models drive along +Z.
        .looking_to(-nose, Vec3::Y)
        .with_scale(Vec3::splat(CAR_SCALE))
}

fn start_ride(
    mut loads: MessageReader<LoadMap>,
    mut ride: ResMut<Ride>,
    mut commands: Commands,
    old: Query<Entity, Or<(With<RideCar>, With<LookAhead>)>>,
    assets: Res<AssetServer>,
    ground: Res<GroundHeight>,
    tiles: Res<TileDefinitions>,
    mut waves: ResMut<WaveManager>,
    mut counter: ResMut<AlienCounter>,
) {
    for LoadMap { map } in loads.read() {
        for car in &old {
            commands.entity(car).despawn();
        }
        *ride = Ride::default();
        let Some(rules) = &map.ride else { continue };
        // Map coordinates: the game pads the map with a tile all round.
        let route = Route::new(
            rules
                .route
                .iter()
                .map(|&[x, y]| Vec2::new(x + 1.0, y + 1.0)),
        );
        *ride = Ride {
            route,
            top_speed: rules.speed,
            driven: rules.driven,
            waves: map.waves.clone(),
            next_in: IDLING,
            rng: (map.seed as u32) ^ 0x00CA_4A11,
            ..Ride::default()
        };
        ride.follow_route();
        info!("ride: {:.0} m at {} m/s", ride.route.length(), rules.speed);
        // The waves are the ride's to send, as with an infestation.
        *waves = WaveManager {
            waves: Vec::new(),
            ..WaveManager::default()
        };
        counter.max_count = MAX_MONSTERS;
        let ahead = place(&ride, &ground, &tiles).translation;
        commands.spawn((
            Name::new("Ride look-ahead"),
            LookAhead,
            CameraTarget {
                weight: LOOK_WEIGHT,
            },
            Transform::from_translation(ahead),
        ));
        commands
            .spawn((
                Name::new("Ride car"),
                RideCar,
                WorldAssetRoot(assets.load(format!("{}#Scene0", rules.car))),
                place(&ride, &ground, &tiles),
                TransformInterpolation,
            ))
            .with_children(|car| {
                for x in [-0.6, 0.6] {
                    car.spawn((
                        SpotLight {
                            color: Color::srgb(1.0, 0.93, 0.75),
                            intensity: 400_000.0,
                            range: 14.0,
                            outer_angle: 0.5,
                            inner_angle: 0.25,
                            ..default()
                        },
                        Transform::from_xyz(x, 0.75, 2.0)
                            .looking_to(Vec3::new(0.0, -0.12, 1.0), Vec3::Y),
                    ));
                }
            });
    }
}

#[allow(clippy::too_many_arguments)]
fn drive(
    time: Res<Time>,
    map_graph: Res<MapGraph>,
    mut shake: ResMut<CameraShake>,
    tracker: Res<LevelTracker>,
    ground: Res<GroundHeight>,
    tiles: Res<TileDefinitions>,
    mut ride: ResMut<Ride>,
    mut cars: Query<&mut Transform, With<RideCar>>,
    mut ahead: Query<&mut Transform, (With<LookAhead>, Without<RideCar>)>,
    monsters: Query<&Position, With<Alien>>,
    mut effects: MessageWriter<StoryEffect>,
) {
    let dt = time.delta_secs();
    let at = ride.car.at;
    let mut wanted = 0.0;
    if matches!(tracker.level_state, LevelState::InProgress) {
        ride.idled += dt;
        if ride.idled > IDLING && !ride.arrived {
            let hanging = monsters
                .iter()
                .filter(|p| p.0.xz().distance(at) < HOLD)
                .count();
            wanted = dragged(ride.top_speed, hanging);
        }
    }
    let end = ride.route.length();
    let there = if ride.driven {
        let off_road = ride.route.at(ride.along).0.distance(at) > ROAD_HALF_WIDTH;
        let top = wanted * if off_road { ON_GRASS } else { 1.0 };
        let open = |p: Vec2| open_ground(&map_graph, p);
        let (car, hit) = ride.car.step(ride.wish, top, dt, &open);
        ride.car = car;
        ride.along = ride.route.nearest(car.at);
        if hit {
            shake.add(0.35);
        }
        ride.route.at(end).0.distance(car.at) < THERE
    } else {
        ride.car.speed += (wanted - ride.car.speed).clamp(-PULL * dt * 2.0, PULL * dt);
        ride.along = (ride.along + ride.car.speed * dt).min(end);
        ride.follow_route();
        ride.along >= end
    };
    if there && !ride.arrived {
        ride.arrived = true;
        info!("ride: arrived");
        effects.write(StoryEffect {
            effect: "level_complete".into(),
        });
    }
    let to = place(&ride, &ground, &tiles);
    for mut car in &mut cars {
        *car = to;
    }
    for mut ahead in &mut ahead {
        ahead.translation = to.translation + (ride.car.dir * LOOK_AHEAD).extend(0.0).xzy();
    }
}

/// Monsters in front of the moving car are knocked out of its way, and hurt.
fn run_over(
    mut commands: Commands,
    ride: Res<Ride>,
    monsters: Query<(Entity, &Position), (With<Alien>, Without<Lunging>)>,
    players: Query<Entity, With<Player>>,
    mut damage: MessageWriter<ApplyDamage>,
) {
    let Car { at, dir, speed } = ride.car;
    if speed < 1.5 {
        return;
    }
    for (monster, position) in &monsters {
        let off = position.0.xz() - at;
        let (ahead, side) = (off.dot(dir), off.dot(dir.perp()));
        if !(0.6..1.5).contains(&ahead) || side.abs() > 0.65 {
            continue;
        }
        let throw = dir * speed * 1.4 + dir.perp() * side.signum() * 5.0;
        commands.entity(monster).try_insert(Lunging::knocked(throw));
        let mut hit = ApplyDamage::at(monster, RUN_OVER, DamageKind::Blunt, position.0)
            .along(throw.extend(0.0).xzy());
        if let Some(driver) = players.iter().next() {
            hit = hit.from(driver);
        }
        damage.write(hit);
    }
}

/// Every player to their seat, whatever else wanted to move them.
#[allow(clippy::type_complexity)]
fn hold_on(
    time: Res<Time>,
    mut commands: Commands,
    cars: Query<&Transform, With<RideCar>>,
    mut players: Query<
        (
            Entity,
            Option<&PlayerSlot>,
            &mut Position,
            &mut LinearVelocity,
            &mut CollisionLayers,
            Option<&mut CharacterControl>,
            Has<Riding>,
        ),
        (With<Player>, Without<RideCar>),
    >,
) {
    let dt = time.delta_secs();
    let Ok(car) = cars.single() else { return };
    if dt <= 0.0 {
        return;
    }
    for (player, slot, mut position, mut velocity, mut layers, control, riding) in &mut players {
        let seat = SEATS
            .get(slot.map_or(0, |s| s.0) % SEATS.len())
            .copied()
            .unwrap_or_default();
        // Seats are in metres on the car as it stands in the game; a player's body is half a
        // metre tall round its middle.
        let to = car.translation + car.rotation * seat + Vec3::Y * 0.25;
        if !riding {
            layers.filters.remove(CollisionLayer::ImpassableAll);
            layers.filters.remove(CollisionLayer::Floor);
            layers.filters.remove(CollisionLayer::Player);
            commands
                .entity(player)
                .insert(Riding)
                .remove::<FollowsGround>();
        }
        if position.0.distance(to) > CATCH_UP {
            position.0 = to;
        }
        velocity.0 = (to - position.0) / dt;
        // Standing, not walking on the spot.
        if let Some(mut control) = control
            && control.walk_direction != Vec3::ZERO
        {
            control.walk_direction = Vec3::ZERO;
        }
    }
}

/// Nothing stands on the tile there.
fn open_ground(map: &MapGraph, at: Vec2) -> bool {
    at.x >= 0.0
        && at.y >= 0.0
        && map
            .path_finding_grid
            .has_vertex(tile_of(Vec3::new(at.x, 0.0, at.y)))
}

/// The next of `up` (the slots of the players on their feet, in order) after `driver`.
fn next_driver(driver: usize, up: &[usize]) -> Option<usize> {
    up.iter()
        .find(|&&slot| slot > driver)
        .or_else(|| up.first())
        .copied()
}

/// Reads the driver's controls, before the fixed steps put everybody's feet still. With
/// others to do the shooting, the driver has their hands full.
pub fn take_wheel(
    mut ride: ResMut<Ride>,
    mut players: Query<(&PlayerSlot, &mut CharacterControl, Has<PlayerDead>), With<Player>>,
) {
    let mut up: Vec<usize> = players
        .iter()
        .filter(|(.., down)| !down)
        .map(|(slot, ..)| slot.0)
        .collect();
    up.sort_unstable();
    if !up.contains(&ride.driver) {
        ride.driver = next_driver(ride.driver, &up).unwrap_or(ride.driver);
        ride.handing_over = true;
    }
    ride.wish = Vec2::ZERO;
    let driver = ride.driver;
    let Some((_, mut control, _)) = players.iter_mut().find(|(slot, ..)| slot.0 == driver) else {
        return;
    };
    ride.wish = control.walk_direction.xz();
    if up.len() > 1 && control.triggers.contains(&ControlCommand::Throw) {
        control.triggers.remove(&ControlCommand::Throw);
    }
    // One press, one hand-over; with somebody down, Interact is for getting them up.
    let pressed = control.triggers.contains(&ControlCommand::Interact);
    let everyone_up = up.len() == players.iter().count();
    if pressed && !ride.handing_over && everyone_up {
        ride.driver = next_driver(driver, &up).unwrap_or(driver);
    }
    ride.handing_over = pressed;
}

/// An arrow on the road ahead.
#[derive(Component)]
struct WayArrow(usize);

/// Arrows along the route in front of a car with a driver.
fn show_way(
    time: Res<Time>,
    ride: Res<Ride>,
    ground: Res<GroundHeight>,
    tiles: Res<TileDefinitions>,
    mut commands: Commands,
    mut arrows: Query<(Entity, &WayArrow, &mut Transform)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if !ride.is_on() || !ride.driven || ride.arrived {
        for (arrow, ..) in &arrows {
            commands.entity(arrow).despawn();
        }
        return;
    }
    if arrows.is_empty() {
        let mesh = meshes.add(Triangle2d::new(
            Vec2::new(0.0, 0.55),
            Vec2::new(-0.24, -0.35),
            Vec2::new(0.24, -0.35),
        ));
        let material = materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.75, 0.1),
            unlit: true,
            cull_mode: None,
            ..default()
        });
        for i in 0..ARROWS {
            commands.spawn((
                Name::new("Way arrow"),
                WayArrow(i),
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                NotShadowCaster,
                Transform::from_scale(Vec3::ZERO),
            ));
        }
        return;
    }
    for (_, arrow, mut transform) in &mut arrows {
        // They stay put on the road while the car drives over them.
        let first = ((ride.along + ARROW_FROM) / ARROW_EVERY).ceil();
        let along = (first + arrow.0 as f32) * ARROW_EVERY;
        let (at, dir) = ride.route.at(along.min(ride.route.length()));
        let y = tiles.floor_level + ground.height(at.x, at.y) + 0.06;
        let pulse = 1.0 + 0.2 * (time.elapsed_secs() * 6.0 - arrow.0 as f32).sin();
        *transform = Transform::from_xyz(at.x, y, at.y)
            .with_rotation(
                ground.lie(at.x, at.y)
                    * Quat::from_rotation_y((-dir.x).atan2(-dir.y))
                    * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            )
            .with_scale(Vec3::splat(pulse));
    }
}

fn send_monsters(
    time: Res<Time>,
    tracker: Res<LevelTracker>,
    map_graph: Res<MapGraph>,
    ground: Res<GroundHeight>,
    tiles: Res<TileDefinitions>,
    mut ride: ResMut<Ride>,
    mut counter: ResMut<AlienCounter>,
    mut commands: Commands,
    monsters: Query<(Entity, &Position), With<Alien>>,
    mut spawn: MessageWriter<SpawnAlien>,
) {
    if !ride.is_on() || ride.arrived || !matches!(tracker.level_state, LevelState::InProgress) {
        return;
    }
    let car = ride.car.at;
    for (monster, position) in &monsters {
        if position.0.xz().distance(car) > LOST {
            commands.entity(monster).despawn();
            counter.count = counter.count.saturating_sub(1);
        }
    }
    let Some(enemy_def) = ride.due(time.delta_secs()) else {
        return;
    };
    if counter.count >= counter.max_count {
        return;
    }
    let open = |at: Vec2| open_ground(&map_graph, at);
    if let Some(at) = ride.ambush(&open) {
        let y = tiles.floor_level + ground.height(at.x, at.y) + 0.5;
        spawn.write(SpawnAlien {
            enemy_def,
            position: Vec3::new(at.x, y, at.y),
            hunts: true,
            for_wave: false,
        });
    }
}

/// The HUD line, and the level's aliens never all dead before the car is there.
fn ride_facts(
    ride: Res<Ride>,
    mut facts: ResMut<Facts>,
    mut tracker: ResMut<LevelTracker>,
    monsters: Query<(), With<Alien>>,
) {
    if !ride.is_on() {
        return;
    }
    let left = (ride.route.length() - ride.along).max(0.0) as i32;
    let line = if ride.driven {
        format!(
            "Get out of town: {left} m. Player {} drives, follow the arrows!",
            ride.driver + 1
        )
    } else {
        format!("Get out of town: {left} m. Shoot them off the car!")
    };
    if facts.try_text(crate::facts::keys::OBJECTIVE_TEXT) != Some(line.as_str()) {
        facts.set_text(crate::facts::keys::OBJECTIVE_TEXT, line);
    }
    tracker.aliens_to_spawn = tracker
        .aliens_killed
        .saturating_add(i32::try_from(monsters.iter().count()).unwrap_or(i32::MAX))
        // Far more than can die before this is counted again.
        .saturating_add(1000);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ride() -> Ride {
        let wave = |def: &str, count| WaveDef {
            enemy_def: def.into(),
            count,
            spawn_rate_per_minute: 60.0,
            ..WaveDef::default()
        };
        Ride {
            route: Route::new([Vec2::ZERO, Vec2::new(100.0, 0.0)]),
            waves: vec![wave("a", 2), wave("b", 1)],
            rng: 5,
            ..Ride::default()
        }
    }

    #[test]
    fn ride_hud_hides_defence_rules_and_restores_them_on_exit() {
        use crate::ui::spawn_ui::{
            HudAlienCount, HudAlienMeter, HudWaveInfo, match_hud_visibility,
        };
        let mut app = App::new();
        app.insert_resource(ride())
            .init_resource::<crate::infestation::Infestation>()
            .add_systems(Update, match_hud_visibility);
        let count = app.world_mut().spawn((Node::default(), HudAlienCount)).id();
        let meter = app.world_mut().spawn((Node::default(), HudAlienMeter)).id();
        let wave = app.world_mut().spawn((Node::default(), HudWaveInfo)).id();
        app.update();
        assert_eq!(
            app.world().get::<Node>(count).unwrap().display,
            Display::Flex
        );
        for id in [wave, meter] {
            assert_eq!(app.world().get::<Node>(id).unwrap().display, Display::None);
        }
        app.insert_resource(Ride::default());
        app.update();
        for id in [wave, meter] {
            assert_eq!(app.world().get::<Node>(id).unwrap().display, Display::Flex);
        }
    }

    #[test]
    fn the_salem_finale_is_drivable_on_the_composed_map() {
        let (map, _) =
            crate::map::text_format::load_level("assets/campaigns/gis/gis_06/gis_06.map").unwrap();
        let rules = map.ride.expect("the getaway SUV");
        assert!(rules.driven);
        assert!(std::path::Path::new("assets").join(&rules.car).is_file());
        let open = |p: Vec2| {
            let (x, y) = tile_of(p.extend(0.).xzy());
            x > 0
                && y > 0
                && map
                    .tiles
                    .get(y - 1)
                    .and_then(|row| row.get(x - 1))
                    .is_some_and(|&tile| crate::map::reach::enemy_passable(tile))
        };
        let route = Route::new(rules.route.iter().map(|&[x, y]| Vec2::new(x + 1., y + 1.)));
        let mut ride = Ride { route, ..default() };
        ride.follow_route();
        let end = ride.route.at(ride.route.length()).0;
        assert!(ride.route.length() > 300.);
        for _ in 0..(120 * 20) {
            ride.car = ride.car.step(ride.way(), rules.speed, 0.05, &open).0;
            ride.along = ride.route.nearest(ride.car.at);
            if ride.car.at.distance(end) < THERE {
                return;
            }
        }
        panic!("SUV stopped at {:?}, {} m along", ride.car, ride.along);
    }

    #[test]
    fn the_wheel_goes_round_those_on_their_feet() {
        assert_eq!(next_driver(0, &[0, 1, 3]), Some(1));
        assert_eq!(next_driver(1, &[0, 1, 3]), Some(3));
        assert_eq!(next_driver(3, &[0, 1, 3]), Some(0));
        assert_eq!(next_driver(2, &[]), None);
    }

    #[test]
    fn the_waves_go_round_until_it_gets_there() {
        let mut ride = ride();
        let came: String = (0..60).filter_map(|_| ride.due(0.1).flatten()).collect();
        assert!(came.starts_with("aabaab"), "{came}");
        assert_eq!(Ride::default().due(1.0), None, "no waves, no monsters");
    }

    #[test]
    fn a_heap_of_dead_monsters_does_not_win_the_level() {
        let mut app = App::new();
        app.insert_resource(ride())
            .init_resource::<Facts>()
            .init_resource::<LevelTracker>()
            .add_systems(Update, ride_facts);
        app.update();
        // A grenade: twenty at once, counted before the ride looks again.
        let tracker = app.world_mut().resource_mut::<LevelTracker>().into_inner();
        tracker.aliens_killed += 20;
        assert!(tracker.aliens_killed < tracker.aliens_to_spawn);
    }

    #[test]
    fn monsters_come_from_up_the_road_on_open_ground() {
        let mut ride = ride();
        ride.along = 20.0;
        for _ in 0..50 {
            let at = ride.ambush(&|at| at.y > 0.0).expect("half of it is open");
            assert!((20.0 + AHEAD.0 - 1.0..20.0 + AHEAD.1 + 1.0).contains(&at.x) && at.y > 0.0);
        }
        assert_eq!(ride.ambush(&|_| false), None);
    }
}
