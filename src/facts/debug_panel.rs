//! **F11** in a match: what the story engine is doing. Every fact, every story with its
//! state, each criterion of a waiting story marked `ok` / `no`, and the stories fired so far
//! with the level time they fired at (`LevelSeconds`). For writing and debugging a level's
//! stories: "why hasn't my crawl come up?" is answered by the `no` line under it.
//!
//! Not in the character editor (F11 is its orbit camera there). The text is rebuilt a few
//! times a second while the panel is open; the fired log is kept whether it is open or not.

use std::fmt::Write as _;

use bevy::prelude::*;
use turbofacts::facts_resource::Facts;
use turbofacts::fact_value::FactValue;
use turbofacts::messages::StoryFired;
use turbofacts::systems::check_stories;

use super::game_integration::LevelClock;
use super::{GameStoryStore as StoryStore, StoryAction};
use crate::character_editor::state::EditorSession;
use crate::game_state::GameState;
use crate::game_state::clear_game_entities_plugin::Persistent;

const FONT: f32 = 11.0;
const REFRESH_SECS: f32 = 0.25;
/// How many fired stories the log keeps (the oldest go first).
const LOG_LEN: usize = 12;

pub struct StoryPanelPlugin;

impl Plugin for StoryPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StoryPanelOpen>()
            .init_resource::<StoryLog>()
            .add_systems(Startup, spawn_panel)
            .add_systems(OnEnter(GameState::InGame), clear_log)
            .add_systems(
                Update,
                (
                    log_fired.after(check_stories::<StoryAction>),
                    toggle_panel,
                    refresh_panel.after(log_fired),
                ),
            );
    }
}

#[derive(Resource, Default)]
struct StoryPanelOpen(bool);

/// Stories fired this level: (level seconds, story name), oldest first.
#[derive(Resource, Default)]
pub struct StoryLog {
    pub fired: Vec<(i64, String)>,
}

#[derive(Component)]
struct StoryPanel;

#[derive(Component)]
struct FactsColumn;

#[derive(Component)]
struct StoriesColumn;

fn spawn_panel(mut commands: Commands) {
    let column = |width: f32| Node {
        width: px(width),
        flex_shrink: 0.0,
        ..default()
    };
    commands
        .spawn((
            Name::new("Story Panel"),
            StoryPanel,
            Persistent,
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                left: px(8.0),
                top: px(36.0),
                max_height: percent(96.0),
                overflow: Overflow::clip(),
                column_gap: px(16.0),
                padding: UiRect::all(px(8.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.8)),
            Pickable::IGNORE,
            GlobalZIndex(70),
        ))
        .with_children(|panel| {
            panel.spawn((
                FactsColumn,
                column(300.0),
                Text::new(""),
                TextFont::from_font_size(FONT),
                TextColor(Color::srgb(0.75, 0.9, 1.0)),
                Pickable::IGNORE,
            ));
            panel.spawn((
                StoriesColumn,
                column(440.0),
                Text::new(""),
                TextFont::from_font_size(FONT),
                Pickable::IGNORE,
            ));
        });
}

fn toggle_panel(
    keys: Res<ButtonInput<KeyCode>>,
    editor: Option<Res<EditorSession>>,
    state: Res<State<GameState>>,
    mut open: ResMut<StoryPanelOpen>,
    mut panels: Query<&mut Node, With<StoryPanel>>,
) {
    let in_match = editor.is_none() && *state.get() == GameState::InGame;
    if in_match && keys.just_pressed(KeyCode::F11) {
        open.0 = !open.0;
    }
    let display = if open.0 && in_match {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut panels {
        if node.display != display {
            node.display = display;
        }
    }
}

fn clear_log(mut log: ResMut<StoryLog>) {
    log.fired.clear();
}

fn log_fired(
    mut fired: MessageReader<StoryFired>,
    clock: Res<LevelClock>,
    mut log: ResMut<StoryLog>,
) {
    for StoryFired { story } in fired.read() {
        log.fired.push((clock.whole_secs(), story.clone()));
    }
    let excess = log.fired.len().saturating_sub(LOG_LEN);
    log.fired.drain(..excess);
}

#[allow(clippy::too_many_arguments)]
fn refresh_panel(
    open: Res<StoryPanelOpen>,
    time: Res<Time<Real>>,
    mut since: Local<f32>,
    facts: Res<Facts>,
    store: Res<StoryStore>,
    log: Res<StoryLog>,
    clock: Res<LevelClock>,
    mut facts_text: Query<&mut Text, (With<FactsColumn>, Without<StoriesColumn>)>,
    mut stories_text: Query<&mut Text, (With<StoriesColumn>, Without<FactsColumn>)>,
) {
    if !open.0 {
        return;
    }
    *since += time.delta_secs();
    if *since < REFRESH_SECS {
        return;
    }
    *since = 0.0;
    for mut text in &mut facts_text {
        text.0 = facts_report(&facts);
    }
    for mut text in &mut stories_text {
        text.0 = stories_report(&store, &facts, &log, clock.whole_secs());
    }
}

/// Every fact, sorted by key: `CurrentWave = 2`.
pub fn facts_report(facts: &Facts) -> String {
    let mut all: Vec<_> = facts.iter().collect();
    all.sort_by(|a, b| a.0.cmp(b.0));
    let mut out = format!("FACTS ({})\n", all.len());
    for (key, value) in all {
        let _ = writeln!(out, "{key} = {}", show_value(value));
    }
    out
}

fn show_value(value: &FactValue) -> String {
    match value {
        FactValue::Bool(b) => b.to_string(),
        FactValue::Int(i) => i.to_string(),
        FactValue::Float(f) => format!("{f:.2}"),
        FactValue::Text(t) => format!("\"{t}\""),
        FactValue::TextList(items) => format!("[{}]", items.join(", ")),
        FactValue::TextSet(items) => {
            let mut sorted: Vec<_> = items.iter().map(String::as_str).collect();
            sorted.sort_unstable();
            format!("{{{}}}", sorted.join(", "))
        }
    }
}

/// Every story, in the order they are checked: fired ones on one line, waiting ones with
/// each criterion marked; then the fired log.
pub fn stories_report(store: &StoryStore, facts: &Facts, log: &StoryLog, now: i64) -> String {
    let state = if store.active { "running" } else { "held" };
    let mut out = format!(
        "STORIES ({}, {state})   LevelSeconds {now}   F11 closes\n",
        store.stories.len()
    );
    for story in &store.stories {
        let flags = match (story.repeat, story.exclusive) {
            (true, true) => " (repeat, exclusive)",
            (true, false) => " (repeat)",
            (false, true) => " (exclusive)",
            (false, false) => "",
        };
        if story.is_finished() {
            let _ = writeln!(out, "[fired] {}{flags}", story.name);
            continue;
        }
        let _ = writeln!(out, "[wait]  {}{flags}", story.name);
        for rule in &story.rules {
            for criterion in &rule.criteria {
                let mark = if criterion.evaluate(facts) { "ok" } else { "no" };
                let _ = writeln!(out, "    {mark}  {}", criterion.describe());
            }
        }
    }
    if !log.fired.is_empty() {
        out.push_str("\nFIRED\n");
        for (secs, name) in &log.fired {
            let _ = writeln!(out, "{secs:>5}s  {name}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_marks_what_a_waiting_story_still_waits_on() {
        let mut facts = Facts::default();
        facts.set_bool("LevelStarted", true);
        facts.set_int("CurrentWave", 1);
        let mut store = StoryStore::default();
        store.add(
            turbofacts::builder::StoryBuilder::new("Halfway")
                .rule("third wave", |r| {
                    r.is_true("LevelStarted").int_equals("CurrentWave", 2);
                })
                .build(),
        );
        store.active = true;
        let log = StoryLog {
            fired: vec![(3, "Level Start".into())],
        };
        let report = stories_report(&store, &facts, &log, 12);
        assert!(report.contains("[wait]  Halfway"), "{report}");
        assert!(report.contains("ok  LevelStarted is true"), "{report}");
        assert!(report.contains("no  CurrentWave == 2"), "{report}");
        assert!(report.contains("    3s  Level Start"), "{report}");
        assert!(report.contains("LevelSeconds 12"), "{report}");
    }

    #[test]
    fn facts_are_listed_by_key() {
        let mut facts = Facts::default();
        facts.set_int("b", 2);
        facts.set_text("a", "hi");
        assert_eq!(facts_report(&facts), "FACTS (2)\na = \"hi\"\nb = 2\n");
    }
}
