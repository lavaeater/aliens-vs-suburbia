//! The campaign: the levels in order (`assets/campaigns/main/campaign.ron`; the folder
//! layout is `assets::content`), what happens between them,
//! and the end.
//!
//! Start Game begins at the first level. When a level's stories call it (`level_complete`
//! / `level_failed`, see `score_keeper::level_state_system`), the match ends in
//! [`GameState::Intermission`]: a card announcing the next level, offering a retry of a
//! lost one, or, after the last level, the victory screen. Continuing re-enters
//! `InGame`, which loads whatever level is current ([`start_level`]); leaving `InGame`
//! sweeps the old level away, so every level starts clean.
//!
//! A level is a map like any other; its rules (`escape_limit`, `weapons`, `coins`) and its
//! stories (`stories:`) come from the map file. This module applies the rules when the
//! level starts and shows the stories' `ObjectiveText` on the HUD.
//!
//! `Campaign.*` facts carry from level to level, and the run is saved between levels
//! ([`memory`]).

pub mod memory;

use bevy::input::gamepad::Gamepad;
use bevy::prelude::*;
use lava_ui_builder::{LavaTheme, TextStyle, UIBuilder};
use serde::{Deserialize, Serialize};
use turbofacts::facts_resource::Facts;
use turbofacts::keys;

use crate::alien::components::general::AlienCounter;
use crate::alien::wave_manager::WaveManager;
use crate::character_editor::state::in_normal_game;
use crate::game_state::GameState;
use crate::game_state::score_keeper::LevelTracker;
use crate::general::events::map_events::LoadMap;
use crate::general::systems::coin_system::TeamWallet;
use crate::ui::spawn_ui::{StateMarker, cleanup_state};
use crate::ui::ui_plugin::spawn_ui_camera;

/// The campaign played unless `--campaign <name>` says otherwise: a folder under
/// `assets/campaigns`.
pub const DEFAULT_CAMPAIGN: &str = "gis";

/// A campaign's file: `assets/campaigns/<name>/campaign.ron`.
pub fn campaign_file(name: &str) -> String {
    format!("{}/{name}/campaign.ron", crate::assets::content::CAMPAIGNS)
}

/// Every campaign there is: the folders under `assets/campaigns/` with a `campaign.ron`,
/// sorted.
pub fn campaign_names() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(crate::assets::content::CAMPAIGNS) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().join("campaign.ron").is_file())
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .collect();
    names.sort();
    names
}

/// Which campaign is played (`--campaign <name>`; [`DEFAULT_CAMPAIGN`]).
#[derive(Resource, Debug, Clone)]
pub struct CampaignChoice(pub String);

impl Default for CampaignChoice {
    fn default() -> Self {
        Self(DEFAULT_CAMPAIGN.into())
    }
}

/// Seconds an intermission card ignores input, so a held fire button does not skip it.
const INPUT_GRACE: f32 = 0.8;

/// One level of the campaign.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignLevel {
    /// The map, inside `assets/` (`"campaigns/main/level_01/level_01.map"`; `assets::paths`).
    /// Given a `.ron`, a `.map` next to it wins (`text_format::load_level`).
    pub map: String,
    /// Shown on the card before the level.
    pub title: String,
    /// One line under the title.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tagline: String,
}

/// A campaign's `campaign.ron` ([`campaign_file`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CampaignFile {
    /// The base map the campaign editor cuts new levels from (`map::compose`), inside
    /// `assets/`. Empty = the base of the first level that has one, if any. Only the
    /// editor reads it: each level names its own base.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base: String,
    pub levels: Vec<CampaignLevel>,
    /// The victory screen's heading and lines.
    #[serde(default = "default_victory_title")]
    pub victory_title: String,
    #[serde(default)]
    pub victory_lines: Vec<String>,
    /// The copter ride in before the first level (`intro`). None = straight in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intro: Option<crate::intro::CampaignIntro>,
}

fn default_victory_title() -> String {
    "VICTORY".into()
}

impl Default for CampaignFile {
    fn default() -> Self {
        Self {
            base: String::new(),
            levels: vec![CampaignLevel {
                map: "campaigns/main/level_01/level_01.map".into(),
                title: "Level 1".into(),
                tagline: String::new(),
            }],
            victory_title: default_victory_title(),
            victory_lines: Vec::new(),
            intro: None,
        }
    }
}

/// The campaign being played and where in it the team is.
#[derive(Resource, Debug, Clone, Default)]
pub struct Campaign {
    pub file: CampaignFile,
    /// Index into `file.levels` of the level being played (or about to be).
    pub current: usize,
    /// Kills on the level just finished, for the card.
    pub last_kills: i32,
    /// Townsfolk alive and the level's count at the end of the level just finished.
    pub last_townsfolk: (u32, u32),
    /// The intro has played this campaign (a retry of the first level skips it).
    pub intro_seen: bool,
    /// The `Campaign.*` facts the level being played started with ([`memory`]).
    pub memory: std::collections::BTreeMap<String, turbofacts::fact_value::FactValue>,
    /// This run was picked up from the save.
    pub continued: bool,
}

/// What the card between levels says.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intermission {
    /// The level was won; the next one (now `current`) comes up.
    NextLevel,
    /// The level was lost; it can be played again.
    Retry,
    /// The last level was won.
    Victory,
}

impl Campaign {
    /// Read campaign `name` ([`campaign_file`]), or a one-level campaign of level 1 if it
    /// cannot be read.
    pub fn load(name: &str) -> Self {
        let path = campaign_file(name);
        let file = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| ron::from_str::<CampaignFile>(&text).map_err(|e| e.to_string()));
        match file {
            Ok(file) if !file.levels.is_empty() => Self {
                file,
                ..Self::default()
            },
            Ok(_) => {
                error!("{path} lists no levels; playing level 1 only");
                Self::default()
            }
            Err(e) => {
                error!("{path}: {e}; playing level 1 only");
                Self::default()
            }
        }
    }

    pub fn level(&self) -> Option<&CampaignLevel> {
        self.file.levels.get(self.current)
    }

    /// "Level 2 of 5".
    pub fn progress(&self) -> String {
        format!(
            "Level {} of {}",
            self.current.saturating_add(1),
            self.file.levels.len()
        )
    }

    /// Jump to level `number` (1-based), clamped to the campaign.
    pub fn go_to(&mut self, number: usize) {
        self.current = number
            .saturating_sub(1)
            .min(self.file.levels.len().saturating_sub(1));
    }

    /// The current level ended: move on if it was won and there is more, and say what the
    /// card shows.
    pub fn finish(&mut self, won: bool) -> Intermission {
        if !won {
            Intermission::Retry
        } else if self.current.saturating_add(1) < self.file.levels.len() {
            self.current = self.current.saturating_add(1);
            Intermission::NextLevel
        } else {
            Intermission::Victory
        }
    }
}

/// The weapons the current level hands every player instead of their own (the map's
/// `weapons`). Empty = their own. Read by `spawn_players`.
#[derive(Resource, Debug, Clone, Default)]
pub struct LevelLoadout(pub Vec<String>);

/// The HUD line showing the stories' `ObjectiveText`.
#[derive(Component)]
pub struct HudObjective;

/// The intermission card's body, which waits out [`INPUT_GRACE`] before taking input.
#[derive(Component)]
pub struct IntermissionCard {
    shown_for: f32,
}

pub struct CampaignPlugin;

impl Plugin for CampaignPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CampaignChoice>()
            .init_resource::<Campaign>()
            .init_resource::<LevelLoadout>()
            // Before `Startup`, where `--play --level N` picks the level.
            .add_systems(PreStartup, load_campaign)
            .add_systems(OnEnter(GameState::PlayerSetup), restart_campaign)
            .add_systems(
                OnEnter(GameState::InGame),
                (start_level, spawn_objective_hud).run_if(in_normal_game),
            )
            .add_systems(
                Update,
                (update_objective_hud, win_level_key)
                    .run_if(in_state(GameState::InGame))
                    .run_if(in_normal_game),
            )
            .add_systems(
                OnEnter(GameState::Intermission),
                (
                    spawn_ui_camera,
                    spawn_intermission,
                    memory::remember_the_level.run_if(not(resource_exists::<crate::demo::Demo>)),
                ),
            )
            .add_systems(OnExit(GameState::Intermission), cleanup_state)
            .add_systems(
                Update,
                intermission_input.run_if(in_state(GameState::Intermission)),
            );
    }
}

fn load_campaign(choice: Res<CampaignChoice>, mut campaign: ResMut<Campaign>) {
    *campaign = Campaign::load(&choice.0);
}

/// A new game starts at the first level, with an empty wallet; Continue at the saved
/// level, with the saved coins and memory. The campaign file is read again, so edits show
/// up without a restart.
pub fn restart_campaign(
    mut commands: Commands,
    choice: Res<CampaignChoice>,
    continuing: Option<Res<memory::ContinueRun>>,
    mut campaign: ResMut<Campaign>,
    mut wallet: ResMut<TeamWallet>,
) {
    *campaign = Campaign::load(&choice.0);
    wallet.coins = 0;
    if continuing.is_some() {
        commands.remove_resource::<memory::ContinueRun>();
        if let Some(save) = memory::CampaignSave::of(&choice.0) {
            wallet.coins = save.coins;
            campaign.resume(save);
        }
    }
}

/// Load the current level and apply its rules, from a clean slate: nothing the previous
/// level left in the trackers carries over (the coins do, topped up to the level's own).
#[allow(clippy::too_many_arguments)]
pub fn start_level(
    campaign: Res<Campaign>,
    mut tracker: ResMut<LevelTracker>,
    mut waves: ResMut<WaveManager>,
    mut alien_counter: ResMut<AlienCounter>,
    mut wallet: ResMut<TeamWallet>,
    mut loadout: ResMut<LevelLoadout>,
    mut load_map: MessageWriter<LoadMap>,
    start: Option<Res<crate::general::systems::map_systems::StartLevel>>,
) {
    // `--level <path>` plays that map, outside the campaign.
    let (title, path) = if let Some(start) = &start {
        (start.0.clone(), start.0.clone())
    } else {
        let Some(level) = campaign.level() else {
            error!("campaign: no level {}", campaign.current);
            return;
        };
        (level.title.clone(), level.map.clone())
    };
    let map = match crate::map::text_format::load_level(crate::assets::paths::disk_path(&path)) {
        Ok((map, path)) => {
            info!("{}: {} ({})", campaign.progress(), title, path.display());
            map
        }
        Err(e) => {
            error!("{e}");
            return;
        }
    };
    let defaults = LevelTracker::default();
    *tracker = LevelTracker {
        level_name: title,
        aliens_win_cut_off: map
            .escape_limit
            .map_or(defaults.aliens_win_cut_off, |limit| {
                i32::try_from(limit).unwrap_or(i32::MAX)
            }),
        ..defaults
    };
    // A map without waves of its own keeps the built-in ones; the map loader replaces
    // these with the map's.
    *waves = WaveManager::default();
    alien_counter.count = 0;
    wallet.coins = wallet.coins.max(map.coins.unwrap_or(0));
    loadout.0.clone_from(&map.weapons);
    load_map.write(LoadMap { map });
}

fn spawn_objective_hud(mut commands: Commands, theme: Res<LavaTheme>) {
    let mut ui = UIBuilder::new(commands.reborrow(), Some(theme.clone()));
    ui.insert(StateMarker)
        .absolute_position()
        .top(px(46.0))
        .width(percent(100.0))
        .display_flex()
        .justify_center();
    ui.with_child(|c| {
        c.with_text(
            "",
            Some(TextStyle::size_color(16.0, Color::srgb(1.0, 0.95, 0.55))),
        )
        .insert(HudObjective);
    });
    ui.build();
}

fn update_objective_hud(facts: Res<Facts>, mut label: Query<&mut Text, With<HudObjective>>) {
    if !facts.is_changed() {
        return;
    }
    let objective = facts.try_text(keys::OBJECTIVE_TEXT).unwrap_or_default();
    for mut text in &mut label {
        if text.0 != objective {
            objective.clone_into(&mut text.0);
        }
    }
}

/// `--win-after <secs>`: every level is won once it has run this long (level time, as
/// `LevelSeconds`), as if End were pressed. For walking a whole campaign unattended (the
/// campaign playtests, `tests/playtest.rs`).
#[derive(Resource, Debug, Clone, Copy)]
pub struct WinAfter(pub f32);

/// End wins the level on the spot, for testing the campaign (and for a playtest that has
/// seen enough of a level): the stories take it from there, outro and all. So does the
/// level clock passing [`WinAfter`].
fn win_level_key(
    input: Res<ButtonInput<KeyCode>>,
    win_after: Option<Res<WinAfter>>,
    clock: Res<crate::facts::game_integration::LevelClock>,
    mut facts: ResMut<Facts>,
) {
    let timed_out = win_after.is_some_and(|w| clock.elapsed.as_secs_f32() >= w.0)
        && !facts.bool(keys::LEVEL_COMPLETE);
    if (input.just_pressed(KeyCode::End) || timed_out) && facts.bool(keys::LEVEL_STARTED) {
        info!("End: level won");
        facts.set_bool(keys::OBJECTIVES_DONE, true);
        facts.set_bool(keys::LEVEL_COMPLETE, true);
    }
}

/// The card's heading, lines and prompt. `ending` is what the level's stories said about
/// how it ended ([`ending_text`]); empty = the card's own words.
pub fn card_text(
    campaign: &Campaign,
    kind: Intermission,
    ending: &[String],
) -> (String, Vec<String>, String) {
    let level = campaign.level();
    let title = level.map_or_else(String::new, |l| l.title.clone());
    let tagline = level.map_or_else(String::new, |l| l.tagline.clone());
    let mut tally = vec![format!("Aliens squashed: {}", campaign.last_kills)];
    let (alive, total) = campaign.last_townsfolk;
    if total > 0 {
        tally.push(format!("Townsfolk who made it: {alive} of {total}"));
    }
    match kind {
        Intermission::NextLevel => (
            campaign.progress().to_uppercase(),
            [
                ending_block(ending),
                vec![title, tagline, String::new()],
                tally,
            ]
            .concat(),
            "Enter / Fire / Cross: continue      Esc / Circle: menu".into(),
        ),
        Intermission::Retry => (
            "THE ALIENS WIN THIS ONE".into(),
            [
                vec![format!("{} - {}", campaign.progress(), title)],
                if ending.is_empty() {
                    vec!["The neighbourhood has fallen. For now.".into()]
                } else {
                    ending.to_vec()
                },
                vec![String::new()],
                tally,
            ]
            .concat(),
            "Enter / Fire / Cross: try again      Esc / Circle: menu".into(),
        ),
        Intermission::Victory => {
            let mut lines = ending_block(ending);
            lines.extend(campaign.file.victory_lines.iter().cloned());
            lines.push(String::new());
            lines.extend(tally);
            (
                campaign.file.victory_title.clone(),
                lines,
                "Enter / Fire / Cross: back to the menu".into(),
            )
        }
    }
}

/// The ending lines followed by a blank line, or nothing.
fn ending_block(ending: &[String]) -> Vec<String> {
    if ending.is_empty() {
        Vec::new()
    } else {
        [ending.to_vec(), vec![String::new()]].concat()
    }
}

/// What the level's stories said about its end: `LevelWonText` or `LevelLostText`, one
/// entry per line (`\n`), blank lines at either end dropped.
pub fn ending_text(facts: &Facts, won: bool) -> Vec<String> {
    let key = if won {
        keys::LEVEL_WON_TEXT
    } else {
        keys::LEVEL_LOST_TEXT
    };
    let text = facts.text(key).trim();
    if text.is_empty() {
        return Vec::new();
    }
    text.lines().map(|l| l.trim().to_owned()).collect()
}

fn spawn_intermission(
    commands: Commands,
    theme: Res<LavaTheme>,
    campaign: Res<Campaign>,
    facts: Res<Facts>,
    intermission: Option<Res<Intermission>>,
    demo: Option<Res<crate::demo::Demo>>,
) {
    let kind = intermission.map_or(Intermission::NextLevel, |i| *i);
    let ending = ending_text(&facts, kind != Intermission::Retry);
    let (heading, lines, prompt) = if demo.is_some() {
        let title = if kind == Intermission::Retry {
            "Demo over"
        } else {
            "Level cleared"
        };
        (
            title.to_owned(),
            ending,
            "Replaying shortly    Esc - Menu".to_owned(),
        )
    } else {
        card_text(&campaign, kind, &ending)
    };
    let heading_color = match kind {
        Intermission::NextLevel => Color::srgb(0.6, 1.0, 0.7),
        Intermission::Retry => Color::srgb(1.0, 0.45, 0.35),
        Intermission::Victory => Color::srgb(1.0, 0.85, 0.2),
    };

    let mut ui = UIBuilder::new(commands, Some(theme.clone()));
    ui.component::<StateMarker>()
        .insert(IntermissionCard { shown_for: 0.0 })
        .size_percent(100.0, 100.0)
        .display_flex()
        .flex_column()
        .align_items_center()
        .justify_center()
        .row_gap_px(14.0)
        .bg_color(Color::srgb(0.02, 0.04, 0.03));
    ui.with_child(|c| {
        c.with_text(heading, Some(TextStyle::size_color(54.0, heading_color)));
    });
    for (i, line) in lines.into_iter().enumerate() {
        let size = if i == 0 { 30.0 } else { 20.0 };
        ui.with_child(|c| {
            c.with_text(
                line,
                Some(TextStyle::size_color(size, Color::srgb(0.85, 0.95, 0.88))),
            );
        });
    }
    ui.with_child(|c| {
        c.with_text(
            prompt,
            Some(TextStyle::size_color(16.0, Color::srgb(0.55, 0.75, 0.6))),
        )
        .modify_node(|mut n| n.margin.top = Val::Px(30.0));
    });
    ui.build();
}

/// Continue (the next level, a retry) or leave for the menu.
fn intermission_input(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    pads: Query<&Gamepad>,
    intermission: Option<Res<Intermission>>,
    demo: Option<Res<crate::demo::Demo>>,
    mut cards: Query<&mut IntermissionCard>,
    mut next: ResMut<NextState<GameState>>,
) {
    let Ok(mut card) = cards.single_mut() else {
        return;
    };
    card.shown_for += time.delta_secs();
    if card.shown_for < INPUT_GRACE {
        return;
    }
    let pad = |button| pads.iter().any(|p| p.just_pressed(button));
    let go_on = keys.any_just_pressed([KeyCode::Enter, KeyCode::Space])
        || mouse.just_pressed(MouseButton::Left)
        || pad(GamepadButton::South)
        || pad(GamepadButton::Start);
    let leave = keys.just_pressed(KeyCode::Escape) || pad(GamepadButton::East);
    let victory = intermission.is_some_and(|i| *i == Intermission::Victory);
    if leave || (go_on && victory && demo.is_none()) {
        next.set(GameState::Menu);
    } else if go_on || (demo.is_some() && card.shown_for >= 4.0) {
        next.set(GameState::InGame);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_demo_automatically_replays_after_the_card() {
        for kind in [
            Intermission::Victory,
            Intermission::Retry,
            Intermission::NextLevel,
        ] {
            let mut app = App::new();
            let mut time = Time::<()>::default();
            time.advance_by(std::time::Duration::from_secs(2));
            app.insert_resource(time)
                .insert_resource(kind)
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<ButtonInput<MouseButton>>()
                .init_resource::<NextState<GameState>>()
                .add_systems(Update, intermission_input);
            let card = app
                .world_mut()
                .spawn(IntermissionCard { shown_for: 0. })
                .id();
            for _ in 0..3 {
                app.update();
            }
            assert!(matches!(
                app.world().resource::<NextState<GameState>>(),
                NextState::Unchanged
            ));
            app.init_resource::<crate::demo::Demo>();
            app.world_mut()
                .entity_mut(card)
                .insert(IntermissionCard { shown_for: 0. });
            app.update();
            assert!(matches!(
                app.world().resource::<NextState<GameState>>(),
                NextState::Unchanged
            ));
            app.update();
            assert!(matches!(
                app.world().resource::<NextState<GameState>>(),
                NextState::Pending(GameState::InGame)
            ));
        }
    }

    fn campaign(levels: usize) -> Campaign {
        Campaign {
            file: CampaignFile {
                levels: (1..=levels)
                    .map(|n| CampaignLevel {
                        map: format!("campaigns/main/level_{n:02}/level_{n:02}.map"),
                        title: format!("Level {n}"),
                        tagline: String::new(),
                    })
                    .collect(),
                ..CampaignFile::default()
            },
            ..Campaign::default()
        }
    }

    #[test]
    fn the_card_tells_the_ending_the_stories_wrote() {
        let mut facts = Facts::default();
        assert!(ending_text(&facts, true).is_empty());
        facts.set_text(keys::LEVEL_WON_TEXT, "She is safe.\n Coffee later. ");
        facts.set_text(keys::LEVEL_LOST_TEXT, "Gone.");
        let won = ending_text(&facts, true);
        assert_eq!(won, ["She is safe.", "Coffee later."]);

        let c = campaign(2);
        let (_, lines, _) = card_text(&c, Intermission::NextLevel, &won);
        assert_eq!(&lines[..3], ["She is safe.", "Coffee later.", ""]);

        let lost = ending_text(&facts, false);
        let (_, lines, _) = card_text(&c, Intermission::Retry, &lost);
        assert_eq!(lines[1], "Gone.");
        let (_, lines, _) = card_text(&c, Intermission::Retry, &[]);
        assert!(
            lines[1].contains("fallen"),
            "the card's own words with none"
        );
    }

    #[test]
    fn winning_moves_on_losing_retries_and_the_last_win_is_victory() {
        let mut c = campaign(3);
        assert_eq!(c.finish(false), Intermission::Retry);
        assert_eq!(c.current, 0, "a loss stays on the level");
        assert_eq!(c.finish(true), Intermission::NextLevel);
        assert_eq!(c.finish(true), Intermission::NextLevel);
        assert_eq!(c.current, 2);
        assert_eq!(c.finish(true), Intermission::Victory);
        assert_eq!(c.current, 2);
        c.go_to(99);
        assert_eq!(c.current, 2, "clamped");
        c.go_to(1);
        assert_eq!(c.progress(), "Level 1 of 3");
    }

    /// Every enemy spawn has a walkable way to the goal (four-way steps over tiles that
    /// are neither void nor blocked to enemies).
    fn goal_reachable(tiles: &[Vec<u64>]) -> bool {
        use crate::map::MapFeatures;
        let at = |x: usize, y: usize| tiles.get(y).and_then(|r| r.get(x)).copied().unwrap_or(0);
        let walkable = |t: u64| t != 0 && t & MapFeatures::ImpassableForEnemies as u64 == 0;
        let find = |flag: MapFeatures| -> Vec<(usize, usize)> {
            tiles
                .iter()
                .enumerate()
                .flat_map(|(y, row)| {
                    row.iter()
                        .enumerate()
                        .filter(move |(_, t)| *t & flag as u64 != 0)
                        .map(move |(x, _)| (x, y))
                })
                .collect()
        };
        let goals = find(MapFeatures::EnemyExit);
        find(MapFeatures::EnemySpawn).into_iter().all(|start| {
            let mut seen = std::collections::HashSet::from([start]);
            let mut queue = std::collections::VecDeque::from([start]);
            while let Some((x, y)) = queue.pop_front() {
                if goals.contains(&(x, y)) {
                    return true;
                }
                let steps = [
                    (x.wrapping_sub(1), y),
                    (x.saturating_add(1), y),
                    (x, y.wrapping_sub(1)),
                    (x, y.saturating_add(1)),
                ];
                for next in steps {
                    if walkable(at(next.0, next.1)) && seen.insert(next) {
                        queue.push_back(next);
                    }
                }
            }
            false
        })
    }

    #[test]
    fn the_shipped_campaigns_read_and_every_level_loads() {
        use crate::assets::content::{ContentKind, campaign_files};
        let files = campaign_files(ContentKind::Campaign);
        assert!(
            files
                .iter()
                .any(|f| *f == std::path::Path::new(&campaign_file(DEFAULT_CAMPAIGN))),
            "the default campaign is there"
        );
        for path in files {
            let text = std::fs::read_to_string(&path).expect("campaign file");
            let file: CampaignFile = ron::from_str(&text).expect("campaign parses");
            assert!(!file.levels.is_empty(), "{}: no levels", path.display());
            for level in &file.levels {
                check_level(level);
            }
        }
    }

    /// A level loads as the game plays it and holds together: a classic level has a
    /// spawn, a goal the spawns can reach; an infestation level needs neither.
    fn check_level(level: &CampaignLevel) {
        use crate::assets::paths::disk_path;
        {
            let (map, _) = crate::map::text_format::load_level(disk_path(&level.map))
                .unwrap_or_else(|e| panic!("{}: {e}", level.map));
            let flat: Vec<u64> = map.tiles.iter().flatten().copied().collect();
            let has = |flag: crate::map::MapFeatures| flat.iter().any(|t| t & flag as u64 != 0);
            assert!(
                has(crate::map::MapFeatures::PlayerSpawn),
                "{}: player spawn",
                level.map
            );
            let classic = map.infestation.is_none() && map.ride.is_none();
            assert!(
                !classic || has(crate::map::MapFeatures::EnemySpawn),
                "{}: enemy spawn",
                level.map
            );
            assert!(
                !classic || has(crate::map::MapFeatures::EnemyExit),
                "{}: goal",
                level.map
            );
            assert!(!map.waves.is_empty(), "{}: waves", level.map);
            let holes = crate::map::walls::enclosed_voids(&map);
            assert!(
                holes.is_empty(),
                "{}: void inside the map at {holes:?}",
                level.map
            );
            assert!(
                !classic || goal_reachable(&map.tiles),
                "{}: an enemy spawn cannot reach the goal",
                level.map
            );
            if !map.stories.is_empty() {
                let stories = crate::facts::load_game_stories(disk_path(&map.stories))
                    .unwrap_or_else(|e| panic!("{}: {e}", map.stories));
                assert!(!stories.is_empty(), "{}: no stories", map.stories);
            }
            for def in map
                .weapons
                .iter()
                .chain(map.waves.iter().map(|w| &w.enemy_def))
            {
                assert!(
                    def.is_empty() || disk_path(def).exists(),
                    "{}: {def} does not exist",
                    level.map
                );
            }
            for p in &map.placements {
                assert!(
                    disk_path(&p.def_path).exists(),
                    "{}: {} does not exist",
                    level.map,
                    p.def_path
                );
            }
        }
    }
}
