//! The STORIES part of the campaign editor's panel: the level's stories, one open at a
//! time, its conditions ("when all of") and actions ("then") with steppers for their
//! numbers, text fields for barks and texts, and add menus built from what the level has
//! (`story_edit::Choices`). Every edit goes through `IntroDoc::edit_stories`, so it is
//! dirty, saved and undone with the rest of the level.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use super::catalog::{Catalog, DefKind};
use super::doc::{CampaignDoc, LevelDoc};
use super::panel::{
    BUTTON, Field, HELP, LABEL, PROBLEM, TextFocus, VALUE, button, field, heading, strip, text,
};
use super::story_edit::{self, Choices, Part, StoryList};
use crate::assets::paths::disk_path;
use crate::character_editor::ui::row;
use crate::facts::GameStory;

/// Which story is open, and which add menu is.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StoryPanel {
    pub open: Option<usize>,
    pub adding: Adding,
}

/// The add menu showing under the open story.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Adding {
    #[default]
    Nothing,
    Condition,
    Action,
}

/// Story `k` of level `i`.
pub fn story_of(doc: &CampaignDoc, i: usize, k: usize) -> Option<&GameStory> {
    doc.levels
        .get(i)?
        .intro
        .as_ref()?
        .stories
        .as_ref()?
        .0
        .get(k)
}

/// What the level offers the add menus: its zones and named placements, the catalog's
/// enemies and loot tables, and the crawls next to its map.
pub fn level_choices(level: &LevelDoc, catalog: &Catalog) -> Choices {
    let map = disk_path(&level.path);
    let stem = map
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let prefix = format!("{stem}_crawl_");
    let mut crawls: Vec<(String, bool)> = map
        .parent()
        .and_then(|dir| std::fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let id = path.file_stem()?.to_str()?.to_owned();
            let is_crawl = id.starts_with(&prefix) && path.extension().is_some_and(|e| e == "ron");
            is_crawl.then(|| {
                let choosing = std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|t| crate::crawl::parse_crawl(&id, &t).ok())
                    .is_some_and(|c| !c.choices.is_empty());
                (id, choosing)
            })
        })
        .collect();
    crawls.sort();
    Choices {
        zones: level.map.zones.iter().map(|z| z.name.clone()).collect(),
        named: level
            .map
            .placements
            .iter()
            .filter(|p| !p.id.is_empty())
            .map(|p| p.id.clone())
            .collect(),
        enemies: catalog
            .of_kind(DefKind::Enemy)
            .map(|(_, d)| d.path.clone())
            .collect(),
        choosing: crawls
            .iter()
            .filter(|(_, c)| *c)
            .map(|(id, _)| id.clone())
            .collect(),
        crawls: crawls.into_iter().map(|(id, _)| id).collect(),
        loot: catalog.loot_tables.clone(),
    }
}

/// Edit level `i`'s stories.
fn edit(doc: &mut CampaignDoc, i: usize, change: impl FnOnce(&mut StoryList)) {
    doc.edit_intro(i, |x| x.edit_stories(change));
}

/// Edit story `k` of level `i`.
fn edit_story(doc: &mut CampaignDoc, i: usize, k: usize, change: impl FnOnce(&mut GameStory)) {
    edit(doc, i, |list| {
        if let Some(story) = list.0.get_mut(k) {
            change(story);
        }
    });
}

/// A button that changes what the story panel shows.
fn panel_button(
    parent: &mut ChildSpawnerCommands,
    label: String,
    selected: bool,
    change: impl Fn(&mut StoryPanel) + Send + Sync + 'static,
) {
    row(parent, label, selected, BUTTON)
        .observe(move |_: On<Activate>, mut panel: ResMut<StoryPanel>| change(&mut panel));
}

/// `<` and `>` for a part's number.
fn steppers(parent: &mut ChildSpawnerCommands, i: usize, k: usize, part: Part) {
    for (glyph, by) in [("<", -1), (">", 1)] {
        button(parent, glyph, false, move |doc, _, _| {
            edit_story(doc, i, k, |s| story_edit::step_number(s, part, by));
        });
    }
}

/// The level's stories.
pub fn stories(
    p: &mut ChildSpawnerCommands,
    i: usize,
    level: &LevelDoc,
    choices: &Choices,
    panel: StoryPanel,
    focus: TextFocus,
) {
    let Some(intro) = &level.intro else {
        return;
    };
    let Some(list) = &intro.stories else {
        heading(p, "STORIES");
        text(
            p,
            "The story file doesn't read; fix it by hand (cargo run -- --validate says where).",
            10.0,
            PROBLEM,
        );
        return;
    };
    heading(p, &format!("STORIES ({})", list.0.len()));
    if intro.comments_inside {
        text(
            p,
            "Changing a story rewrites the file: comments inside the list are dropped.",
            10.0,
            HELP,
        );
    }
    for (k, story) in list.0.iter().enumerate() {
        let open = panel.open == Some(k);
        let label = format!(
            "{} {}  [{} when, {} then{}]",
            if open { "-" } else { "+" },
            story.name,
            story_edit::criteria(story).count(),
            story.consequences.len(),
            if story.repeat { ", repeats" } else { "" }
        );
        panel_button(p, label, open, move |panel| {
            panel.open = if panel.open == Some(k) { None } else { Some(k) };
            panel.adding = Adding::Nothing;
        });
        if open {
            open_story(p, i, k, story, choices, panel, focus);
        }
    }
    strip(p).with_children(|line| {
        row(line, "Add story".into(), false, BUTTON).observe(
            move |_: On<Activate>, mut doc: ResMut<CampaignDoc>, mut panel: ResMut<StoryPanel>| {
                let mut opened = None;
                edit(&mut doc, i, |list| {
                    let name = story_edit::free_name(list);
                    list.0.push(story_edit::new_story(&name));
                    opened = Some(list.0.len() - 1);
                });
                panel.open = opened;
                panel.adding = Adding::Nothing;
            },
        );
    });
}

fn open_story(
    p: &mut ChildSpawnerCommands,
    i: usize,
    k: usize,
    story: &GameStory,
    choices: &Choices,
    panel: StoryPanel,
    focus: TextFocus,
) {
    field(p, "Name", &story.name, Field::StoryName(i, k), focus);
    strip(p).with_children(|line| {
        button(
            line,
            if story.repeat {
                "Repeats: yes"
            } else {
                "Repeats: no (once a level)"
            },
            story.repeat,
            move |doc, _, _| edit_story(doc, i, k, |s| s.repeat = !s.repeat),
        );
        row(line, "Remove story".into(), false, PROBLEM).observe(
            move |_: On<Activate>, mut doc: ResMut<CampaignDoc>, mut panel: ResMut<StoryPanel>| {
                edit(&mut doc, i, |list| {
                    if k < list.0.len() {
                        list.0.remove(k);
                    }
                });
                *panel = StoryPanel::default();
            },
        );
    });
    if !story.init_facts.is_empty() {
        let keys: Vec<&str> = story.init_facts.iter().map(|(k, _)| k.as_str()).collect();
        text(p, format!("Starts with: {}", keys.join(", ")), 10.0, HELP);
    }

    text(p, "When all of:", 11.0, LABEL);
    for (n, criterion) in story_edit::criteria(story).enumerate() {
        strip(p).with_children(|line| {
            text(line, criterion.describe(), 11.0, VALUE);
            if story_edit::number(story, Part::Criterion(n)).is_some() {
                steppers(line, i, k, Part::Criterion(n));
            }
            button(line, "not", false, move |doc, _, _| {
                edit_story(doc, i, k, |s| story_edit::flip_criterion(s, n));
            });
            button(line, "x", false, move |doc, _, _| {
                edit_story(doc, i, k, |s| story_edit::remove_criterion(s, n));
            });
        });
    }
    add_menu(p, i, k, panel, Adding::Condition, choices);

    text(p, "Then:", 11.0, LABEL);
    for (n, consequence) in story.consequences.iter().enumerate() {
        let described = story_edit::describe(consequence);
        if story_edit::words(consequence).is_some() {
            let label = described.split(' ').next().unwrap_or("text").to_owned();
            let label = match consequence {
                turbofacts::consequence::Consequence::SetFact { key, .. } => key.clone(),
                _ => label,
            };
            field(
                p,
                &label,
                story_edit::words(consequence).unwrap_or(""),
                Field::StoryWords(i, k, n),
                focus,
            );
        }
        strip(p).with_children(|line| {
            if story_edit::words(consequence).is_none() {
                text(line, described, 11.0, VALUE);
            }
            if story_edit::number(story, Part::Consequence(n)).is_some() {
                steppers(line, i, k, Part::Consequence(n));
            }
            button(line, "x", false, move |doc, _, _| {
                edit_story(doc, i, k, |s| {
                    if n < s.consequences.len() {
                        s.consequences.remove(n);
                    }
                });
            });
        });
    }
    add_menu(p, i, k, panel, Adding::Action, choices);
}

/// "+ condition" / "+ action", and the menu under it when open.
fn add_menu(
    p: &mut ChildSpawnerCommands,
    i: usize,
    k: usize,
    panel: StoryPanel,
    which: Adding,
    choices: &Choices,
) {
    let open = panel.adding == which;
    let label = match which {
        Adding::Condition => "+ condition",
        _ => "+ action",
    };
    strip(p).with_children(|line| {
        panel_button(line, label.into(), open, move |panel| {
            panel.adding = if panel.adding == which {
                Adding::Nothing
            } else {
                which
            };
        });
    });
    if !open {
        return;
    }
    strip(p).with_children(|line| match which {
        Adding::Condition => {
            for (label, criterion) in story_edit::conditions(choices) {
                add_button(
                    line,
                    label,
                    move |s| {
                        story_edit::add_criterion(s, criterion.clone());
                    },
                    i,
                    k,
                );
            }
        }
        _ => {
            for (label, consequence) in story_edit::actions(choices) {
                add_button(
                    line,
                    label,
                    move |s| s.consequences.push(consequence.clone()),
                    i,
                    k,
                );
            }
        }
    });
}

/// A menu entry: adds to story `k` of level `i` and closes the menu.
fn add_button(
    parent: &mut ChildSpawnerCommands,
    label: String,
    add: impl Fn(&mut GameStory) + Send + Sync + 'static,
    i: usize,
    k: usize,
) {
    row(parent, label, false, BUTTON).observe(
        move |_: On<Activate>, mut doc: ResMut<CampaignDoc>, mut panel: ResMut<StoryPanel>| {
            edit_story(&mut doc, i, k, &add);
            panel.adding = Adding::Nothing;
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign_editor::analysis::Analysis;
    use crate::campaign_editor::panel::{Confirm, PanelBody, rebuild_panel};
    use crate::campaign_editor::view::{PlaceTurn, Tool};

    /// The panel of a shipped level with its first story open and the action menu out.
    fn panel_texts(open: StoryPanel) -> Vec<String> {
        let mut doc = CampaignDoc::load("gis").unwrap();
        doc.select(Some(1));
        let mut app = App::new();
        app.insert_resource(doc)
            .insert_resource(Catalog::load())
            .insert_resource(open)
            .init_resource::<Analysis>()
            .init_resource::<Tool>()
            .init_resource::<TextFocus>()
            .init_resource::<Confirm>()
            .init_resource::<PlaceTurn>()
            .add_systems(Update, rebuild_panel);
        app.world_mut().spawn((Node::default(), PanelBody));
        app.update();
        let mut texts = app.world_mut().query::<&Text>();
        texts.iter(app.world()).map(|t| t.0.clone()).collect()
    }

    #[test]
    fn an_open_story_shows_its_parts_and_menu() {
        let texts = panel_texts(StoryPanel {
            open: Some(0),
            adding: Adding::Action,
        });
        for wanted in ["When all of:", "Then:", "+ action", "bark", "win the level"] {
            assert!(
                texts.iter().any(|t| t == wanted),
                "no {wanted:?} in {texts:?}"
            );
        }
        assert!(texts.iter().any(|t| t.starts_with("STORIES (")));
    }
}
