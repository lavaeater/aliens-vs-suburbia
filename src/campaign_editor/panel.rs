//! The campaign editor's side panel and keys: the levels in order, the selected one's
//! title, region, markers, path check and rules, and the campaign's own texts.
//!
//! Text fields: click one to type into it; Enter or Esc ends. Latin letters only (`ui::font`).

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use lava_ui_builder::{LavaTheme, UIBuilder};

use super::analysis::Analysis;
use super::catalog::DefKind;
use super::doc::CampaignDoc;
use super::view::{CampaignCamera, TILE, Tool, tile_to_world};
use crate::character_editor::text_field::edit_value;
use crate::character_editor::ui::row;
use crate::game_state::GameState;
use crate::general::components::map_components::{MarkerKind, Region};
use crate::ui::spawn_ui::StateMarker;

/// Width of the side panel, in UI pixels (`UiScale` multiplies them). The world view is
/// right of it.
pub const PANEL_WIDTH: f32 = 330.0;

/// The panel's width in window pixels.
pub fn panel_px(ui_scale: &UiScale) -> f32 {
    PANEL_WIDTH * ui_scale.0
}

const PANEL_BG: Color = Color::srgba(0.04, 0.06, 0.08, 0.96);
pub(super) const HELP: Color = Color::srgba(0.6, 0.7, 0.75, 0.75);
pub(super) const HEADING: Color = Color::srgb(0.95, 0.8, 0.4);
pub(super) const LABEL: Color = Color::srgb(0.8, 0.85, 0.9);
pub(super) const VALUE: Color = Color::srgb(0.6, 0.85, 1.0);
pub(super) const BUTTON: Color = Color::srgb(0.88, 0.92, 0.95);
pub(super) const OK: Color = Color::srgb(0.45, 0.9, 0.5);
pub(super) const PROBLEM: Color = Color::srgb(1.0, 0.45, 0.4);

/// A text the keyboard types into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Title(usize),
    Tagline(usize),
    VictoryTitle,
    Name(usize),
    /// The objective line on the HUD (the story's `ObjectiveText`).
    Objective(usize),
    /// The intro crawl's title, and one of its lines.
    CrawlTitle(usize),
    CrawlLine(usize, usize),
    /// A zone's name: level, zone.
    ZoneName(usize, usize),
    /// A placement's id: level, placement.
    PlacementId(usize, usize),
    /// A story's name: level, story.
    StoryName(usize, usize),
    /// The words of a story's consequence (a bark, a text): level, story, consequence.
    StoryWords(usize, usize, usize),
}

/// The field being typed into, if any.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextFocus(pub Option<Field>);

/// Ask the camera to frame a region.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct FrameOn(pub Option<Region>);

/// The panel's body, rebuilt on a change.
#[derive(Component, Default)]
pub struct PanelBody;

/// Set when Esc was pressed once over unsaved changes, or Delete once on a level.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct Confirm {
    pub leave: bool,
    pub remove: Option<usize>,
}

pub fn spawn_panel(commands: Commands, theme: Res<LavaTheme>) {
    let mut ui = UIBuilder::new(commands, Some(theme.clone()));
    ui.component::<StateMarker>()
        .size_percent(100.0, 100.0)
        .display_flex()
        .flex_row()
        .bg_color(Color::NONE);
    ui.side_panel(PANEL_WIDTH, PANEL_BG, |left| {
        left.themed_header("Campaign Editor");
        for line in [
            "Wheel/+-: zoom  RMB/MMB drag, arrows: pan",
            "Click: select  drag: move  edges: resize",
            "Shift+drag (or drag on empty ground): new level",
            "1 player  2 spawn  3 goal  4 zone  5 name  Esc: select tool",
            "S: suggest spawns  A: auto markers  F: frame",
            "PgUp/PgDn: order",
            "Del: remove level  Ctrl+S: save  Esc: leave",
            "Ctrl+Z: undo  Ctrl+Y / Ctrl+Shift+Z: redo",
            "F5: save and play the selected level",
            "PLACE: pick a def, click to put it, R turns",
        ] {
            left.label(line, 11.0, HELP);
        }
        left.scrollable_list(|list| {
            list.component::<PanelBody>();
        });
    });
    ui.with_child(|c| {
        c.with_flex_grow(1.0).height_percent(100.0);
    });
    ui.build();
}

pub(super) fn text(parent: &mut ChildSpawnerCommands, s: impl Into<String>, size: f32, color: Color) {
    parent.spawn((
        Text::new(s.into()),
        TextFont::default().with_font_size(size),
        TextColor(color),
    ));
}

pub(super) fn heading(parent: &mut ChildSpawnerCommands, s: &str) {
    parent.spawn((
        Text::new(s),
        TextFont::default().with_font_size(12.0),
        TextColor(HEADING),
        Node {
            margin: UiRect::top(Val::Px(8.0)),
            ..default()
        },
    ));
}

pub(super) fn strip<'a>(parent: &'a mut ChildSpawnerCommands) -> EntityCommands<'a> {
    parent.spawn(Node {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        column_gap: Val::Px(4.0),
        row_gap: Val::Px(3.0),
        ..default()
    })
}

/// A field row: its label and its value, which takes the keyboard when clicked.
pub(super) fn field(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    value: &str,
    which: Field,
    focus: TextFocus,
) {
    let typing = focus.0 == Some(which);
    strip(parent).with_children(|line| {
        text(line, format!("{label}:"), 11.0, LABEL);
        let shown = if typing {
            format!("{value}_")
        } else if value.is_empty() {
            "(click to type)".to_string()
        } else {
            value.to_string()
        };
        row(line, shown, typing, VALUE).observe(
            move |_: On<Activate>, mut focus: ResMut<TextFocus>| {
                focus.0 = Some(which);
            },
        );
    });
}

pub(super) fn button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    selected: bool,
    action: impl Fn(&mut CampaignDoc, &mut Tool, &mut FrameOn) + Send + Sync + 'static,
) {
    row(parent, label.to_string(), selected, BUTTON).observe(
        move |_: On<Activate>,
              mut doc: ResMut<CampaignDoc>,
              mut tool: ResMut<Tool>,
              mut frame: ResMut<FrameOn>| {
            action(&mut doc, &mut tool, &mut frame);
        },
    );
}

type Map = crate::general::components::map_components::MapFile;

/// A number rule: `<` and `>` step it by `step`; at 0 it is the game's default.
fn stepper(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    index: usize,
    step: u32,
    get: fn(&Map) -> Option<u32>,
    set: fn(&mut Map, Option<u32>),
    value: Option<u32>,
) {
    strip(parent).with_children(|line| {
        text(line, format!("{label}:"), 11.0, LABEL);
        for (glyph, up) in [("<", false), (">", true)] {
            button(line, glyph, false, move |doc, _, _| {
                doc.edit_map(index, |map| {
                    let now = get(map).unwrap_or(0);
                    let next = if up {
                        now.saturating_add(step)
                    } else {
                        now.saturating_sub(step)
                    };
                    set(map, Some(next).filter(|&n| n > 0));
                });
            });
        }
        text(
            line,
            value.map_or_else(|| "default".to_string(), |v| v.to_string()),
            11.0,
            VALUE,
        );
    });
}

/// The level's waves: count and rate steppers each, add (a copy of the last) and remove.
fn waves(
    parent: &mut ChildSpawnerCommands,
    index: usize,
    waves: &[crate::general::components::map_components::WaveDef],
    enemies: &[String],
) {
    use crate::general::components::map_components::WaveDef;
    if waves.is_empty() {
        text(parent, "Waves: the game's defaults", 11.0, LABEL);
    }
    for (n, wave) in waves.iter().enumerate() {
        let enemy = if wave.enemy_def.is_empty() {
            "alien".to_string()
        } else {
            std::path::Path::new(&wave.enemy_def)
                .file_stem()
                .map_or_else(
                    || wave.enemy_def.clone(),
                    |s| s.to_string_lossy().into_owned(),
                )
        };
        let options = enemies.to_vec();
        strip(parent).with_children(|line| {
            text(line, format!("{}.", n + 1), 11.0, LABEL);
            // The enemy: click for the next (the built-in alien, then every enemy def).
            button(line, &enemy, false, move |doc, _, _| {
                doc.edit_map(index, |map| {
                    if let Some(w) = map.waves.get_mut(n)
                        && let Some(next) = super::catalog::next_of(&options, &w.enemy_def)
                    {
                        w.enemy_def.clone_from(next);
                    }
                });
            });
            for (label, count, rate) in [
                ("-", -2i32, 0i32),
                ("+", 2, 0),
                ("slower", 0, -2),
                ("faster", 0, 2),
            ] {
                button(line, label, false, move |doc, _, _| {
                    doc.edit_map(index, |map| {
                        if let Some(w) = map.waves.get_mut(n) {
                            w.count = w.count.saturating_add_signed(count).max(1);
                            w.spawn_rate_per_minute =
                                (w.spawn_rate_per_minute + rate as f32).max(1.0);
                        }
                    });
                });
            }
            text(
                line,
                format!("{} at {}/min", wave.count, wave.spawn_rate_per_minute),
                11.0,
                VALUE,
            );
        });
    }
    strip(parent).with_children(|line| {
        button(line, "Add wave", false, move |doc, _, _| {
            doc.edit_map(index, |map| {
                let next = map.waves.last().cloned().unwrap_or_default();
                map.waves.push(WaveDef {
                    count: next.count.saturating_add(4),
                    wait_for: String::new(),
                    ..next
                });
            });
        });
        if !waves.is_empty() {
            button(line, "Remove last", false, move |doc, _, _| {
                doc.edit_map(index, |map| {
                    map.waves.pop();
                });
            });
        }
    });
}

/// Defend (aliens walk to the goal) or infestation (spawners open around the level and
/// must be destroyed; `docs/infestation.md`), and the infestation's numbers.
fn mode(
    parent: &mut ChildSpawnerCommands,
    index: usize,
    rules: Option<&crate::general::components::map_components::InfestationRules>,
) {
    use crate::general::components::map_components::InfestationRules;
    strip(parent).with_children(|line| {
        text(line, "Mode:", 11.0, LABEL);
        button(line, "Defend", rules.is_none(), move |doc, _, _| {
            doc.edit_map(index, |map| map.infestation = None);
        });
        button(line, "Infestation", rules.is_some(), move |doc, _, _| {
            doc.edit_map(index, |map| {
                map.infestation
                    .get_or_insert_with(InfestationRules::default);
            });
        });
    });
    let Some(rules) = rules else {
        return;
    };
    for (label, value, field) in [
        ("Spawners", rules.spawners, 0u8),
        ("Waves each", rules.waves, 1u8),
    ] {
        strip(parent).with_children(|line| {
            text(line, format!("{label}:"), 11.0, LABEL);
            for (glyph, up) in [("<", false), (">", true)] {
                button(line, glyph, false, move |doc, _, _| {
                    doc.edit_map(index, |map| {
                        if let Some(r) = map.infestation.as_mut() {
                            let n = if field == 0 {
                                &mut r.spawners
                            } else {
                                &mut r.waves
                            };
                            *n = if up {
                                n.saturating_add(1)
                            } else {
                                n.saturating_sub(1).max(1)
                            };
                        }
                    });
                });
            }
            text(line, value.to_string(), 11.0, VALUE);
        });
    }
    text(
        parent,
        format!(
            "A spawner opens every {:.0}-{:.0} s; no goal or spawns needed",
            rules.every.0, rules.every.1
        ),
        10.0,
        HELP,
    );
}

/// The loot bags: on or off, how thick, which table they roll.
fn loot(
    parent: &mut ChildSpawnerCommands,
    index: usize,
    loot: Option<&crate::general::components::map_components::LootSpread>,
    tables: &[String],
) {
    use crate::general::components::map_components::LootSpread;
    strip(parent).with_children(|line| {
        let on = loot.is_some();
        button(line, if on { "On" } else { "Off" }, on, move |doc, _, _| {
            doc.edit_map(index, |map| {
                map.loot = if map.loot.is_some() {
                    None
                } else {
                    Some(LootSpread::default())
                };
            });
        });
        let Some(spread) = loot else {
            return;
        };
        text(
            line,
            format!(
                "{}-{} per {} tiles",
                spread.min, spread.max, spread.per_tiles
            ),
            11.0,
            VALUE,
        );
        for (label, delta) in [("fewer", 10i32), ("more", -10)] {
            button(line, label, false, move |doc, _, _| {
                doc.edit_map(index, |map| {
                    if let Some(l) = map.loot.as_mut() {
                        l.per_tiles = l.per_tiles.saturating_add_signed(delta).max(10);
                    }
                });
            });
        }
        let options = tables.to_vec();
        button(
            line,
            &format!("table: {}", spread.table),
            false,
            move |doc, _, _| {
                doc.edit_map(index, |map| {
                    if let Some(l) = map.loot.as_mut()
                        && let Some(next) = super::catalog::next_of(&options, &l.table)
                    {
                        l.table.clone_from(next);
                    }
                });
            },
        );
    });
}

/// What the panel shows; it rebuilds when this changes.
#[derive(PartialEq, Default)]
pub struct PanelKey {
    stories: super::story_panel::StoryPanel,
    revision: u64,
    analysis: Analysis,
    tool: Option<Tool>,
    focus: TextFocus,
    remove: Option<usize>,
    turn: u8,
}

#[allow(clippy::too_many_arguments)]
pub fn rebuild_panel(
    mut commands: Commands,
    doc: Res<CampaignDoc>,
    analysis: Res<Analysis>,
    tool: Res<Tool>,
    focus: Res<TextFocus>,
    confirm: Res<Confirm>,
    catalog: Res<super::catalog::Catalog>,
    turn: Res<super::view::PlaceTurn>,
    body: Query<Entity, With<PanelBody>>,
    story_panel: Res<super::story_panel::StoryPanel>,
    mut key: Local<PanelKey>,
) {
    let Ok(body) = body.single() else {
        return;
    };
    let now = PanelKey {
        stories: *story_panel,
        revision: doc.revision,
        analysis: analysis.clone(),
        tool: Some(*tool),
        focus: *focus,
        remove: confirm.remove,
        turn: turn.0,
    };
    if *key == now {
        return;
    }
    *key = now;
    commands.entity(body).despawn_related::<Children>();
    let focus = *focus;
    let tool = *tool;
    let (bw, bh) = doc.base_size();

    commands.entity(body).with_children(|p| {
        text(
            p,
            format!(
                "{}{}",
                doc.name,
                if doc.is_dirty() { "  (unsaved)" } else { "" }
            ),
            14.0,
            LABEL,
        );
        if doc.base.is_some() {
            text(
                p,
                format!("base {} ({bw} x {bh})", doc.base_ref),
                10.0,
                HELP,
            );
        }
        if !doc.status.is_empty() {
            text(p, doc.status.clone(), 11.0, VALUE);
        }

        heading(p, "LEVELS");
        for (i, level) in doc.file.levels.iter().enumerate() {
            let doc_level = doc.levels.get(i);
            let size = doc.region_of(i).map_or_else(
                || "not on the base".into(),
                |r| format!("{} x {}", r.width, r.height),
            );
            let dirty = doc_level.is_some_and(super::doc::LevelDoc::is_dirty);
            let label = format!(
                "{}. {}  [{size}]{}",
                i + 1,
                level.title,
                if dirty { " *" } else { "" }
            );
            row(p, label, doc.selected == Some(i), BUTTON).observe(
                move |_: On<Activate>, mut doc: ResMut<CampaignDoc>, mut frame: ResMut<FrameOn>| {
                    doc.select(Some(i));
                    frame.0 = doc.region_of(i);
                },
            );
        }
        if doc.levels.is_empty() {
            text(p, "No levels yet: Shift+drag on the map.", 11.0, HELP);
        }

        if let (Some(i), Some(level)) = (doc.selected, doc.selected_level()) {
            heading(p, "SELECTED LEVEL");
            let entry = doc.file.levels.get(i);
            field(
                p,
                "Title",
                entry.map_or("", |l| l.title.as_str()),
                Field::Title(i),
                focus,
            );
            field(
                p,
                "Tagline",
                entry.map_or("", |l| l.tagline.as_str()),
                Field::Tagline(i),
                focus,
            );
            field(p, "Map name", &level.map.name, Field::Name(i), focus);
            text(
                p,
                format!("{}{}", level.path, if level.is_dirty() { " *" } else { "" }),
                10.0,
                HELP,
            );
            if let Some(r) = doc.region_of(i) {
                text(
                    p,
                    format!(
                        "Region {}, {}  {} x {}  ({} open tiles)",
                        r.x, r.y, r.width, r.height, analysis.open
                    ),
                    11.0,
                    LABEL,
                );
                if r.width * r.height > 250_000 {
                    text(p, "Big: expect long loads and slow waves.", 11.0, PROBLEM);
                }
            }
            text(
                p,
                format!(
                    "Markers: {} player  {} spawn  {} goal",
                    level.count(MarkerKind::Player),
                    level.count(MarkerKind::Spawn),
                    level.count(MarkerKind::Goal)
                ),
                11.0,
                LABEL,
            );
            strip(p).with_children(|line| {
                row(line, "Play (F5)".into(), false, OK).observe(
                    |_: On<Activate>,
                     mut commands: Commands,
                     mut doc: ResMut<CampaignDoc>,
                     mut roster: ResMut<crate::player_setup::state::PlayerRoster>,
                     mut next: ResMut<NextState<GameState>>| {
                        super::play::play_selected(&mut commands, &mut doc, &mut roster, &mut next);
                    },
                );
                button(line, "Up", false, move |doc, _, _| doc.move_level(i, true));
                button(line, "Down", false, move |doc, _, _| {
                    doc.move_level(i, false)
                });
                button(line, "Frame", false, move |doc, _, frame| {
                    frame.0 = doc.region_of(i);
                });
                let removing = confirm.remove == Some(i);
                row(
                    line,
                    if removing {
                        "Remove? Del again".into()
                    } else {
                        "Remove".into()
                    },
                    removing,
                    PROBLEM,
                )
                .observe(
                    move |_: On<Activate>,
                          mut confirm: ResMut<Confirm>,
                          mut doc: ResMut<CampaignDoc>| {
                        if confirm.remove == Some(i) {
                            doc.remove_level(i);
                            confirm.remove = None;
                        } else {
                            confirm.remove = Some(i);
                        }
                    },
                );
            });

            heading(p, &format!("TOOLS (now: {})", tool.name()));
            strip(p).with_children(|line| {
                for (label, t) in [
                    ("Select", Tool::Select),
                    ("1 Player", Tool::Marker(MarkerKind::Player)),
                    ("2 Spawn", Tool::Marker(MarkerKind::Spawn)),
                    ("3 Goal", Tool::Marker(MarkerKind::Goal)),
                    ("4 Zone", Tool::Zone),
                    ("5 Name", Tool::Name),
                ] {
                    button(line, label, tool == t, move |_, tool, _| *tool = t);
                }
            });
            strip(p).with_children(|line| {
                button(
                    line,
                    "A: auto markers (goal, start, spawns)",
                    false,
                    move |doc, _, _| {
                        doc.auto_markers(i);
                    },
                );
            });
            if !analysis.suggested_spawns.is_empty() {
                let spawns = analysis.suggested_spawns.clone();
                strip(p).with_children(|line| {
                    button(
                        line,
                        "S: spawns where roads leave",
                        false,
                        move |doc, _, _| {
                            doc.set_spawns(i, &spawns);
                        },
                    );
                    text(
                        line,
                        format!("({})", analysis.suggested_spawns.len()),
                        11.0,
                        HELP,
                    );
                });
            }

            heading(p, "CHECK");
            if analysis.problems.is_empty() {
                let ok = if level.map.infestation.is_some() {
                    "OK: an infestation (spawners open around the level)."
                } else {
                    "OK: every spawn reaches the goal."
                };
                text(p, ok, 11.0, OK);
            }
            for problem in &analysis.problems {
                text(p, problem.clone(), 11.0, PROBLEM);
            }
            if analysis.cut_off > 0 {
                text(
                    p,
                    format!(
                        "{} open tiles can't reach the goal (fine if fenced off)",
                        analysis.cut_off
                    ),
                    10.0,
                    HELP,
                );
            }

            heading(p, "RULES");
            mode(p, i, level.map.infestation.as_ref());
            stepper(
                p,
                "Escape limit",
                i,
                1,
                |m| m.escape_limit,
                |m, v| m.escape_limit = v,
                level.map.escape_limit,
            );
            stepper(
                p,
                "Coins",
                i,
                50,
                |m| m.coins,
                |m, v| m.coins = v,
                level.map.coins,
            );
            stepper(
                p,
                "Townsfolk",
                i,
                4,
                |m| m.townsfolk,
                |m, v| m.townsfolk = v,
                level.map.townsfolk,
            );
            let mut enemies = vec![String::new()];
            enemies.extend(catalog.of_kind(DefKind::Enemy).map(|(_, d)| d.path.clone()));
            waves(p, i, &level.map.waves, &enemies);

            heading(p, "WEAPONS (none = each player's own)");
            strip(p).with_children(|line| {
                for (_, def) in catalog.of_kind(DefKind::Weapon) {
                    let carried = level
                        .map
                        .weapons
                        .iter()
                        .any(|w| crate::assets::paths::same(w, &def.path));
                    let path = def.path.clone();
                    button(line, &def.name, carried, move |doc, _, _| {
                        doc.edit_map(i, |map| {
                            let before = map.weapons.len();
                            map.weapons
                                .retain(|w| !crate::assets::paths::same(w, &path));
                            if map.weapons.len() == before {
                                map.weapons.push(path.clone());
                            }
                        });
                    });
                }
            });

            heading(p, "LOOT BAGS");
            loot(p, i, level.map.loot.as_ref(), &catalog.loot_tables);

            heading(
                p,
                &format!(
                    "PLACE (R turns: {} deg, right click removes)",
                    u32::from(turn.0) * 45
                ),
            );
            text(
                p,
                format!("{} placed in this level", level.map.placements.len()),
                10.0,
                HELP,
            );
            for kind in [
                DefKind::Item,
                DefKind::Terrain,
                DefKind::Tower,
                DefKind::Person,
            ] {
                if catalog.of_kind(kind).next().is_none() {
                    continue;
                }
                strip(p).with_children(|line| {
                    text(line, format!("{}:", kind.label()), 10.0, HELP);
                    for (at, def) in catalog.of_kind(kind) {
                        let t = Tool::Place(at);
                        button(line, &def.name, tool == t, move |_, tool, _| *tool = t);
                    }
                });
            }

            names(p, i, level, &doc.name_clashes(i), focus);

            heading(p, "STORY");
            if level.map.stories.is_empty() {
                strip(p).with_children(|line| {
                    button(
                        line,
                        "Create story + intro crawl",
                        false,
                        move |doc, _, _| {
                            if let Err(e) = doc.create_story(i) {
                                doc.status = format!("No story: {e}");
                            }
                        },
                    );
                });
            } else {
                text(p, level.map.stories.clone(), 10.0, HELP);
                story(p, i, level.intro.as_ref(), focus);
                super::story_panel::stories(
                    p,
                    i,
                    level,
                    &super::story_panel::level_choices(level, &catalog),
                    *story_panel,
                    focus,
                );
            }
        }

        heading(p, "CAMPAIGN");
        field(
            p,
            "Victory title",
            &doc.file.victory_title,
            Field::VictoryTitle,
            focus,
        );
        strip(p).with_children(|line| {
            if doc.can_undo() {
                button(line, "Undo (Ctrl+Z)", false, |doc, _, _| {
                    doc.undo();
                });
            }
            if doc.can_redo() {
                button(line, "Redo (Ctrl+Y)", false, |doc, _, _| {
                    doc.redo();
                });
            }
            button(line, "Save (Ctrl+S)", false, |doc, _, _| {
                if let Err(e) = doc.save() {
                    doc.status = format!("Save failed: {e}");
                }
            });
            row(line, "Back to menu".into(), false, BUTTON).observe(
                |_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set(GameState::Menu);
                },
            );
        });
    });
}

fn field_value(doc: &CampaignDoc, field: Field) -> String {
    let intro = |i: usize| doc.levels.get(i).and_then(|l| l.intro.as_ref());
    match field {
        Field::Objective(i) => intro(i).and_then(|x| x.objective.clone()),
        Field::CrawlTitle(i) => intro(i)
            .and_then(|x| x.crawl.as_ref())
            .map(|c| c.title.clone()),
        Field::CrawlLine(i, n) => intro(i)
            .and_then(|x| x.crawl.as_ref())
            .and_then(|c| c.lines.get(n).cloned()),
        Field::Title(i) => doc.file.levels.get(i).map(|l| l.title.clone()),
        Field::Tagline(i) => doc.file.levels.get(i).map(|l| l.tagline.clone()),
        Field::VictoryTitle => Some(doc.file.victory_title.clone()),
        Field::Name(i) => doc.levels.get(i).map(|l| l.map.name.clone()),
        Field::ZoneName(i, z) => doc
            .levels
            .get(i)
            .and_then(|l| l.map.zones.get(z))
            .map(|z| z.name.clone()),
        Field::PlacementId(i, p) => doc
            .levels
            .get(i)
            .and_then(|l| l.map.placements.get(p))
            .map(|p| p.id.clone()),
        Field::StoryName(i, k) => super::story_panel::story_of(doc, i, k).map(|s| s.name.clone()),
        Field::StoryWords(i, k, c) => super::story_panel::story_of(doc, i, k)
            .and_then(|s| s.consequences.get(c))
            .and_then(super::story_edit::words)
            .map(str::to_owned),
    }
    .unwrap_or_default()
}

fn set_field(doc: &mut CampaignDoc, field: Field, value: String) {
    match field {
        Field::Title(i) => doc.set_title(i, value),
        Field::Tagline(i) => doc.set_tagline(i, value),
        Field::VictoryTitle => doc.set_victory_title(value),
        Field::Name(i) => doc.edit_map(i, |map| map.name = value),
        Field::ZoneName(i, z) => doc.rename_zone(i, z, &value),
        Field::PlacementId(i, p) => doc.set_placement_id(i, p, &value),
        Field::StoryName(i, k) => doc.edit_intro(i, |x| {
            x.edit_stories(|list| {
                if let Some(s) = list.0.get_mut(k) {
                    s.name = value;
                }
            });
        }),
        Field::StoryWords(i, k, c) => doc.edit_intro(i, |x| {
            x.edit_stories(|list| {
                if let Some(c) = list.0.get_mut(k).and_then(|s| s.consequences.get_mut(c)) {
                    super::story_edit::set_words(c, value);
                }
            });
        }),
        Field::Objective(i) => doc.edit_intro(i, |x| x.set_objective(value)),
        Field::CrawlTitle(i) => doc.edit_intro(i, |x| {
            if let Some(c) = x.crawl.as_mut() {
                c.title = value;
            }
        }),
        Field::CrawlLine(i, n) => doc.edit_intro(i, |x| {
            if let Some(line) = x.crawl.as_mut().and_then(|c| c.lines.get_mut(n)) {
                *line = value;
            }
        }),
    }
}

/// The level's zones and named placements, what its stories can point at.
fn names(
    parent: &mut ChildSpawnerCommands,
    index: usize,
    level: &super::doc::LevelDoc,
    clashes: &[String],
    focus: TextFocus,
) {
    heading(parent, "ZONES (4: drag to draw, right click removes)");
    if level.map.zones.is_empty() {
        text(
            parent,
            "None. A zone gives stories Entered.<zone>, PlayersIn.<zone>, ...",
            10.0,
            HELP,
        );
    }
    for (z, zone) in level.map.zones.iter().enumerate() {
        let a = zone.area;
        field(
            parent,
            &format!("{} x {} at {}, {}", a.width, a.height, a.x, a.y),
            &zone.name,
            Field::ZoneName(index, z),
            focus,
        );
        strip(parent).with_children(|line| {
            button(line, "Remove", false, move |doc, _, _| doc.remove_zone(index, z));
        });
    }
    heading(parent, "NAMED THINGS (5: click a placement)");
    let mut any = false;
    for (n, p) in level.map.placements.iter().enumerate() {
        let typing = focus.0 == Some(Field::PlacementId(index, n));
        if p.id.is_empty() && !typing {
            continue;
        }
        any = true;
        let stem = std::path::Path::new(&p.def_path)
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        field(
            parent,
            &format!("{stem} at {}, {}", p.x, p.y),
            &p.id,
            Field::PlacementId(index, n),
            focus,
        );
    }
    if !any {
        text(
            parent,
            "None. An id gives stories Destroyed.<id>, Remove(\"<id>\"), at: Named(..).",
            10.0,
            HELP,
        );
    }
    for clash in clashes {
        text(parent, clash.clone(), 11.0, PROBLEM);
    }
}

/// The level's words: its objective line and its intro crawl, line by line.
fn story(
    parent: &mut ChildSpawnerCommands,
    index: usize,
    intro: Option<&super::intro::IntroDoc>,
    focus: TextFocus,
) {
    let Some(intro) = intro else {
        text(parent, "No intro found next to the level.", 10.0, HELP);
        return;
    };
    match &intro.objective {
        Some(objective) => field(
            parent,
            "Objective",
            objective,
            Field::Objective(index),
            focus,
        ),
        None => text(parent, "The story sets no ObjectiveText.", 10.0, HELP),
    }
    let Some(crawl) = &intro.crawl else {
        text(
            parent,
            "No intro crawl (<level>_crawl_intro.ron).",
            10.0,
            HELP,
        );
        return;
    };
    field(
        parent,
        "Intro title",
        &crawl.title,
        Field::CrawlTitle(index),
        focus,
    );
    for (n, line) in crawl.lines.iter().enumerate() {
        field(
            parent,
            &format!("{:>2}", n + 1),
            line,
            Field::CrawlLine(index, n),
            focus,
        );
    }
    strip(parent).with_children(|line| {
        button(line, "Add line", false, move |doc, _, _| {
            doc.edit_intro(index, |x| {
                if let Some(c) = x.crawl.as_mut() {
                    c.lines.push(String::new());
                }
            });
        });
        if !crawl.lines.is_empty() {
            button(line, "Remove last", false, move |doc, _, _| {
                doc.edit_intro(index, |x| {
                    if let Some(c) = x.crawl.as_mut() {
                        c.lines.pop();
                    }
                });
            });
        }
    });
    text(
        parent,
        "Ctrl+S writes the crawl and the objective too.",
        10.0,
        HELP,
    );
}

/// Typing into a field, or the editor's keys.
#[allow(clippy::too_many_arguments)]
pub fn handle_keys(
    mut keyboard: MessageReader<KeyboardInput>,
    keys: Res<ButtonInput<KeyCode>>,
    mut focus: ResMut<TextFocus>,
    mut doc: ResMut<CampaignDoc>,
    mut tool: ResMut<Tool>,
    mut frame: ResMut<FrameOn>,
    mut confirm: ResMut<Confirm>,
    analysis: Res<Analysis>,
    mut next: ResMut<NextState<GameState>>,
    mut turn: ResMut<super::view::PlaceTurn>,
) {
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    for event in keyboard.read() {
        if event.state != ButtonState::Pressed {
            continue;
        }
        if let Some(field) = focus.0 {
            match &event.logical_key {
                Key::Enter | Key::Escape | Key::Tab => focus.0 = None,
                key => {
                    let mut value = field_value(&doc, field);
                    if edit_value(&mut value, key) {
                        set_field(&mut doc, field, value);
                    }
                }
            }
            continue;
        }
        let selected = doc.selected;
        if event.key_code != KeyCode::Delete {
            confirm.remove = None;
        }
        if event.key_code != KeyCode::Escape {
            confirm.leave = false;
        }
        let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        match event.key_code {
            KeyCode::KeyZ if ctrl && shift => {
                doc.redo();
            }
            KeyCode::KeyZ if ctrl => {
                doc.undo();
            }
            KeyCode::KeyY if ctrl => {
                doc.redo();
            }
            KeyCode::KeyS if ctrl => {
                if let Err(e) = doc.save() {
                    doc.status = format!("Save failed: {e}");
                }
            }
            KeyCode::Digit1 => *tool = Tool::Marker(MarkerKind::Player),
            KeyCode::Digit2 => *tool = Tool::Marker(MarkerKind::Spawn),
            KeyCode::Digit3 => *tool = Tool::Marker(MarkerKind::Goal),
            KeyCode::Digit4 => *tool = Tool::Zone,
            KeyCode::Digit5 => *tool = Tool::Name,
            KeyCode::KeyR => turn.0 = (turn.0 + 1) % 8,
            KeyCode::KeyA if !ctrl => {
                if let Some(i) = selected {
                    doc.auto_markers(i);
                }
            }
            KeyCode::KeyS => {
                if let Some(i) = selected
                    && !analysis.suggested_spawns.is_empty()
                {
                    let spawns = analysis.suggested_spawns.clone();
                    doc.set_spawns(i, &spawns);
                }
            }
            KeyCode::KeyF => frame.0 = selected.and_then(|i| doc.region_of(i)),
            KeyCode::PageUp => {
                if let Some(i) = selected {
                    doc.move_level(i, true);
                }
            }
            KeyCode::PageDown => {
                if let Some(i) = selected {
                    doc.move_level(i, false);
                }
            }
            KeyCode::Delete => {
                if let Some(i) = selected {
                    if confirm.remove == Some(i) {
                        doc.remove_level(i);
                        confirm.remove = None;
                    } else {
                        confirm.remove = Some(i);
                        doc.status = "Delete again to remove the level from the campaign".into();
                        doc.revision = doc.revision.wrapping_add(1);
                    }
                }
            }
            KeyCode::Escape => {
                if *tool != Tool::Select {
                    *tool = Tool::Select;
                } else if doc.selected.is_some() {
                    doc.select(None);
                } else if doc.is_dirty() && !confirm.leave {
                    confirm.leave = true;
                    doc.status =
                        "Unsaved changes: Esc again to leave without saving, Ctrl+S to save".into();
                    doc.revision = doc.revision.wrapping_add(1);
                } else {
                    next.set(GameState::Menu);
                }
            }
            _ => {}
        }
    }
}

/// Move and zoom the camera to show a region, when asked.
pub fn frame_region(
    mut frame: ResMut<FrameOn>,
    ui_scale: Res<UiScale>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<CampaignCamera>>,
) {
    let Some(region) = frame.0.take() else {
        return;
    };
    let (Ok(window), Ok((mut transform, mut projection))) =
        (windows.single(), cameras.single_mut())
    else {
        return;
    };
    let Projection::Orthographic(ortho) = &mut *projection else {
        return;
    };
    let panel = panel_px(&ui_scale);
    let view = Vec2::new(window.width() - panel, window.height()).max(Vec2::splat(100.0));
    let size = Vec2::new(region.width as f32, region.height as f32) * TILE;
    ortho.scale = ((size / view).max_element() * 1.15).clamp(0.05, 8.0);
    let centre = tile_to_world(
        region.x as f32 + region.width as f32 / 2.0,
        region.y as f32 + region.height as f32 / 2.0,
    );
    transform.translation = (centre - Vec2::new(panel * ortho.scale / 2.0, 0.0)).extend(0.0);
}
