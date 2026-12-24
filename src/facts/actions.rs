//! What a story can make happen in the game: [`StoryAction`], written in a story file as
//! `Act(..)` among its `consequences` (`Act(SpawnEnemies(def: "defs/Brute.ron", count: 3,
//! at: Players))`). `turbofacts` hands each one over as a `StoryAct<StoryAction>` message;
//! the systems here carry them out (music has its own, `music::game_music_plugin`, and so
//! do barks, `gore::barks::Say`). `--validate` checks every argument (`validate::stories`).
//!
//! Where things appear is a [`Place`]: a random alien spawn point, the goal, around the
//! players, a tile, a zone (`MapFile::zones`) or a named placement (`facts::world`).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::world::{LevelZones, StoryId};
use crate::assets::asset_definition::{AmmoKind, AssetDefinition, ItemKind, ModelType};
use crate::building::systems::ToWorldCoordinates;
use crate::camera::components::CameraShake;
use crate::game_state::GameState;
use crate::game_state::score_keeper::LevelTracker;
use crate::general::components::Health;
use crate::general::components::map_components::CurrentTile;
use crate::general::components::map_components::{AlienGoal, AlienSpawnPoint};
use crate::general::events::map_events::SpawnAlien;
use crate::general::resources::map_resources::MapGraph;
use crate::general::systems::coin_system::TeamWallet;
use crate::general::systems::lights_systems::LightingPreset;
use crate::general::systems::map_systems::TileDefinitions;
use crate::items::SpawnItem;
use crate::loot::{LootTables, scatter, unit_random};
use crate::map::ground::GroundHeight;
use crate::physics::prelude::Position;
use crate::player::components::{IsObstacle, Player, PlayerDead};
use crate::player::events::building_events::AddTile;
use turbofacts::facts_resource::Facts;
use turbofacts::keys;
use turbofacts::messages::{StoryAct, StoryEffect};

/// Something a story makes happen. In a story file: `Act(<variant>)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StoryAction {
    /// Replace a named resident in place after a short visible warning.
    Infect { id: String, def: String, delay: f32 },
    /// Enemies on top of the waves (an Enemy def; empty = the built-in alien). They count
    /// towards clearing the level like the waves' own. `hunt` sends them after the nearest
    /// player or neighbour instead of to the goal.
    SpawnEnemies {
        #[serde(default)]
        def: String,
        #[serde(default = "one")]
        count: u32,
        #[serde(default)]
        at: Place,
        #[serde(default)]
        hunt: bool,
    },
    /// An Item def dropped on the ground (a story letter, a med-kit, a gun on a table).
    DropItem {
        def: String,
        #[serde(default = "near_players")]
        at: Place,
    },
    /// A loot table (`assets/loot/<table>.ron`) rolled and spilled.
    DropLoot {
        table: String,
        #[serde(default = "near_players")]
        at: Place,
    },
    /// A Weapon def to every living player (picked up at their feet).
    GiveWeapon { def: String },
    /// Rounds of one kind to every living player.
    GiveAmmo { kind: AmmoKind, rounds: u32 },
    /// Coins into the team's wallet.
    GiveCoins(u32),
    /// Health back to every living player.
    Heal(u32),
    /// The countdown to the next wave ends now.
    NextWave,
    /// The sky: `Night`, `Dark` or `Day`.
    Lighting(LightingPreset),
    /// The band plays a mood until the next `Music`; `Game` hands it back to the game.
    Music(StoryMood),
    /// One musical hit, on the next beat or bar.
    Sting(StingKind),
    /// Screen shake, 0-1.
    Shake(f32),
    /// A line in the bark caption over the players.
    Bark(String),
    /// The placement named `id` goes (a barricade opens, a car is towed): its tile opens
    /// for walking and `Destroyed.<id>` turns true.
    Remove(String),
    /// The level is won on the spot (objectives or not).
    Win,
    /// The level is lost on the spot.
    Lose,
}

const fn one() -> u32 {
    1
}

const fn near_players() -> Place {
    Place::Players
}

/// Where a story puts something.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    /// A random alien spawn point (each thing its own pick).
    #[default]
    Spawn,
    /// The aliens' goal.
    Goal,
    /// Around the living players: enemies at a distance on open ground, things close by.
    Players,
    /// A tile, in map coordinates (as `[placements]` and the editors count them).
    Tile(i32, i32),
    /// A random open tile in a zone of the map (`[zones]`).
    Zone(String),
    /// By the placement named `id`.
    Named(String),
}

/// What the music does for a story.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoryMood {
    /// Back to the game's own reading of the fight.
    #[default]
    Game,
    Calm,
    Tense,
    Dread,
    Bright,
}

/// A one-off musical hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StingKind {
    /// Brass stab, on the bar.
    Fanfare,
    /// Dissonant hit.
    Alarm,
    /// Rising chime.
    Chime,
}

/// The sky the player chose, kept while a story's `Lighting` holds the sky, so it is not
/// saved as theirs (`retro::panel::save` skips while this is `Some`) and comes back when
/// the match ends.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoryLighting {
    pub players_own: Option<LightingPreset>,
}

/// The music a story asked for, read by `describe_game`. `Game` = none.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoryMusic(pub StoryMood);

pub struct StoryActionsPlugin;

impl Plugin for StoryActionsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StoryMusic>()
            .init_resource::<StoryLighting>()
            .add_systems(OnEnter(GameState::InGame), reset_story_music)
            .add_systems(OnExit(GameState::InGame), give_back_the_sky)
            .add_systems(
                Update,
                (
                    spawn_story_enemies,
                    (infect_residents, turn_residents).chain(),
                    drop_story_things,
                    team_actions,
                    remove_named,
                )
                    .after(turbofacts::systems::check_stories::<StoryAction>)
                    .run_if(in_state(GameState::InGame)),
            );
    }
}

fn reset_story_music(mut music: ResMut<StoryMusic>) {
    music.0 = StoryMood::Game;
}

/// The player's own sky back after a match whose stories changed it.
fn give_back_the_sky(mut story: ResMut<StoryLighting>, mut lighting: ResMut<LightingPreset>) {
    if let Some(own) = story.players_own.take() {
        *lighting = own;
    }
}

/// The positions a [`Place`] stands for, now.
#[derive(SystemParam)]
pub struct Places<'w, 's> {
    spawn_points: Query<'w, 's, &'static Position, With<AlienSpawnPoint>>,
    goals: Query<'w, 's, &'static Transform, With<AlienGoal>>,
    players: Query<'w, 's, &'static Position, (With<Player>, Without<PlayerDead>)>,
    named: Query<'w, 's, (&'static StoryId, &'static Transform)>,
    zones: Option<Res<'w, LevelZones>>,
    tiles: Option<Res<'w, TileDefinitions>>,
    ground: Option<Res<'w, GroundHeight>>,
    graph: Option<Res<'w, MapGraph>>,
}

/// How far from a player enemies spawn `at: Players`, in metres.
const AMBUSH_RANGE: (f32, f32) = (6.0, 9.0);
/// How far from a player things are dropped `at: Players`.
const DROP_RANGE: f32 = 1.2;

impl Places<'_, '_> {
    /// `n` spots for `place`. `ambush`: around the players means at a distance on open
    /// ground (enemies), not at their feet (things). Empty when the place has nothing in
    /// it (no spawn points, nobody alive).
    fn spots(&self, place: &Place, n: u32, ambush: bool, seed: &mut u32) -> Vec<Vec3> {
        let players: Vec<Vec3> = self.players.iter().map(|p| p.0).collect();
        let spawns: Vec<Vec3> = self.spawn_points.iter().map(|p| p.0).collect();
        let mut out = Vec::new();
        for i in 0..n {
            let spot = match place {
                Place::Spawn => pick(&spawns, seed),
                Place::Goal => self.goals.iter().next().map(|t| t.translation),
                Place::Tile(x, y) => self.tile_spot(*x, *y),
                Place::Zone(name) => self.zone_spot(name, seed),
                Place::Named(id) => self
                    .named
                    .iter()
                    .find(|(StoryId(named), _)| named == id)
                    .map(|(_, t)| {
                        // Beside it, not inside it.
                        let angle = unit_random(seed) * std::f32::consts::TAU;
                        t.translation + Vec3::new(angle.cos(), 0.0, angle.sin()) * DROP_RANGE
                    }),
                Place::Players => {
                    let Some(&player) = players.get(i as usize % players.len().max(1)) else {
                        continue;
                    };
                    if ambush {
                        self.ambush_spot(player, seed)
                            .or_else(|| pick(&spawns, seed))
                    } else {
                        let angle = unit_random(seed) * std::f32::consts::TAU;
                        Some(player + Vec3::new(angle.cos(), 0.0, angle.sin()) * DROP_RANGE)
                    }
                }
            };
            out.extend(spot);
        }
        out
    }

    /// A tile in map coordinates, on the ground.
    fn tile_spot(&self, x: i32, y: i32) -> Option<Vec3> {
        let tiles = self.tiles.as_ref()?;
        let padded = (usize::try_from(x + 1).ok()?, usize::try_from(y + 1).ok()?);
        let at = padded.to_world_coords(tiles) + Vec3::new(0.0, -tiles.wall_height, 0.0);
        let ground = self.ground.as_ref().map_or(0.0, |g| g.height(at.x, at.z));
        Some(at + Vec3::Y * ground)
    }

    /// A random open tile in the zone `name`; its middle when none is open.
    fn zone_spot(&self, name: &str, seed: &mut u32) -> Option<Vec3> {
        let area = self.zones.as_ref()?.get(name)?.area;
        let open = |x: i32, y: i32| {
            let padded = (usize::try_from(x + 1).ok()?, usize::try_from(y + 1).ok()?);
            Some(self.graph.as_ref()?.path_finding_grid.has_vertex(padded))
        };
        for _ in 0..16 {
            let x = area.x + (unit_random(seed) * area.width as f32) as i32;
            let y = area.y + (unit_random(seed) * area.height as f32) as i32;
            if open(x, y) == Some(true) {
                return self.tile_spot(x, y);
            }
        }
        self.tile_spot(area.x + area.width / 2, area.y + area.height / 2)
    }

    /// Somewhere open `AMBUSH_RANGE` from `player`.
    fn ambush_spot(&self, player: Vec3, seed: &mut u32) -> Option<Vec3> {
        let (tiles, graph) = (self.tiles.as_ref()?, self.graph.as_ref()?);
        for _ in 0..16 {
            let angle = unit_random(seed) * std::f32::consts::TAU;
            let range = AMBUSH_RANGE.0 + unit_random(seed) * (AMBUSH_RANGE.1 - AMBUSH_RANGE.0);
            let at = player + Vec3::new(angle.cos(), 0.0, angle.sin()) * range;
            let tile = tile_of(at, tiles)?;
            if graph.path_finding_grid.has_vertex(tile) {
                return Some(at);
            }
        }
        None
    }
}

/// The padded-grid tile under `at` (as `update_current_tile_system` reckons it).
pub fn tile_of(at: Vec3, tiles: &TileDefinitions) -> Option<(usize, usize)> {
    let col = (at.x + tiles.tile_width / 2.0) / tiles.tile_size;
    let row = (at.z + tiles.tile_width / 2.0) / tiles.tile_size;
    (col >= 0.0 && row >= 0.0).then_some((col as usize, row as usize))
}

fn pick(from: &[Vec3], seed: &mut u32) -> Option<Vec3> {
    if from.is_empty() {
        return None;
    }
    let i = (unit_random(seed) * from.len() as f32) as usize;
    from.get(i.min(from.len() - 1)).copied()
}

#[derive(Component)]
pub(crate) struct Infected {
    remaining: f32,
    def: String,
}

pub(crate) fn infect_residents(
    mut commands: Commands,
    mut acts: MessageReader<StoryAct<StoryAction>>,
    residents: Query<(Entity, &StoryId), With<crate::infestation::Neighbour>>,
) {
    for act in acts.read() {
        let StoryAction::Infect { id, def, delay } = &act.action else {
            continue;
        };
        if let Some((entity, _)) = residents.iter().find(|(_, name)| name.0 == *id) {
            commands.entity(entity).insert(Infected {
                remaining: *delay,
                def: def.clone(),
            });
        } else {
            warn!("missing resident {id} for infection");
        }
    }
}

pub(crate) fn turn_residents(
    mut commands: Commands,
    time: Res<Time>,
    mut residents: Query<(
        Entity,
        &mut Infected,
        &crate::physics::prelude::Position,
        &mut crate::infestation::hunters::CreatureAnim,
        &Health,
    )>,
    mut spawn: MessageWriter<SpawnAlien>,
    mut tracker: ResMut<LevelTracker>,
) {
    for (entity, mut infection, at, mut anim, health) in &mut residents {
        if health.is_dead() {
            continue;
        }
        infection.remaining -= time.delta_secs();
        if infection.remaining > 0.0 {
            anim.0 = crate::animation::animation_plugin::AnimationKey::Wave;
            continue;
        }
        // Despawn rather than deal damage. This must not award a kill or drop loot.
        commands.entity(entity).try_despawn();
        spawn.write(SpawnAlien {
            enemy_def: Some(infection.def.clone()),
            position: at.0,
            hunts: true,
            for_wave: false,
        });
        tracker.story_aliens = tracker.story_aliens.saturating_add(1);
        tracker.aliens_to_spawn = tracker.aliens_to_spawn.saturating_add(1);
    }
}

fn spawn_story_enemies(
    mut acts: MessageReader<StoryAct<StoryAction>>,
    places: Places,
    mut spawn: MessageWriter<SpawnAlien>,
    mut tracker: ResMut<LevelTracker>,
    mut seed: Local<u32>,
) {
    for act in acts.read() {
        let StoryAction::SpawnEnemies {
            def,
            count,
            at,
            hunt,
        } = &act.action
        else {
            continue;
        };
        let spots = places.spots(at, *count, true, &mut seed);
        if spots.is_empty() {
            warn!("story '{}': nowhere to spawn enemies {at:?}", act.story);
        }
        let spawned = i32::try_from(spots.len()).unwrap_or(i32::MAX);
        // Story enemies must die for the level to clear, like the waves' own.
        tracker.story_aliens = tracker.story_aliens.saturating_add(spawned);
        tracker.aliens_to_spawn = tracker.aliens_to_spawn.saturating_add(spawned);
        spawn.write_batch(spots.into_iter().map(|position| SpawnAlien {
            enemy_def: (!def.is_empty()).then(|| def.clone()),
            position,
            hunts: *hunt,
            for_wave: false,
        }));
    }
}

/// The item a def drops, if it is an Item def.
pub fn item_of(def: &str) -> Option<ItemKind> {
    match AssetDefinition::load_from_def_path(def)?.model_type {
        ModelType::Item(props) => Some(props.kind),
        _ => None,
    }
}

fn drop_story_things(
    mut acts: MessageReader<StoryAct<StoryAction>>,
    places: Places,
    tables: Option<Res<LootTables>>,
    mut items: MessageWriter<SpawnItem>,
    mut seed: Local<u32>,
) {
    for act in acts.read() {
        let (kind, at, ambush_free_drop) = match &act.action {
            StoryAction::DropItem { def, at } => {
                let Some(kind) = item_of(def) else {
                    warn!("story '{}': '{def}' is not an Item def", act.story);
                    continue;
                };
                (vec![(kind, 1)], at.clone(), false)
            }
            StoryAction::DropLoot { table, at } => {
                let Some(tables) = tables.as_ref() else {
                    continue;
                };
                (
                    tables.roll(table, &mut || unit_random(&mut seed)),
                    at.clone(),
                    false,
                )
            }
            StoryAction::GiveWeapon { def } => (
                vec![(ItemKind::WeaponPickup { def: def.clone() }, 1)],
                Place::Players,
                true,
            ),
            StoryAction::GiveAmmo { kind, rounds } => (
                vec![(
                    ItemKind::AmmoPickup {
                        kind: *kind,
                        rounds: *rounds,
                    },
                    1,
                )],
                Place::Players,
                true,
            ),
            _ => continue,
        };
        if ambush_free_drop {
            // One for everyone, right where they stand: picked up next frame.
            for player in places.players.iter() {
                items.write_batch(scatter(player.0, kind.clone(), 0));
            }
            continue;
        }
        let Some(origin) = places.spots(&at, 1, false, &mut seed).pop() else {
            warn!("story '{}': nowhere to drop {at:?}", act.story);
            continue;
        };
        items.write_batch(scatter(origin, kind, 0));
    }
}

/// `Remove(id)`: the named placement goes, and an obstacle's tile opens for walking.
fn remove_named(
    mut commands: Commands,
    mut acts: MessageReader<StoryAct<StoryAction>>,
    named: Query<(Entity, &StoryId, Option<&CurrentTile>, Has<IsObstacle>)>,
    mut open: MessageWriter<AddTile>,
) {
    for act in acts.read() {
        let StoryAction::Remove(id) = &act.action else {
            continue;
        };
        let mut found = false;
        for (entity, StoryId(named), tile, obstacle) in &named {
            if named != id {
                continue;
            }
            found = true;
            if obstacle && let Some(tile) = tile {
                open.write(AddTile(tile.tile));
            }
            commands.entity(entity).despawn();
        }
        if !found {
            warn!("story '{}': nothing named '{id}' to remove", act.story);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn team_actions(
    mut acts: MessageReader<StoryAct<StoryAction>>,
    mut wallet: ResMut<TeamWallet>,
    mut players: Query<&mut Health, (With<Player>, Without<PlayerDead>)>,
    waves: Option<ResMut<crate::alien::wave_manager::WaveManager>>,
    mut lighting: ResMut<LightingPreset>,
    mut story_lighting: ResMut<StoryLighting>,
    mut shake: ResMut<CameraShake>,
    mut facts: ResMut<Facts>,
    mut effects: MessageWriter<StoryEffect>,
    mut say: MessageWriter<crate::gore::barks::Say>,
) {
    let mut waves = waves;
    for act in acts.read() {
        match &act.action {
            StoryAction::GiveCoins(coins) => wallet.coins = wallet.coins.saturating_add(*coins),
            StoryAction::Heal(amount) => {
                let amount = i32::try_from(*amount).unwrap_or(i32::MAX);
                for mut health in &mut players {
                    health.heal(amount);
                }
            }
            StoryAction::NextWave => {
                if let Some(waves) = waves.as_mut()
                    && !waves.spawning
                {
                    waves.wave_timer = 0.0;
                }
            }
            StoryAction::Lighting(preset) => {
                story_lighting.players_own.get_or_insert(*lighting);
                *lighting = *preset;
            }
            StoryAction::Shake(amount) => shake.add(*amount),
            StoryAction::Bark(line) => {
                say.write(crate::gore::barks::Say(line.clone()));
            }
            StoryAction::Win => {
                facts.set_bool(keys::OBJECTIVES_DONE, true);
                facts.set_bool(keys::LEVEL_COMPLETE, true);
            }
            StoryAction::Lose => {
                facts.set_bool(keys::LEVEL_FAILED, true);
                effects.write(StoryEffect {
                    effect: "level_failed".into(),
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::GameStory;

    #[test]
    fn actions_read_from_a_story_file() {
        let stories: Vec<GameStory> = turbofacts::persistence::stories_from_ron(
            r#"[(
                name: "ambush",
                rules: [(criteria: [IntCmp(key: "LevelSeconds", op: Ge, value: 30)])],
                consequences: [
                    Act(SpawnEnemies(def: "defs/clatter_mouth.ron", count: 3, at: Players)),
                    Act(SpawnEnemies()),
                    Act(DropItem(def: "defs/story_letter.ron", at: Tile(4, 5))),
                    Act(DropLoot(table: "trash_bag")),
                    Act(GiveWeapon(def: "defs/Shotgun.ron")),
                    Act(GiveAmmo(kind: Shells, rounds: 12)),
                    Act(GiveCoins(50)),
                    Act(Heal(25)),
                    Act(NextWave),
                    Act(Lighting(Day)),
                    Act(Music(Dread)),
                    Act(Sting(Fanfare)),
                    Act(Shake(0.5)),
                    Act(Bark("Incoming!")),
                    Act(Win),
                    Act(Lose),
                    Emit(effect: "crawl:x"),
                ],
            )]"#,
        )
        .unwrap();
        let consequences = &stories[0].consequences;
        assert_eq!(consequences.len(), 17);
        assert_eq!(
            consequences[1],
            turbofacts::Consequence::Act(StoryAction::SpawnEnemies {
                def: String::new(),
                count: 1,
                at: Place::Spawn,
                hunt: false,
            })
        );
        assert_eq!(
            consequences[3],
            turbofacts::Consequence::Act(StoryAction::DropLoot {
                table: "trash_bag".into(),
                at: Place::Players,
            })
        );
    }

    #[test]
    fn story_enemies_spawn_at_the_spawn_points_and_count_towards_the_level() {
        let mut app = App::new();
        app.add_message::<StoryAct<StoryAction>>()
            .add_message::<SpawnAlien>()
            .init_resource::<LevelTracker>()
            .add_systems(Update, spawn_story_enemies);
        app.world_mut().spawn((
            Position(Vec3::new(4.0, 0.0, 2.0)),
            AlienSpawnPoint::new(0.0),
        ));
        let before = app.world().resource::<LevelTracker>().aliens_to_spawn;
        app.world_mut().write_message(StoryAct {
            story: "ambush".into(),
            action: StoryAction::SpawnEnemies {
                def: "defs/clatter_mouth.ron".into(),
                count: 2,
                at: Place::Spawn,
                hunt: false,
            },
        });
        app.update();

        let spawned: Vec<SpawnAlien> = app
            .world()
            .resource::<Messages<SpawnAlien>>()
            .iter_current_update_messages()
            .cloned()
            .collect();
        assert_eq!(spawned.len(), 2);
        assert!(
            spawned
                .iter()
                .all(|s| !s.for_wave && s.position == Vec3::new(4.0, 0.0, 2.0))
        );
        assert_eq!(
            spawned[0].enemy_def.as_deref(),
            Some("defs/clatter_mouth.ron")
        );
        let tracker = app.world().resource::<LevelTracker>();
        assert_eq!(tracker.story_aliens, 2);
        assert_eq!(tracker.aliens_to_spawn, before + 2);
    }

    #[test]
    fn a_story_sky_is_not_the_players_and_goes_back_after_the_match() {
        let mut app = App::new();
        app.add_message::<StoryAct<StoryAction>>()
            .add_message::<StoryEffect>()
            .add_message::<crate::gore::barks::Say>()
            .init_resource::<TeamWallet>()
            .init_resource::<CameraShake>()
            .init_resource::<Facts>()
            .init_resource::<StoryLighting>()
            .insert_resource(LightingPreset::Night)
            .add_systems(Update, team_actions);
        for sky in [LightingPreset::Day, LightingPreset::Dark] {
            app.world_mut().write_message(StoryAct {
                story: "s".into(),
                action: StoryAction::Lighting(sky),
            });
            app.update();
        }
        assert_eq!(
            *app.world().resource::<LightingPreset>(),
            LightingPreset::Dark
        );
        assert_eq!(
            app.world().resource::<StoryLighting>().players_own,
            Some(LightingPreset::Night)
        );
        app.world_mut()
            .run_system_cached(give_back_the_sky)
            .unwrap();
        assert_eq!(
            *app.world().resource::<LightingPreset>(),
            LightingPreset::Night
        );
        assert_eq!(app.world().resource::<StoryLighting>().players_own, None);
    }

    #[test]
    fn tiles_under_a_spot_count_from_the_padded_grid() {
        let tiles = TileDefinitions::new(2.0, 32.0, 16.0, 1.0);
        let at = (3usize, 4usize).to_world_coords(&tiles);
        assert_eq!(tile_of(at, &tiles), Some((3, 4)));
        assert_eq!(tile_of(Vec3::new(-50.0, 0.0, 0.0), &tiles), None);
    }
}
