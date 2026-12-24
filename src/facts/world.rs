//! Facts about places and particular things, for stories:
//!
//! - **Zones** (`MapFile::zones`, `[zones]` in a `.map`): `Entered.<zone>` (true once a
//!   player has stood in it), `PlayersIn.<zone>`, `EnemiesIn.<zone>`, `NeighboursIn.<zone>`.
//! - **Named things**: a placement with an `id` carries a [`StoryId`]; when it dies or is
//!   removed, `Destroyed.<id>` turns true. Stories can remove it (`Remove("<id>")`) and put
//!   things by it (`at: Named("<id>")`).
//! - **Kills per kind**: every enemy carries its [`EnemyKind`] (its def's file stem; the
//!   built-in alien is `Alien`), and each kill adds one to `Killed.<kind>`.

use bevy::prelude::*;

use super::actions::tile_of;
use crate::game_state::GameState;
use crate::general::components::Health;
use crate::general::components::map_components::Zone;
use crate::general::events::map_events::LoadMap;
use crate::general::systems::map_systems::TileDefinitions;
use crate::infestation::Neighbour;
use crate::physics::prelude::Position;
use crate::player::components::{Player, PlayerDead, PlayerSlot};
use crate::player_setup::state::MAX_PLAYERS;
use turbofacts::facts_resource::Facts;
use turbofacts::keys;

/// The name a story knows a placed thing by (`TilePlacement::id`).
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct StoryId(pub String);

/// What kind of enemy this is, for `Killed.<kind>`: its def's file stem, `Alien` for the
/// built-in one (a wave without an `enemy:`, `alien::enemy_defs::DEFAULT_ENEMY_DEF`).
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct EnemyKind(pub String);

impl EnemyKind {
    /// The built-in alien's kind.
    pub const BUILT_IN: &'static str = "Alien";

    /// The kind of an enemy spawned from `def` (`"defs/Brute.ron"` -> `Brute`).
    pub fn of_def(def: &str) -> Self {
        Self(kind_of(def))
    }
}

/// The kind name of an enemy def path: its file stem.
pub fn kind_of(def: &str) -> String {
    std::path::Path::new(def)
        .file_stem()
        .map_or_else(|| def.to_string(), |s| s.to_string_lossy().into_owned())
}

/// A kill already counted, so a corpse lying around isn't counted again.
#[derive(Component)]
struct KillCounted;

/// The current level's zones, in map coordinates.
#[derive(Resource, Default, Debug, Clone)]
pub struct LevelZones(pub Vec<Zone>, UVec2);

impl LevelZones {
    pub fn get(&self, name: &str) -> Option<&Zone> {
        self.0.iter().find(|z| z.name == name)
    }
}

/// Who is in each zone, by name: (players, enemies, neighbours).
pub fn zone_counts(
    zones: &[Zone],
    players: &[(i32, i32)],
    enemies: &[(i32, i32)],
    neighbours: &[(i32, i32)],
) -> Vec<(String, [i64; 3])> {
    let count = |zone: &Zone, at: &[(i32, i32)]| {
        i64::try_from(
            at.iter()
                .filter(|&&(x, y)| zone.area.contains(x, y))
                .count(),
        )
        .unwrap_or(i64::MAX)
    };
    zones
        .iter()
        .map(|z| {
            (
                z.name.clone(),
                [count(z, players), count(z, enemies), count(z, neighbours)],
            )
        })
        .collect()
}

/// Reflected so headless tests can observe actual travel during a quiet
/// approach, when enemy and component counts intentionally stay unchanged.
#[derive(Resource, Reflect, Default, PartialEq)]
#[reflect(Resource)]
#[type_path = "avs"]
struct PlayerTiles([(i32, i32); MAX_PLAYERS]);

pub struct WorldFactsPlugin;

impl Plugin for WorldFactsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LevelZones>()
            .init_resource::<PlayerTiles>()
            .register_type::<PlayerTiles>()
            .add_observer(destroyed_when_removed)
            .add_systems(
                Update,
                (
                    (learn_zones, zone_facts)
                        .chain()
                        .before(turbofacts::systems::check_stories::<super::StoryAction>),
                    destroyed_when_dead,
                    count_kills
                        .after(crate::general::damage::apply_damage)
                        .before(
                            crate::general::systems::health_monitor_system::health_monitor_system,
                        ),
                )
                    .run_if(in_state(GameState::InGame)),
            );
    }
}

/// The new level's zones, and their facts at zero so stories can wait on them from the start.
fn learn_zones(
    mut loads: MessageReader<LoadMap>,
    mut zones: ResMut<LevelZones>,
    mut facts: ResMut<Facts>,
) {
    for LoadMap { map } in loads.read() {
        zones.0.clone_from(&map.zones);
        zones.1 = UVec2::new(map.map_width as u32, map.map_height as u32);
        for zone in &zones.0 {
            facts.set_bool(&keys::entered(&zone.name), false);
            facts.set_int(&keys::players_in(&zone.name), 0);
            facts.set_int(&keys::enemies_in(&zone.name), 0);
            facts.set_int(&keys::neighbours_in(&zone.name), 0);
        }
    }
}

/// The map tile (map coordinates, not the padded grid) under `at`.
fn map_tile(at: Vec3, tiles: &TileDefinitions) -> Option<(i32, i32)> {
    let (col, row) = tile_of(at, tiles)?;
    Some((i32::try_from(col).ok()? - 1, i32::try_from(row).ok()? - 1))
}

#[allow(clippy::type_complexity)]
fn zone_facts(
    zones: Res<LevelZones>,
    tiles: Option<Res<TileDefinitions>>,
    players: Query<(&Position, Option<&PlayerSlot>), (With<Player>, Without<PlayerDead>)>,
    mut locations: ResMut<PlayerTiles>,
    mut tile_keys: Local<[[String; 2]; MAX_PLAYERS]>,
    enemies: Query<&Position, With<crate::alien::components::general::Alien>>,
    neighbours: Query<&Position, (With<Neighbour>, Without<crate::townsfolk::Indoors>)>,
    mut facts: ResMut<Facts>,
) {
    let Some(tiles) = tiles else { return };
    // One sample for both the live coordinates and latched zone entry.
    let mut by_slot = [(-1, -1); MAX_PLAYERS];
    let players: Vec<_> = players
        .iter()
        .filter_map(|(p, slot)| {
            let (x, y) = map_tile(p.0, &tiles)?;
            if x < 0 || y < 0 || x as u32 >= zones.1.x || y as u32 >= zones.1.y {
                return None;
            }
            if let Some(place) = slot.and_then(|s| by_slot.get_mut(s.0)) {
                *place = (x, y);
            }
            Some((x, y))
        })
        .collect();
    locations.set_if_neq(PlayerTiles(by_slot));
    for (i, (keys, (x, y))) in tile_keys.iter_mut().zip(by_slot).enumerate() {
        let [kx, ky] = keys;
        if kx.is_empty() {
            *kx = format!("PlayerTileX.{}", i + 1);
            *ky = format!("PlayerTileY.{}", i + 1);
        }
        for (k, value) in [(kx, i64::from(x)), (ky, i64::from(y))] {
            if facts.try_int(k) != Some(value) {
                facts.set_int(k, value);
            }
        }
    }
    if zones.0.is_empty() {
        return;
    }
    let on_map = |q: &mut dyn Iterator<Item = &Position>| -> Vec<(i32, i32)> {
        q.filter_map(|p| map_tile(p.0, &tiles)).collect()
    };

    let enemies = on_map(&mut enemies.iter());
    let neighbours = on_map(&mut neighbours.iter());
    for (name, [p, e, n]) in zone_counts(&zones.0, &players, &enemies, &neighbours) {
        for (key, value) in [
            (keys::players_in(&name), p),
            (keys::enemies_in(&name), e),
            (keys::neighbours_in(&name), n),
        ] {
            if facts.try_int(&key) != Some(value) {
                facts.set_int(&key, value);
            }
        }
        let entered = keys::entered(&name);
        if p > 0 && !facts.bool(&entered) {
            facts.set_bool(&entered, true);
        }
    }
}

fn destroyed_when_dead(
    named: Query<(&StoryId, &Health), Changed<Health>>,
    mut facts: ResMut<Facts>,
) {
    for (StoryId(id), health) in &named {
        let key = keys::destroyed(id);
        if health.is_dead() && !facts.bool(&key) {
            facts.set_bool(&key, true);
        }
    }
}

/// Removed (by a story, or despawned when it died): destroyed. A level being torn down
/// sets it too, but the facts are fresh for the next match.
fn destroyed_when_removed(
    remove: On<Remove<StoryId>>,
    named: Query<&StoryId>,
    facts: Option<ResMut<Facts>>,
) {
    let (Ok(StoryId(id)), Some(mut facts)) = (named.get(remove.event().entity), facts) else {
        return;
    };
    let key = keys::destroyed(id);
    if !facts.bool(&key) {
        facts.set_bool(&key, true);
    }
}

fn count_kills(
    mut commands: Commands,
    dying: Query<(Entity, &EnemyKind, &Health), Without<KillCounted>>,
    mut facts: ResMut<Facts>,
) {
    for (entity, EnemyKind(kind), health) in &dying {
        if health.is_dead() {
            facts.add_to_int(&keys::killed(kind), 1);
            commands.entity(entity).try_insert(KillCounted);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::general::components::map_components::Region;

    #[test]
    fn tile_facts_follow_slots_even_without_zones() {
        let mut app = App::new();
        app.init_resource::<Facts>()
            .init_resource::<PlayerTiles>()
            .insert_resource(TileDefinitions::new(1.0, 32.0, 9.5, 1.0))
            .insert_resource(LevelZones(vec![], UVec2::splat(80)))
            .add_systems(Update, zone_facts);
        let id = app
            .world_mut()
            .spawn((Player, PlayerSlot(1), Position(Vec3::new(75., 0., 6.))))
            .id();
        app.update();
        let facts = app.world().resource::<Facts>();
        assert_eq!(facts.int("PlayerTileX.1"), -1);
        assert_eq!(
            (facts.int("PlayerTileX.2"), facts.int("PlayerTileY.2")),
            (74, 5)
        );
        app.world_mut()
            .entity_mut(id)
            .insert(Position(Vec3::new(81., 0., 6.)));
        app.update();
        assert_eq!(app.world().resource::<Facts>().int("PlayerTileY.2"), -1);
    }

    #[test]
    fn zones_count_who_stands_in_them() {
        let zones = vec![
            Zone {
                name: "shed".into(),
                area: Region::new(2, 2, 3, 2),
            },
            Zone {
                name: "lawn".into(),
                area: Region::new(0, 0, 10, 10),
            },
        ];
        let counts = zone_counts(&zones, &[(2, 2), (4, 3), (5, 3)], &[(9, 9)], &[]);
        assert_eq!(counts[0], ("shed".to_string(), [2, 0, 0]));
        assert_eq!(counts[1], ("lawn".to_string(), [3, 1, 0]));
    }

    #[test]
    fn an_enemys_kind_is_its_defs_stem() {
        assert_eq!(EnemyKind::of_def("defs/Brute.ron").0, "Brute");
        assert_eq!(kind_of("defs/enemies/Spider Queen.ron"), "Spider Queen");
    }
}
