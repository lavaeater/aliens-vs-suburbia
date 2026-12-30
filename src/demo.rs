//! --demo plays one level repeatedly. The tree chooses what to do on fixed
//! ticks. Steering and trigger pulls go through the player's usual input path.
use bevy::prelude::*;
use bevy_behave::prelude::*;
use leafwing_input_manager::prelude::ActionState;
use pathfinding::grid::Grid;

use crate::ai::flow_field::{FlowField, Step, Tile};
use crate::ai::player_route::Route;
use crate::alien::components::general::Alien;
use crate::campaign::{Campaign, Intermission};
use crate::control::bindings::PlayerAction;
use crate::control::gamepad_input::InputGamepad;
use crate::control::mouse_aim::mouse_aim;
use crate::control::player_input::{gate_player_input, player_input};
use crate::game_state::{GameState, PauseState};
use crate::general::components::Health;
use crate::general::systems::{coin_system::TeamWallet, dynamic_movement_system::dynamic_movement};
use crate::infestation::{Spawner, hunters::tile_of};
use crate::physics::prelude::Position;
use crate::player::ammo::AmmoPouch;
use crate::player::components::{AutoAim, Player, PlayerDead, PlayerSlot};
use crate::player::systems::{equip::EquippedWeapon, shoot::Weapon};
use crate::settings::resources::GameSettings;

pub struct DemoPlugin;

#[derive(Resource, Default)]
pub struct Demo {
    level: usize,
    elapsed: f32,
    patrol: Option<Patrol>,
}

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Demo>()
            .add_observer(choose)
            .add_systems(
                OnEnter(GameState::InGame),
                begin.run_if(resource_exists::<Demo>),
            )
            .add_systems(
                Update,
                (attach, watchdog)
                    .run_if(resource_exists::<Demo>)
                    .run_if(in_state(PauseState::Running)),
            )
            .add_systems(
                Update,
                read_dialogue
                    .run_if(resource_exists::<Demo>)
                    .run_if(in_state(PauseState::Cutscene)),
            )
            .add_systems(
                PreUpdate,
                (
                    drive.after(gate_player_input).before(player_input),
                    aim.after(mouse_aim).before(dynamic_movement),
                )
                    .run_if(resource_exists::<Demo>)
                    .run_if(in_state(PauseState::Running)),
            )
            .add_systems(
                OnTransition {
                    exited: GameState::Intermission,
                    entered: GameState::InGame,
                },
                rewind.run_if(resource_exists::<Demo>),
            );
        for exited in [GameState::InGame, GameState::Intermission] {
            app.add_systems(
                OnTransition {
                    exited,
                    entered: GameState::Menu,
                },
                |mut commands: Commands| {
                    commands.remove_resource::<Demo>();
                },
            );
        }
    }
}

// Modal story pages pause virtual time. Leave the automatic flyby call alone.
fn read_dialogue(
    time: Res<Time<Real>>,
    mut reading: Local<f32>,
    mut advance: MessageWriter<lava_ui_builder::crawl::AdvanceCrawl>,
) {
    *reading += time.delta_secs();
    if *reading >= 4. {
        advance.write(lava_ui_builder::crawl::AdvanceCrawl);
        *reading = 0.;
    }
}

fn begin(mut demo: ResMut<Demo>, campaign: Res<Campaign>) {
    demo.level = campaign.current;
    demo.elapsed = 0.;
    demo.patrol = None;
    info!("demo: starting {}", campaign.progress());
}

fn rewind(demo: Res<Demo>, mut campaign: ResMut<Campaign>, mut wallet: ResMut<TeamWallet>) {
    campaign.current = demo.level;
    campaign.intro_seen = false;
    campaign.memory.clear();
    wallet.coins = 0;
}

// A blocked path or an exhausted loadout must not strand an unattended display.
// Go through normal match teardown without awarding a win.
fn watchdog(
    mut demo: ResMut<Demo>,
    time: Res<Time>,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    demo.elapsed += time.delta_secs();
    if demo.elapsed >= 180. {
        info!("demo: time limit reached, replaying");
        commands.insert_resource(Intermission::Retry);
        next.set(GameState::Intermission);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Task {
    Defend,
    Follow,
    DestroyNest,
    Hunt,
    Wait,
}

fn strategy() -> Tree<Behave> {
    behave! {
        Behave::Forever => {
            Behave::Fallback => {
                Behave::trigger(Task::Defend),
                Behave::trigger(Task::Follow),
                Behave::trigger(Task::DestroyNest),
                Behave::trigger(Task::Hunt),
                Behave::trigger(Task::Wait),
            }
        }
    }
}

#[derive(Component, Default)]
struct Pilot {
    intent: Option<(Task, Option<Entity>)>,
    direction: Vec2,
    goal: Option<Tile>,
    path: FlowField,
}

fn attach(mut commands: Commands, players: Query<Entity, (With<Player>, Without<Pilot>)>) {
    for id in &players {
        commands
            .entity(id)
            .insert(Pilot::default())
            .insert_if_new(ActionState::<PlayerAction>::default())
            .with_child((Name::new("Demo player"), BehaveTree::new(strategy())));
    }
}

#[allow(clippy::type_complexity)]
fn choose(
    event: On<BehaveTrigger<Task>>,
    mut commands: Commands,
    route: Res<Route>,
    mut players: Query<(&Position, &mut Pilot), Without<PlayerDead>>,
    targets: Query<
        (Entity, &Position, &Health, Has<Spawner>),
        (
            Or<(With<Alien>, With<Spawner>)>,
            Without<crate::alien::mimic::Disguised>,
        ),
    >,
) {
    let ctx = event.ctx();
    let Ok((pos, mut pilot)) = players.get_mut(ctx.target_entity()) else {
        commands.trigger(ctx.failure());
        return;
    };
    let task = *event.inner();
    let here = pos.0.xz();
    let target = match task {
        Task::Follow if route.goal.is_some() => Some(None),
        Task::Follow => None,
        Task::Wait => Some(None),
        _ => targets
            .iter()
            .filter(|(_, p, h, nest)| {
                !h.is_dead()
                    && *nest == (task == Task::DestroyNest)
                    && (task != Task::Defend
                        || (here.distance_squared(p.0.xz()) <= 64.
                            && clear(&route.grid, here, p.0.xz(), 0.)))
            })
            .min_by_key(|(_, p, _, _)| here.distance_squared(p.0.xz()).to_bits())
            .map(|(id, ..)| Some(id)),
    };
    if let Some(target) = target {
        if pilot.intent != Some((task, target)) {
            info!("demo: {task:?} at {here:.1}");
            pilot.intent = Some((task, target));
        }
        commands.trigger(ctx.success());
    } else {
        commands.trigger(ctx.failure());
    }
}

fn tile(point: Vec2) -> Tile {
    tile_of(Vec3::new(point.x, 0., point.y))
}
fn centre((x, z): Tile) -> Vec2 {
    Vec2::new(x as f32, z as f32)
}

// Check the width of the body while cutting corners. For shots use a thin ray.
fn clear(grid: &Grid, from: Vec2, to: Vec2, radius: f32) -> bool {
    let steps = (from.distance(to) * 5.).ceil().max(1.) as u32;
    (0..=steps).all(|i| {
        let p = from.lerp(to, i as f32 / steps as f32);
        [
            Vec2::ONE,
            Vec2::NEG_ONE,
            Vec2::new(1., -1.),
            Vec2::new(-1., 1.),
        ]
        .iter()
        .all(|d| grid.has_vertex(tile(p + *d * radius)))
    })
}

fn steer(grid: &Grid, field: &FlowField, here: Vec2) -> Vec2 {
    let mut at = tile(here);
    let mut target = centre(at);
    for _ in 0..4 {
        let Step::Towards(next) = field.step_from(at) else {
            break;
        };
        if !clear(grid, here, centre(next), 0.22) {
            break;
        }
        target = centre(next);
        at = next;
    }
    (target - here).clamp_length_max(0.35) / 0.35
}

// Start the clock when the squad can move, independent of the campaign flyby.
struct Patrol {
    started: f32,
    rally: FlowField,
    scouts: Vec<FlowField>,
}

impl Patrol {
    fn new(grid: &Grid, home: Tile, count: usize, started: f32) -> Self {
        let rally = FlowField::build(grid, home);
        let scouts = (0..count)
            .map(|i| {
                let heading = Vec2::from_angle(std::f32::consts::TAU * i as f32 / count as f32);
                let target = centre(home) + heading * 9.;
                let goal = grid
                    .iter()
                    .filter(|&p| rally.steps(p).is_some_and(|steps| steps <= 12))
                    .min_by_key(|&p| centre(p).distance_squared(target).to_bits())
                    .unwrap_or(home);
                FlowField::build(grid, goal)
            })
            .collect();
        Self {
            started,
            rally,
            scouts,
        }
    }

    fn field(&self, slot: usize, now: f32) -> Option<&FlowField> {
        let age = now - self.started;
        if age < 1.5 || (7.0..13.0).contains(&age) {
            Some(&self.rally)
        } else if age < 7.0 {
            self.scouts.get(slot)
        } else {
            None
        }
    }
}

#[allow(clippy::type_complexity)]
fn drive(
    mut demo: ResMut<Demo>,
    ride: Res<crate::ride::Ride>,
    settings: Res<GameSettings>,
    route: Res<Route>,
    mut players: Query<
        (
            &Position,
            &mut Pilot,
            &PlayerSlot,
            &mut ActionState<PlayerAction>,
            Option<&EquippedWeapon>,
            &AmmoPouch,
        ),
        Without<PlayerDead>,
    >,
    targets: Query<(&Position, &Health), Or<(With<Alien>, With<Spawner>)>>,
    weapons: Query<&Weapon>,
) {
    let now = demo.elapsed;
    if demo.patrol.is_none()
        && !ride.is_on()
        && players.iter().count() > 1
        && let Some((pos, ..)) = players.iter().min_by_key(|p| p.2.0)
        && route.grid.has_vertex(tile(pos.0.xz()))
    {
        demo.patrol = Some(Patrol::new(
            &route.grid,
            tile(pos.0.xz()),
            players.iter().count(),
            now,
        ));
    }
    for (pos, mut pilot, slot, mut input, equipped, pouch) in &mut players {
        input.reset_all();
        let here = pos.0.xz();
        let mut walk = Vec2::ZERO;
        let mut shooting = false;
        let gun = equipped.and_then(|eq| weapons.get(eq.0).ok());
        if let Some((task, target)) = pilot.intent {
            if task == Task::Follow && route.goal.is_some() {
                walk = steer(&route.grid, &route.field, here);
            } else if let Some(id) = target
                && let Ok((at, health)) = targets.get(id)
                && !health.is_dead()
            {
                let there = at.0.xz();
                let delta = there - here;
                let distance = delta.length();
                pilot.direction = delta.normalize_or_zero();
                let visible = distance < 10. && clear(&route.grid, here, there, 0.);
                shooting = visible;
                if !ride.is_on() && visible && distance < 2.5 && task != Task::DestroyNest {
                    let away = -pilot.direction;
                    if clear(&route.grid, here, here + away, 0.22) {
                        walk = away;
                    }
                } else if !ride.is_on() && (!visible || distance > 5.) {
                    let goal = tile(there);
                    if pilot.goal != Some(goal) {
                        pilot.path = FlowField::build(&route.grid, goal);
                        pilot.goal = Some(goal);
                    }
                    walk = steer(&route.grid, &pilot.path, here);
                }
            }
        }
        // Aim independently. Chasing a hunter would steer the SUV off the road.
        if ride.is_on() {
            walk = ride.way();
        } else if let Some(field) = demo.patrol.as_ref().and_then(|p| p.field(slot.0, now)) {
            walk = steer(&route.grid, field, here);
        }
        if !shooting && walk != Vec2::ZERO {
            pilot.direction = walk.normalize();
        }
        let local = Quat::from_rotation_y(-settings.yaw_degrees.to_radians())
            * Vec3::new(walk.x, 0., walk.y);
        input.set_axis_pair(&PlayerAction::Move, Vec2::new(local.x, -local.z));
        if let Some(gun) = gun
            && gun.reloading.is_none()
        {
            if gun.uses_ammo() && gun.rounds_in_mag == 0 && pouch.rounds(gun.ammo) == 0 {
                input.press(&PlayerAction::NextWeapon);
            } else if gun.uses_ammo()
                && (gun.rounds_in_mag == 0 || (!shooting && gun.rounds_in_mag < gun.magazine / 2))
            {
                input.press(&PlayerAction::Reload);
            } else if shooting && (gun.auto || !gun.was_firing) {
                input.press(&PlayerAction::Fire);
            }
        }
    }
}

fn aim(mut players: Query<(&Pilot, &mut AutoAim, Option<&mut InputGamepad>), Without<PlayerDead>>) {
    for (pilot, mut aim, pad) in &mut players {
        if let Some(mut pad) = pad {
            pad.aim_active = true;
        }
        let dir = pilot.direction;
        if dir != Vec2::ZERO {
            aim.0 = Vec3::new(dir.x, 0., dir.y);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    #[test]
    fn four_scouts_separate_then_regroup_before_resuming_the_story() {
        let (map, _) =
            crate::map::text_format::load_level("assets/campaigns/gis/map_01/map_01.map").unwrap();
        let grid = crate::ai::player_route::walkable(&map.tiles);
        let patrol = Patrol::new(&grid, (43, 41), 4, 0.);
        let home = Vec2::new(43., 41.);
        let mut positions = [home; 4];
        for tick in 0..260 {
            for (slot, here) in positions.iter_mut().enumerate() {
                let field = patrol.field(slot, tick as f32 / 20.).unwrap();
                *here += steer(&grid, field, *here) * 0.15;
                assert!(grid.has_vertex(tile(*here)));
            }
            if tick == 135 {
                assert!(positions.iter().any(|p| p.distance(home) > 6.));
            }
        }
        assert!(positions.iter().all(|p| p.distance(home) < 0.5));
        assert!(patrol.field(0, 13.).is_none());
    }

    #[test]
    fn tree_defends_then_resumes_the_objective_and_cleans_up() {
        assert!(BehaveTree::verify(&strategy()));
        let mut grid = Grid::new(20, 20);
        grid.fill();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, BehavePlugin::default()))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                0.05,
            )))
            .insert_resource(Route {
                grid,
                goal: Some((12, 12)),
                ..default()
            })
            .add_observer(choose)
            .add_systems(Update, attach);
        let player = app
            .world_mut()
            .spawn((Player, Position(Vec3::splat(2.))))
            .id();
        let enemy = app
            .world_mut()
            .spawn((Alien, Position(Vec3::splat(15.)), Health::full(20)))
            .id();
        let nest = app
            .world_mut()
            .spawn((
                Spawner::new(vec![]),
                Position(Vec3::splat(12.)),
                Health::full(40),
            ))
            .id();
        let check = |app: &mut App, task, target| {
            for _ in 0..10 {
                app.update();
            }
            assert_eq!(
                app.world().get::<Pilot>(player).unwrap().intent,
                Some((task, target))
            );
        };
        check(&mut app, Task::Follow, None);
        app.world_mut()
            .entity_mut(enemy)
            .insert(Position(Vec3::splat(4.)));
        check(&mut app, Task::Defend, Some(enemy));
        app.world_mut()
            .entity_mut(enemy)
            .insert(Position(Vec3::splat(15.)));
        check(&mut app, Task::Follow, None);
        app.world_mut().resource_mut::<Route>().goal = None;
        check(&mut app, Task::DestroyNest, Some(nest));
        app.world_mut().despawn(nest);
        check(&mut app, Task::Hunt, Some(enemy));
        app.world_mut().despawn(enemy);
        check(&mut app, Task::Wait, None);
    }

    #[test]
    fn steering_reaches_salem_on_different_frame_rates() {
        let (map, _) =
            crate::map::text_format::load_level("assets/campaigns/gis/map_01/map_01.map").unwrap();
        let grid = crate::ai::player_route::walkable(&map.tiles);
        let field = FlowField::build(&grid, (75, 6));
        for fps in [15, 30, 60, 144] {
            let mut here = Vec2::new(43., 41.);
            for _ in 0..fps * 40 {
                let step = steer(&grid, &field, here);
                assert!(step.length() <= 1.001);
                here += step * (3. / fps as f32);
                assert!(grid.has_vertex(tile(here)));
                if tile(here) == (75, 6) {
                    break;
                }
            }
            assert_eq!(tile(here), (75, 6), "at {fps} fps stopped at {here}");
        }
    }

    #[test]
    fn replay_resets_the_selected_level_and_coins() {
        let mut app = App::new();
        app.insert_resource(Demo {
            patrol: None,
            level: 1,
            elapsed: 100.,
        })
        .insert_resource(Campaign {
            current: 2,
            intro_seen: true,
            ..default()
        })
        .insert_resource(TeamWallet { coins: 103 })
        .add_systems(Update, rewind);
        app.update();
        let campaign = app.world().resource::<Campaign>();
        assert_eq!(campaign.current, 1);
        assert!(!campaign.intro_seen);
        assert_eq!(app.world().resource::<TeamWallet>().coins, 0);
    }
}
