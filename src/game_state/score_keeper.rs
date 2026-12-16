use crate::campaign::Campaign;
use crate::facts::StoryEffect;
use crate::game_state::GameState;
use crate::ui::spawn_ui::GotoState;
use bevy::app::{App, Plugin, Update};
use bevy::prelude::{
    Commands, Component, Entity, IntoScheduleConfigs, Message, MessageReader, MessageWriter, Query,
    Res, ResMut, Resource, in_state,
};
use bevy::time::Time;
use lava_ui_builder::crawl::CrawlQueue;

#[allow(dead_code)]
#[derive(Debug, Component)]
pub struct Shooter(Entity);

#[derive(Debug, Component, Default)]
pub struct Score {
    pub kills: u32,
    pub shots_fired: u32,
    pub shots_hit: u32,
}

impl Score {
    pub const fn new() -> Self {
        Self {
            kills: 0,
            shots_fired: 0,
            shots_hit: 0,
        }
    }
}

/// Seconds between a level's verdict (after its crawls) and the card between levels.
const END_DELAY: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, bevy::reflect::Reflect)]
#[type_path = "avs"]
pub enum LevelState {
    NotStarted,
    InProgress,
    Completed,
    Failed,
}

#[derive(Debug, Resource, bevy::reflect::Reflect)]
#[reflect(bevy::prelude::Resource)]
#[type_path = "avs"]
#[allow(dead_code)]
pub struct LevelTracker {
    pub level_name: String,
    pub aliens_to_spawn: i32,
    pub aliens_left_to_spawn: i32,
    /// Enemies a story spawned (`StoryAction::SpawnEnemies`), part of `aliens_to_spawn`
    /// on top of the waves' own.
    pub story_aliens: i32,
    pub aliens_killed: i32,
    pub spawn_rate_per_minute: f32,
    pub level_state: LevelState,
    pub aliens_reached_goal: i32,
    /// How many aliens reaching the goal triggers a loss.
    pub aliens_win_cut_off: i32,
    /// Cooldown before the end-screen transition fires, to let animations settle.
    pub end_delay: f32,
}

impl Default for LevelTracker {
    fn default() -> Self {
        Self {
            level_name: "Level 1".to_string(),
            aliens_to_spawn: 30,
            aliens_left_to_spawn: 30,
            story_aliens: 0,
            aliens_killed: 0,
            spawn_rate_per_minute: 10.0,
            level_state: LevelState::NotStarted,
            aliens_reached_goal: 0,
            aliens_win_cut_off: 10,
            end_delay: 0.0,
        }
    }
}

impl LevelTracker {
    #[allow(dead_code)]
    pub const fn update(
        level_name: String,
        aliens_to_spawn: i32,
        spawn_rate_per_minute: f32,
        aliens_win_cutoff: i32,
    ) -> Self {
        Self {
            level_name,
            aliens_to_spawn,
            aliens_left_to_spawn: aliens_to_spawn,
            story_aliens: 0,
            aliens_killed: 0,
            spawn_rate_per_minute,
            level_state: LevelState::NotStarted,
            aliens_reached_goal: 0,
            aliens_win_cut_off: aliens_win_cutoff,
            end_delay: 0.0,
        }
    }
}

#[derive(Debug, Message, Clone)]
pub enum GameTrackingEvent {
    PlayerAdded(Entity),
    #[allow(dead_code)]
    PlayerRemoved(Entity),
    AlienKilled(Entity),
    ShotFired(Entity),
    ShotHit(Entity),
    AlienSpawned,
    AlienReachedGoal,
}

pub struct ScoreKeeperPlugin;

impl Plugin for ScoreKeeperPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<GameTrackingEvent>()
            .insert_resource(LevelTracker::default())
            .add_systems(bevy::prelude::OnEnter(GameState::InGame), reset_level_state)
            .add_systems(
                Update,
                (
                    game_tracking_event_system,
                    level_state_system.run_if(crate::character_editor::state::in_normal_game),
                )
                    .run_if(in_state(GameState::InGame)),
            );
    }
}

/// Resets the level-flow state on entering a level so the story-driven transitions re-fire
/// cleanly on a replay (the `Level Start` story re-seeds its facts on activation in parallel).
pub fn reset_level_state(mut level_tracker: ResMut<LevelTracker>) {
    level_tracker.level_state = LevelState::NotStarted;
    level_tracker.end_delay = 0.0;
}

pub fn game_tracking_event_system(
    mut game_tracking_events: MessageReader<GameTrackingEvent>,
    mut level_tracker: ResMut<LevelTracker>,
    mut score_query: Query<&mut Score>,
) {
    for event in game_tracking_events.read() {
        match event {
            GameTrackingEvent::PlayerAdded(_player) => {}
            GameTrackingEvent::PlayerRemoved(_) => {}
            GameTrackingEvent::AlienKilled(player) => {
                if let Ok(mut score) = score_query.get_mut(*player) {
                    score.kills += 1;
                }
                level_tracker.aliens_killed += 1;
            }
            GameTrackingEvent::ShotFired(player) => {
                if let Ok(mut score) = score_query.get_mut(*player) {
                    score.shots_fired += 1;
                }
            }
            GameTrackingEvent::ShotHit(player) => {
                if let Ok(mut score) = score_query.get_mut(*player) {
                    score.shots_hit += 1;
                }
            }
            GameTrackingEvent::AlienSpawned => {
                level_tracker.aliens_left_to_spawn -= 1;
            }
            GameTrackingEvent::AlienReachedGoal => {
                level_tracker.aliens_reached_goal += 1;
            }
        }
    }
}

/// Drives [`LevelState`] from the facts engine instead of computing win/lose inline. The
/// level-flow stories (`crate::facts::stories`) own the verdict and surface it as named
/// [`StoryEffect`]s; this system just maps those effects onto the tracker's state and runs
/// the brief end-screen delay, then hands over to the campaign (`campaign::Campaign::finish`)
/// and its card between levels. See `docs/turbofacts.md` section 5. The delay only starts
/// once every story crawl (say, a level outro) has played out.
#[allow(clippy::too_many_arguments)]
pub fn level_state_system(
    mut commands: Commands,
    mut campaign: ResMut<Campaign>,
    mut level_tracker: ResMut<LevelTracker>,
    mut goto_state_mw: MessageWriter<GotoState>,
    mut story_effects: MessageReader<StoryEffect>,
    crawls: Option<Res<CrawlQueue>>,
    census: Option<Res<crate::townsfolk::TownCensus>>,
    time: Res<Time>,
) {
    for StoryEffect { effect } in story_effects.read() {
        match effect.as_str() {
            "level_starting" => level_tracker.level_state = LevelState::InProgress,
            // Only the first terminal verdict wins; ignore later effects once we've ended.
            "level_complete" if matches!(level_tracker.level_state, LevelState::InProgress) => {
                level_tracker.level_state = LevelState::Completed;
            }
            "level_failed" if matches!(level_tracker.level_state, LevelState::InProgress) => {
                level_tracker.level_state = LevelState::Failed;
            }
            _ => {}
        }
    }

    // Brief delay before transitioning so the game doesn't snap away instantly.
    let crawling = crawls.is_some_and(|queue| queue.is_busy());
    if !crawling
        && matches!(
            level_tracker.level_state,
            LevelState::Completed | LevelState::Failed
        )
    {
        let was_waiting = level_tracker.end_delay < END_DELAY;
        level_tracker.end_delay += time.delta_secs();
        if was_waiting && level_tracker.end_delay >= END_DELAY {
            // Once: the campaign moves on (or not) and the card between levels says how.
            let won = level_tracker.level_state == LevelState::Completed;
            campaign.last_kills = level_tracker.aliens_killed;
            campaign.last_townsfolk = census.map_or((0, 0), |c| (c.alive, c.total));
            commands.insert_resource(campaign.finish(won));
            goto_state_mw.write(GotoState {
                state: GameState::Intermission,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GameTrackingEvent, LevelTracker, Score, game_tracking_event_system};
    use bevy::prelude::*;

    fn test_app() -> App {
        let mut app = App::new();
        app.add_message::<GameTrackingEvent>();
        app.init_resource::<LevelTracker>();
        app.add_systems(Update, game_tracking_event_system);
        app
    }

    fn send(app: &mut App, ev: GameTrackingEvent) {
        app.world_mut()
            .resource_mut::<Messages<GameTrackingEvent>>()
            .write(ev);
    }

    #[test]
    fn per_player_shot_and_kill_stats_accumulate_on_the_score_component() {
        let mut app = test_app();
        let player = app.world_mut().spawn(Score::new()).id();

        send(&mut app, GameTrackingEvent::ShotFired(player));
        send(&mut app, GameTrackingEvent::ShotFired(player));
        send(&mut app, GameTrackingEvent::ShotHit(player));
        send(&mut app, GameTrackingEvent::AlienKilled(player));
        app.update();

        let score = app.world().get::<Score>(player).unwrap();
        assert_eq!(score.shots_fired, 2);
        assert_eq!(score.shots_hit, 1);
        assert_eq!(score.kills, 1);
    }

    #[test]
    fn kills_and_spawns_and_escapes_update_the_level_tracker() {
        let mut app = test_app();
        let player = app.world_mut().spawn(Score::new()).id();

        send(&mut app, GameTrackingEvent::AlienKilled(player));
        send(&mut app, GameTrackingEvent::AlienSpawned);
        send(&mut app, GameTrackingEvent::AlienReachedGoal);
        app.update();

        let t = app.world().resource::<LevelTracker>();
        assert_eq!(t.aliens_killed, 1);
        assert_eq!(
            t.aliens_left_to_spawn,
            30 - 1,
            "one spawned off the default 30"
        );
        assert_eq!(t.aliens_reached_goal, 1);
    }
}
