//! Wires the facts engine into the live game (turbofacts steps 7-8): activates the base
//! stories on entering [`GameState::InGame`] plus the loaded map's own (`MapFile::stories`),
//! mirrors ECS world state into facts each frame (the analog of Kotlin's `FactSystem`),
//! records story items picked up (`ItemFound.<id>`), and logs story effects so the signal
//! path is observable. Story crawls hang off the effects (`crate::crawl`).

use bevy::app::{App, Plugin};
use bevy::prelude::{
    Has, IntoScheduleConfigs, MessageReader, OnEnter, OnExit, Query, Reflect, Res, ResMut,
    Resource, Time, Update, With, in_state,
};

use crate::assets::asset_definition::ItemKind;
use crate::general::events::map_events::LoadMap;
use crate::items::ItemPickedUp;

use crate::alien::components::general::Alien;
use crate::alien::wave_manager::WaveManager;
use crate::game_state::GameState;
use crate::game_state::score_keeper::{LevelTracker, Score};
use crate::general::components::Health;
use crate::general::systems::coin_system::TeamWallet;
use crate::player::components::{Player, PlayerDead};
use crate::player::systems::death_revive::RespawnQueue;

use super::{GameStoryStore as StoryStore, StoryAction, load_game_stories};
use turbofacts::facts_resource::Facts;
use turbofacts::keys;
use turbofacts::messages::{StoryAct, StoryEffect, StoryFired};
use turbofacts::stories;
use turbofacts::systems::check_stories;

/// Registers story activation, the derived-fact systems, and effect logging.
pub struct FactsGameIntegrationPlugin;

impl Plugin for FactsGameIntegrationPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            super::StoryPanelPlugin,
            super::StoryActionsPlugin,
            super::WorldFactsPlugin,
        ))
        .init_resource::<LevelClock>()
        .add_systems(OnEnter(GameState::InGame), activate_stories)
        .add_systems(OnExit(GameState::InGame), deactivate_stories)
        .add_systems(
            Update,
            (
                // Before the first check, so a map story sees the level start like
                // the base ones do.
                load_map_stories.before(check_stories::<StoryAction>),
                tick_level_clock.before(check_stories::<StoryAction>),
                derive_world_facts,
                story_item_facts,
                log_story_effects,
            )
                .run_if(in_state(GameState::InGame)),
        );
    }
}

/// Loads the built-in stories into the store and activates it (seeding their init facts).
/// Starts from a fresh set each match, and fresh facts: the previous level's stories,
/// items found and objectives must not linger into the next one (or a retry).
fn activate_stories(
    mut store: ResMut<StoryStore>,
    mut facts: ResMut<Facts>,
    mut clock: ResMut<LevelClock>,
    campaign: Option<Res<crate::campaign::Campaign>>,
) {
    *facts = Facts::default();
    *clock = LevelClock::default();
    store.stories.clear();
    store.add_all(stories::base_stories::<StoryAction>());
    store.activate(&mut facts);
    // What earlier levels left for this one, over the stories' own starting values.
    if let Some(campaign) = campaign {
        campaign.seed(&mut facts);
    }
}

/// Stories don't run outside a match: nothing there writes the facts they wait on, and a
/// stale verdict must not fire on the menu or the intermission card.
fn deactivate_stories(mut store: ResMut<StoryStore>) {
    store.deactivate();
}

/// How long the level has run, for `LevelSeconds`: virtual time (the pause menu and modal
/// crawls stop it) while the stories run (the intro flight holds them, so it doesn't count).
#[derive(Resource, Default, Debug, Reflect)]
#[reflect(bevy::prelude::Resource, bevy::prelude::Default)]
#[type_path = "avs"]
pub struct LevelClock {
    pub elapsed: std::time::Duration,
}

impl LevelClock {
    /// Whole seconds, as the `LevelSeconds` fact holds them.
    pub fn whole_secs(&self) -> i64 {
        i64::try_from(self.elapsed.as_secs()).unwrap_or(i64::MAX)
    }
}

fn tick_level_clock(
    time: Res<Time>,
    store: Res<StoryStore>,
    mut clock: ResMut<LevelClock>,
    mut facts: ResMut<Facts>,
) {
    if !store.active {
        return;
    }
    clock.elapsed += time.delta();
    set_if_changed(&mut facts, keys::LEVEL_SECONDS, clock.whole_secs());
}

/// Adds the loaded map's own stories (`MapFile::stories`) to the base set.
fn load_map_stories(
    mut loads: MessageReader<LoadMap>,
    mut store: ResMut<StoryStore>,
    mut facts: ResMut<Facts>,
) {
    for LoadMap { map } in loads.read() {
        if map.stories.is_empty() {
            continue;
        }
        match load_game_stories(crate::assets::paths::disk_path(&map.stories)) {
            Ok(level_stories) if level_stories.is_empty() => {
                bevy::log::warn!("map stories '{}' are missing or empty", map.stories);
            }
            Ok(level_stories) => {
                bevy::log::info!("{} stories from {}", level_stories.len(), map.stories);
                // Initialize only the new ones: `activate` would also re-arm a base story
                // that already fired (Level Start) if the map loaded a frame late.
                for mut story in level_stories {
                    story.initialize(&mut facts);
                    store.add(story);
                }
                store.needs_checking = true;
            }
            Err(e) => bevy::log::error!("map stories '{}': {e}", map.stories),
        }
    }
}

/// Story items (`ItemKind::Key`) become `ItemFound.<id>` facts for stories to react to.
fn story_item_facts(mut picked: MessageReader<ItemPickedUp>, mut facts: ResMut<Facts>) {
    for pickup in picked.read() {
        if let ItemKind::Key { id } = &pickup.kind {
            facts.set_bool(&keys::item_found(id), true);
        }
    }
}

/// Mirrors ECS world state into facts each frame and derives the win/lose **condition**
/// bools that the level-flow stories read. The Rust analog of Kotlin's `FactSystem`: raw
/// resource/query state in, the small set of facts stories evaluate out. Everything uses
/// `set_if_changed`/`set_bool_if_changed` so unchanging values never dirty the store (and so
/// never re-trigger a story check). The stories own the verdict — see `stories.rs`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn derive_world_facts(
    mut facts: ResMut<Facts>,
    players: Query<(&Health, Has<PlayerDead>), With<Player>>,
    respawns: Option<Res<RespawnQueue>>,
    scores: Query<&Score, With<Player>>,
    aliens: Query<(), With<Alien>>,
    level_tracker: Res<LevelTracker>,
    wallet: Res<TeamWallet>,
    wave_manager: Option<Res<WaveManager>>,
) {
    // Player liveness. Downed is not dead: a downed player can be revived, or bleeds out
    // into a respawn while lives last, so the loss is the team wipe (`team_wiped`), not
    // "nobody standing" - which was every time a solo player went down.
    let living = players
        .iter()
        .filter(|(h, downed)| h.health > 0 && !downed)
        .count() as i64;
    set_if_changed(&mut facts, keys::LIVING_PLAYER_COUNT, living);
    let wiped = respawns
        .as_ref()
        .is_some_and(|queue| queue.team_wiped(!players.is_empty()));
    set_bool_if_changed(&mut facts, keys::ALL_PLAYERS_DEAD, wiped);

    // Aliens: live count + kill total + the "all spawned aliens cleared" win condition.
    set_if_changed(&mut facts, keys::ENEMY_COUNT, aliens.iter().count() as i64);
    set_if_changed(
        &mut facts,
        keys::ENEMY_KILL_COUNT,
        i64::from(level_tracker.aliens_killed),
    );
    set_if_changed(
        &mut facts,
        keys::ALIENS_TO_SPAWN,
        i64::from(level_tracker.aliens_to_spawn),
    );
    let all_waves_done = wave_manager.as_ref().is_none_or(|wm| !wm.waves_remaining());
    // Goal arrivals despawn without a kill. Account for them without awarding
    // points, and never emit a win alongside the escape loss on the final wave.
    let escaped = level_tracker.aliens_reached_goal;
    let over_limit = escaped >= level_tracker.aliens_win_cut_off;
    let cleared = level_tracker.aliens_to_spawn > 0
        && level_tracker.aliens_killed.saturating_add(escaped) >= level_tracker.aliens_to_spawn
        && aliens.is_empty()
        && !over_limit;
    set_bool_if_changed(&mut facts, keys::ALL_ALIENS_DEAD, all_waves_done && cleared);

    // Aliens escaping the goal -> the escape-loss condition.
    set_if_changed(
        &mut facts,
        keys::ALIENS_ESCAPED,
        i64::from(level_tracker.aliens_reached_goal),
    );
    set_if_changed(
        &mut facts,
        keys::ALIENS_ESCAPED_CUTOFF,
        i64::from(level_tracker.aliens_win_cut_off),
    );
    set_bool_if_changed(&mut facts, keys::TOO_MANY_ALIENS_ESCAPED, over_limit);

    // Score aggregates (summed across players) for HUD/telemetry/future stories.
    let shots_fired: u32 = scores.iter().map(|s| s.shots_fired).sum();
    let shots_hit: u32 = scores.iter().map(|s| s.shots_hit).sum();
    set_if_changed(&mut facts, keys::SHOTS_FIRED, i64::from(shots_fired));
    set_if_changed(&mut facts, keys::SHOTS_HIT, i64::from(shots_hit));

    set_if_changed(&mut facts, keys::COINS, i64::from(wallet.coins));

    // The level's own objectives: done when every `Objective.*` bool is true.
    let objectives_done = objectives_done(&facts);
    set_bool_if_changed(&mut facts, keys::OBJECTIVES_DONE, objectives_done);

    // Wave progression.
    if let Some(wm) = wave_manager {
        set_if_changed(&mut facts, keys::CURRENT_WAVE, wm.current_wave as i64);
        set_if_changed(&mut facts, keys::WAVE_COUNT, wm.waves.len() as i64);
        set_bool_if_changed(&mut facts, keys::ALL_WAVES_DONE, !wm.waves_remaining());
    }
}

/// Every `Objective.*` bool fact is true; vacuously so on a level without objectives.
fn objectives_done(facts: &Facts) -> bool {
    facts
        .query(&format!("{}*", keys::OBJECTIVE_PREFIX))
        .filter_map(|(_, v)| v.as_bool())
        .all(|done| done)
}

/// Writes an int fact only when it actually changed, so we don't dirty the store (and
/// re-trigger story checks) every single frame for unchanging values.
fn set_if_changed(facts: &mut Facts, key: &str, value: i64) {
    if facts.try_int(key) != Some(value) {
        facts.set_int(key, value);
    }
}

/// Bool equivalent of [`set_if_changed`].
fn set_bool_if_changed(facts: &mut Facts, key: &str, value: bool) {
    if facts.try_bool(key) != Some(value) {
        facts.set_bool(key, value);
    }
}

/// Logs what the stories do: each one fired, its effects and its actions.
fn log_story_effects(
    mut fired: MessageReader<StoryFired>,
    mut reader: MessageReader<StoryEffect>,
    mut acts: MessageReader<StoryAct<StoryAction>>,
) {
    for story in fired.read() {
        bevy::log::info!("story fired: {}", story.story);
    }
    for effect in reader.read() {
        bevy::log::info!("story effect: {}", effect.effect);
    }
    for act in acts.read() {
        bevy::log::info!("story action ({}): {:?}", act.story, act.action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaped_enemies_resolve_the_wave_but_do_not_score_or_override_a_loss() {
        let mut app = App::new();
        app.init_resource::<Facts>()
            .init_resource::<TeamWallet>()
            .insert_resource(LevelTracker {
                aliens_to_spawn: 12,
                aliens_killed: 11,
                aliens_reached_goal: 1,
                aliens_win_cut_off: 2,
                ..LevelTracker::default()
            })
            .init_resource::<WaveManager>()
            .add_systems(Update, derive_world_facts);
        app.update();
        assert!(!app.world().resource::<Facts>().bool(keys::ALL_ALIENS_DEAD));
        app.world_mut().resource_mut::<WaveManager>().waves.clear();
        app.update();
        let facts = app.world().resource::<Facts>();
        assert!(facts.bool(keys::ALL_ALIENS_DEAD));
        assert_eq!(facts.try_int(keys::ENEMY_KILL_COUNT), Some(11));
        assert!(!facts.bool(keys::TOO_MANY_ALIENS_ESCAPED));
        let mut tracker = app.world_mut().resource_mut::<LevelTracker>();
        tracker.aliens_killed = 10;
        tracker.aliens_reached_goal = 2;
        app.update();
        let facts = app.world().resource::<Facts>();
        assert!(!facts.bool(keys::ALL_ALIENS_DEAD));
        assert!(facts.bool(keys::TOO_MANY_ALIENS_ESCAPED));
    }

    #[test]
    fn objectives_are_done_when_every_one_is_true_or_there_are_none() {
        let mut facts = Facts::default();
        assert!(objectives_done(&facts));
        facts.set_bool("Objective.gnome_1", true);
        facts.set_bool("Objective.gnome_2", false);
        assert!(!objectives_done(&facts));
        facts.set_bool("Objective.gnome_2", true);
        assert!(objectives_done(&facts));
    }
}
