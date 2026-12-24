//! Stories and crawls: the levels' `_story.ron` / `_crawl_` files and `assets/crawls`
//! (`assets::content`).
//!
//! A story waits on facts; the check is that something can ever set each one: another
//! story (its `init_facts` or a consequence), the game itself (`turbofacts::keys`), a
//! story item placed on the map (`ItemFound.<id>`) or a crawl the stories show
//! (`CrawlFinished.<id>`). A fact nothing sets is almost always a typo, and the story
//! simply never fires.
//!
//! A story's actions (`Act(..)`, `facts::actions`) are checked like a map's references:
//! the defs exist and are the right kind, loot tables exist, tiles lie on the level.

use std::collections::{BTreeMap, BTreeSet};

use super::defs::{self, Defs, Kind, Tables};
use super::{Report, did_you_mean, display};
use crate::assets::asset_definition::{ItemKind, ModelType};
use crate::assets::content;
use crate::assets::paths::{content_ref, disk_path};
use crate::crawl::parse_crawl;
use crate::facts::actions::Place;
use crate::facts::keys;
use crate::facts::load_game_stories as load_stories;
use crate::facts::stories::base_stories;
use crate::facts::{Consequence, Criterion, GameStory as Story, StoryAction};
use crate::general::components::map_components::MapFile;

/// What a story file's actions are checked against.
struct Content<'a> {
    defs: &'a Defs,
    tables: &'a Tables,
    /// The level the stories run on, for its tiles; `None` for a file no map uses.
    map: Option<(&'a str, &'a MapFile)>,
}

/// Effects the game acts on, besides `crawl:<id>` (`score_keeper::level_state_system`).
const GAME_EFFECTS: &[&str] = &["level_starting", "level_complete", "level_failed"];

/// Facts the game writes itself, every frame or on an event.
const GAME_FACTS: &[&str] = &[
    keys::LEVEL_COMPLETE,
    keys::LEVEL_SECONDS,
    keys::LIVING_PLAYER_COUNT,
    keys::ALL_PLAYERS_DEAD,
    keys::ENEMY_COUNT,
    keys::ENEMY_KILL_COUNT,
    keys::ALIENS_TO_SPAWN,
    keys::ALL_ALIENS_DEAD,
    keys::ALIENS_ESCAPED,
    keys::ALIENS_ESCAPED_CUTOFF,
    keys::TOO_MANY_ALIENS_ESCAPED,
    keys::SHOTS_FIRED,
    keys::SHOTS_HIT,
    keys::COINS,
    keys::OBJECTIVES_DONE,
    keys::CURRENT_WAVE,
    keys::WAVE_COUNT,
    keys::ALL_WAVES_DONE,
    keys::CRAWL_SHOWING,
    keys::CAMPAIGN_LEVEL,
    keys::CAMPAIGN_CONTINUED,
];

/// The `Campaign.*` facts any story of any campaign sets: an earlier level may hand them on.
fn campaign_facts() -> &'static BTreeSet<String> {
    static SET: std::sync::OnceLock<BTreeSet<String>> = std::sync::OnceLock::new();
    SET.get_or_init(|| {
        crate::assets::content::story_files()
            .iter()
            .filter_map(|path| crate::facts::load_game_stories(path).ok())
            .flatten()
            .flat_map(|story| {
                let init = story.init_facts.into_iter().map(|(k, _)| k);
                let set = story.consequences.into_iter().filter_map(|c| match c {
                    Consequence::SetFact { key, .. } | Consequence::AddInt { key, .. } => Some(key),
                    _ => None,
                });
                init.chain(set).collect::<Vec<_>>()
            })
            .filter(|key| key.starts_with(keys::CAMPAIGN_PREFIX))
            .collect()
    })
}

/// The crawl ids (file stems).
fn crawl_ids() -> Vec<String> {
    content::crawl_files()
        .iter()
        .map(|p| super::stem(&display(p)).to_string())
        .collect()
}

pub fn check_crawls(report: &mut Report) {
    let mut shown = BTreeSet::new();
    // An opening flight can queue its crawl directly, without a LevelStarted story.
    for path in content::campaign_files(content::ContentKind::Campaign) {
        if let Ok(text) = std::fs::read_to_string(path)
            && let Ok(campaign) = ron::from_str::<crate::campaign::CampaignFile>(&text)
            && campaign.intro.is_some()
            && let Some(level) = campaign.levels.first()
        {
            shown.insert(format!("{}_crawl_intro", super::stem(&level.map)));
        }
    }
    for path in content::story_files() {
        if let Ok(stories) = load_stories(&path) {
            shown.extend(stories.iter().flat_map(crawls_shown));
        }
    }
    let mut first_of: BTreeMap<String, String> = BTreeMap::new();
    for path in content::crawl_files() {
        report.checked += 1;
        let path = display(&path);
        let id = super::stem(&path);
        if let Some(first) = first_of.get(id) {
            report.error(
                &path,
                format!("crawl id '{id}' is taken by {first} too; one of them never shows"),
            );
        } else {
            first_of.insert(id.to_string(), path.clone());
        }
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| parse_crawl(id, &text))
        {
            Ok(spec) if spec.lines.is_empty() => report.error(&path, "has no text"),
            Ok(spec) => {
                check_voice(report, &path, &spec);
                check_choices(report, &path, &spec);
            }
            Err(e) => report.error(&path, format!("does not parse: {e}")),
        }
        // A translation (`<id>.en.ron`) shows where its original does.
        let original = id.split_once('.').map_or(id, |(original, _)| original);
        if !shown.contains(original) {
            report.warn(
                &path,
                format!("no story shows it (Emit(effect: \"crawl:{id}\"))"),
            );
        }
    }
}

/// Choices hang under a typewriter's last page, hold the game up, and say something.
fn check_choices(report: &mut Report, path: &str, spec: &lava_ui_builder::crawl::CrawlSpec) {
    use lava_ui_builder::crawl::CrawlStyle;
    if spec.choices.is_empty() {
        return;
    }
    if spec.style != CrawlStyle::Typewriter {
        report.error(path, "has choices, but only a Typewriter crawl shows them");
    }
    if !spec.modal {
        report.warn(
            path,
            "has choices but isn't modal: the up/down that picks one walks the player too",
        );
    }
    for (i, choice) in spec.choices.iter().enumerate() {
        let n = i.saturating_add(1);
        if choice.text.trim().is_empty() {
            report.error(path, format!("choice {n} has no text"));
        } else if !choice.text.chars().all(crate::ui::font::drawable) {
            report.error(
                path,
                format!(
                    "choice {n}: '{}' has letters the font can't draw",
                    choice.text
                ),
            );
        }
    }
}

/// The facts the choices of every crawl set.
fn choice_facts() -> &'static BTreeSet<String> {
    static SET: std::sync::OnceLock<BTreeSet<String>> = std::sync::OnceLock::new();
    SET.get_or_init(|| {
        content::crawl_files()
            .iter()
            .filter_map(|path| {
                let text = std::fs::read_to_string(path).ok()?;
                parse_crawl(super::stem(&display(path)), &text).ok()
            })
            .flat_map(|spec| {
                let picked = (!spec.choices.is_empty()).then(|| keys::chose(&spec.id));
                spec.choices.into_iter().map(|c| c.sets).chain(picked)
            })
            .filter(|sets| !sets.is_empty())
            .collect()
    })
}

/// The crawl's clips exist, and there are no more of them than lines.
fn check_voice(report: &mut Report, path: &str, spec: &lava_ui_builder::crawl::CrawlSpec) {
    if spec.voice.len() > spec.lines.len() {
        report.error(
            path,
            format!(
                "{} voice clips for {} lines; voice goes line by line",
                spec.voice.len(),
                spec.lines.len()
            ),
        );
    }
    for (line, clip) in spec.voice.iter().enumerate() {
        if !clip.is_empty() && !super::asset_exists(clip) {
            report.error(path, format!("line {}: no voice clip '{clip}'", line + 1));
        }
    }
}

fn crawls_shown(story: &Story) -> Vec<String> {
    story
        .consequences
        .iter()
        .filter_map(|c| match c {
            Consequence::Emit { effect } => keys::crawl_effect(effect).map(str::to_string),
            _ => None,
        })
        .collect()
}

/// A level's story file, with the base stories it runs beside and the story items
/// (`keys_placed`) the level can hand out.
pub fn check_level(
    report: &mut Report,
    map_file: &str,
    map: &MapFile,
    keys_placed: &[String],
    defs: &Defs,
    tables: &Tables,
) {
    let path = map.stories.as_str();
    let stories = match load_stories(disk_path(path)) {
        Ok(stories) if stories.is_empty() => {
            report.error(map_file, format!("stories: '{path}' is missing or empty"));
            return;
        }
        Ok(stories) => stories,
        Err(e) => {
            let known: Vec<String> = content::story_files()
                .iter()
                .map(|p| content_ref(&display(p)))
                .collect();
            report.error(
                map_file,
                format!(
                    "stories: '{path}': {e}{}",
                    did_you_mean(path, known.iter().map(String::as_str))
                ),
            );
            return;
        }
    };
    let file = disk_path(path).to_string_lossy().into_owned();
    let content = Content {
        defs,
        tables,
        map: Some((map_file, map)),
    };
    check_stories(report, &file, &stories, keys_placed, &content);
}

/// A story file no map uses: still check it parses and holds together on its own.
pub fn check_unused_file(report: &mut Report, path: &str, defs: &Defs, tables: &Tables) {
    let content = Content {
        defs,
        tables,
        map: None,
    };
    match load_stories(path) {
        Ok(stories) => check_stories(report, path, &stories, &[], &content),
        Err(e) => report.error(path, format!("does not parse: {e}")),
    }
}

fn check_stories(
    report: &mut Report,
    path: &str,
    stories: &[Story],
    keys_placed: &[String],
    content: &Content,
) {
    let map_file = content.map.map(|(file, _)| file);
    let crawls = crawl_ids();
    let base = base_stories::<StoryAction>();
    let everything: Vec<&Story> = base.iter().chain(stories).collect();

    let mut set: BTreeSet<String> = GAME_FACTS
        .iter()
        .chain(crate::infestation::keys::ALL)
        .chain(crate::townsfolk::keys::ALL)
        .map(|k| (*k).to_string())
        .collect();
    for slot in 1..=crate::player_setup::state::MAX_PLAYERS {
        set.extend([format!("PlayerTileX.{slot}"), format!("PlayerTileY.{slot}")]);
    }
    for story in &everything {
        if let Some((_, map)) = content.map {
            for (key, value) in &story.init_facts {
                if key == "Waypoint"
                    && let Some(name) = value.as_text()
                    && !name.is_empty()
                {
                    check_zone(report, path, "Waypoint", name, map);
                }
            }
        }
        set.extend(story.init_facts.iter().map(|(k, _)| k.clone()));
        for consequence in &story.consequences {
            match consequence {
                Consequence::SetFact { key, .. } | Consequence::AddInt { key, .. } => {
                    set.insert(key.clone());
                }
                Consequence::Emit { effect } => {
                    if let Some(id) = keys::crawl_effect(effect) {
                        set.insert(keys::crawl_finished(id));
                    }
                }
                // A story item a story drops can be found.
                Consequence::Act(StoryAction::DropItem { def, .. }) => {
                    if let Some(id) = key_item(def, content.defs) {
                        set.insert(keys::item_found(&id));
                    }
                }
                Consequence::Act(_) => {}
            }
        }
    }
    set.extend(keys_placed.iter().map(|id| keys::item_found(id)));
    set.extend(campaign_facts().iter().cloned());
    set.extend(choice_facts().iter().cloned());

    // The level's zones and named things, and every kind of enemy, have their facts.
    if let Some((_, map)) = content.map {
        for zone in &map.zones {
            set.extend([
                keys::entered(&zone.name),
                keys::players_in(&zone.name),
                keys::enemies_in(&zone.name),
                keys::neighbours_in(&zone.name),
            ]);
        }
        set.extend(
            map.placements
                .iter()
                .filter(|p| !p.id.is_empty())
                .map(|p| keys::destroyed(&p.id)),
        );
    }
    set.insert(keys::killed(crate::facts::EnemyKind::BUILT_IN));
    for (def_path, def) in content.defs {
        if matches!(def.model_type, ModelType::Enemy(_)) {
            set.insert(keys::killed(&crate::facts::world::kind_of(def_path)));
        }
    }

    // The level's waves may wait on a fact too.
    if let Some((map_file, map)) = content.map {
        if let Some(rules) = &map.infestation
            && !rules.wait_for.is_empty()
            && !set.contains(&rules.wait_for)
        {
            report.error(
                map_file,
                format!("spawners wait for unknown fact '{}'", rules.wait_for),
            );
        }
        for (i, wave) in map.waves.iter().enumerate() {
            if !wave.wait_for.is_empty() && !set.contains(&wave.wait_for) {
                report.error(
                    map_file,
                    format!(
                        "wave {} waits for fact '{}', which is never set{}",
                        i + 1,
                        wave.wait_for,
                        did_you_mean(&wave.wait_for, set.iter().map(String::as_str))
                    ),
                );
            }
        }
    }

    for story in stories {
        for consequence in &story.consequences {
            if let Consequence::Act(action) = consequence {
                check_action(report, path, &story.name, action, content);
            }
            let Consequence::Emit { effect } = consequence else {
                continue;
            };
            if let Some(id) = keys::crawl_effect(effect) {
                if !crawls.iter().any(|c| c == id) {
                    report.error(
                        path,
                        format!(
                            "story '{}': shows crawl '{id}', but there is no crawl file '{id}.ron'{}",
                            story.name,
                            did_you_mean(id, crawls.iter().map(String::as_str))
                        ),
                    );
                }
            } else if !GAME_EFFECTS.contains(&effect.as_str()) {
                report.warn(
                    path,
                    format!(
                        "story '{}': effect '{effect}' is not one the game acts on{}",
                        story.name,
                        did_you_mean(effect, GAME_EFFECTS.iter().copied())
                    ),
                );
            }
        }

        for rule in &story.rules {
            for key in rule.criteria.iter().flat_map(read_keys) {
                if set.contains(key) {
                    continue;
                }
                let why = if let Some(id) = key.strip_prefix("ItemFound.") {
                    match map_file {
                        Some(map) => format!(
                            "no story item (ItemKind::Key) with id '{id}' is placed on {map} or dropped by a loot table"
                        ),
                        None => format!("no story item with id '{id}' can be found"),
                    }
                } else if key.starts_with(keys::CAMPAIGN_PREFIX) {
                    "no story of any campaign sets it".to_string()
                } else if let Some(id) = key.strip_prefix("CrawlFinished.") {
                    format!("no story shows crawl '{id}'")
                } else {
                    "no story sets it and the game doesn't".to_string()
                };
                report.error(
                    path,
                    format!(
                        "story '{}', rule '{}': waits on fact '{key}', which is never set ({why}){}",
                        story.name,
                        rule.name,
                        did_you_mean(key, set.iter().map(String::as_str))
                    ),
                );
            }
        }
    }
}

/// The id of the story item (`ItemKind::Key`) an Item def is, if it is one.
fn key_item(def: &str, defs: &Defs) -> Option<String> {
    match &defs.get(&content_ref(def))?.model_type {
        ModelType::Item(props) => match &props.kind {
            ItemKind::Key { id } => Some(id.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// One `Act(..)`: what it names exists and is the right kind, and its place is on the level.
fn check_action(
    report: &mut Report,
    path: &str,
    story: &str,
    action: &StoryAction,
    content: &Content,
) {
    let what = |thing: &str| format!("story '{story}': {thing}");
    let (defs, tables) = (content.defs, content.tables);
    match action {
        StoryAction::SpawnEnemies { def, count, at, .. } => {
            if !def.is_empty() {
                defs::check_ref(report, path, &what("SpawnEnemies"), def, Kind::Enemy, defs);
            }
            if *count == 0 {
                report.warn(path, what("SpawnEnemies spawns nobody (count 0)"));
            }
            check_place(report, path, &what("SpawnEnemies"), at, content);
        }
        StoryAction::DropItem { def, at } => {
            defs::check_ref(report, path, &what("DropItem"), def, Kind::Item, defs);
            check_place(report, path, &what("DropItem"), at, content);
        }
        StoryAction::DropLoot { table, at } => {
            defs::check_table(report, path, &what("DropLoot"), table, tables);
            check_place(report, path, &what("DropLoot"), at, content);
        }
        StoryAction::GiveWeapon { def } => {
            defs::check_ref(report, path, &what("GiveWeapon"), def, Kind::Weapon, defs);
        }
        StoryAction::Infect { id, def, delay } => {
            defs::check_ref(report, path, &what("Infect"), def, Kind::Enemy, defs);
            if !delay.is_finite() || *delay < 0.0 {
                report.error(path, what("Infect delay must be finite and nonnegative"));
            }
            if let Some((_, map)) = content.map {
                check_named(report, path, &what("Infect"), id, map);
                if let Some(p) = map.placements.iter().find(|p| p.id == *id)
                    && !matches!(
                        defs.get(&content_ref(&p.def_path)).map(|d| &d.model_type),
                        Some(ModelType::Player(_))
                    )
                {
                    report.error(
                        path,
                        what(&format!("Infect target {id} must be a resident")),
                    );
                }
            }
        }
        StoryAction::Remove(id) => {
            if let Some((_, map)) = content.map {
                check_named(report, path, &what("Remove"), id, map);
            }
        }
        StoryAction::GiveAmmo { rounds: 0, .. } => {
            report.warn(path, what("GiveAmmo gives 0 rounds"));
        }
        StoryAction::Shake(amount) if !(0.0..=1.0).contains(amount) => {
            report.warn(path, what(&format!("Shake({amount}) is outside 0-1")));
        }
        StoryAction::Bark(line) if !line.chars().all(crate::ui::font::drawable) => {
            report.warn(
                path,
                what(&format!("Bark \"{line}\" has letters the font can't draw")),
            );
        }
        _ => {}
    }
}

/// A `Tile` lies on the level the stories run on, a `Zone` and a `Named` thing are on it.
fn check_place(report: &mut Report, path: &str, what: &str, place: &Place, content: &Content) {
    let Some((_, map)) = content.map else {
        return;
    };
    match place {
        Place::Tile(x, y) => {
            let rows = map.tiles.len();
            let cols = map.tiles.iter().map(Vec::len).max().unwrap_or(0);
            let on_map = usize::try_from(*x).is_ok_and(|x| x < cols)
                && usize::try_from(*y).is_ok_and(|y| y < rows);
            if !on_map {
                report.error(
                    path,
                    format!("{what}: Tile({x}, {y}) is off the level ({cols} x {rows})"),
                );
            }
        }
        Place::Zone(name) => check_zone(report, path, what, name, map),
        Place::Named(id) => check_named(report, path, what, id, map),
        Place::Spawn | Place::Goal | Place::Players => {}
    }
}

fn check_zone(report: &mut Report, path: &str, what: &str, name: &str, map: &MapFile) {
    if !map.zones.iter().any(|z| z.name == name) {
        report.error(
            path,
            format!(
                "{what}: the level has no zone '{name}'{}",
                did_you_mean(name, map.zones.iter().map(|z| z.name.as_str()))
            ),
        );
    }
}

fn check_named(report: &mut Report, path: &str, what: &str, id: &str, map: &MapFile) {
    if !map.placements.iter().any(|p| p.id == id) {
        report.error(
            path,
            format!(
                "{what}: nothing on the level is named '{id}' (a placement's `id:`){}",
                did_you_mean(id, map.placements.iter().map(|p| p.id.as_str()))
            ),
        );
    }
}

/// The single fact keys a criterion reads, inside `AnyOf` / `AllOf` / `Not` too
/// (patterns are left alone).
fn read_keys(criterion: &Criterion) -> Vec<&str> {
    match criterion {
        Criterion::AnyOf(_) | Criterion::AllOf(_) | Criterion::Not(_) => {
            criterion.inner().iter().flat_map(read_keys).collect()
        }
        Criterion::BoolIs { key, .. }
        | Criterion::IntCmp { key, .. }
        | Criterion::FloatCmp { key, .. }
        | Criterion::TextEq { key, .. }
        | Criterion::TextContains { key, .. }
        | Criterion::ListContains { key, .. }
        | Criterion::ListSize { key, .. }
        | Criterion::SetContains { key, .. }
        | Criterion::SetSize { key, .. } => vec![key.as_str()],
        Criterion::IntVsInt { lhs, rhs, .. } => vec![lhs.as_str(), rhs.as_str()],
        Criterion::AnyBool { .. }
        | Criterion::AllBool { .. }
        | Criterion::AnyIntCmp { .. }
        | Criterion::AllIntCmp { .. }
        | Criterion::AnyTextEq { .. }
        | Criterion::AllTextEq { .. } => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn errors_for(actions: &str, map: Option<&MapFile>) -> Vec<String> {
        errors_for_story(&format!("rules: [], consequences: [{actions}]"), map)
    }

    fn errors_for_story(body: &str, map: Option<&MapFile>) -> Vec<String> {
        let mut scratch = Report::default();
        let defs = defs::check_all(&mut scratch);
        let tables = defs::check_loot(&mut scratch, &defs);
        let stories: Vec<Story> =
            turbofacts::persistence::stories_from_ron(&format!("[(name: \"s\", {body})]")).unwrap();
        let content = Content {
            defs: &defs,
            tables: &tables,
            map: map.map(|m| ("level.map", m)),
        };
        let mut report = Report::default();
        check_stories(&mut report, "story.ron", &stories, &[], &content);
        report
            .files
            .into_values()
            .flatten()
            .map(|p| p.message)
            .collect()
    }

    #[test]
    fn good_actions_pass() {
        let errors = errors_for(
            r#"Act(SpawnEnemies(def: "defs/clatter_mouth.ron", count: 2, at: Players)),
               Act(DropItem(def: "defs/story_letter.ron")),
               Act(DropLoot(table: "crate")),
               Act(GiveWeapon(def: "defs/Shotgun.ron")),
               Act(Bark("Here they come"))"#,
            None,
        );
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn wrong_defs_tables_and_tiles_are_reported() {
        let map = MapFile {
            tiles: vec![vec![0; 10]; 8],
            ..MapFile::default()
        };
        let errors = errors_for(
            r#"Act(SpawnEnemies(def: "defs/Shotgun.ron")),
               Act(GiveWeapon(def: "defs/Shotgn.ron")),
               Act(DropLoot(table: "crates")),
               Act(DropItem(def: "defs/story_letter.ron", at: Tile(10, 2)))"#,
            Some(&map),
        );
        let all = errors.join("\n");
        assert!(all.contains("is a Weapon def, not a enemy def"), "{all}");
        assert!(all.contains("no weapon def at 'defs/Shotgn.ron'"), "{all}");
        assert!(all.contains("no loot table 'crates'"), "{all}");
        assert!(
            all.contains("Tile(10, 2) is off the level (10 x 8)"),
            "{all}"
        );
    }

    fn yard() -> MapFile {
        use crate::general::components::map_components::{Region, TilePlacement, Zone};
        MapFile {
            tiles: vec![vec![0; 10]; 8],
            zones: vec![Zone {
                name: "shed".into(),
                area: Region::new(1, 1, 2, 2),
            }],
            placements: vec![TilePlacement {
                x: 5,
                y: 5,
                def_path: "defs/clatter_mouth.ron".into(),
                id: "barricade".into(),
                ..TilePlacement::default()
            }],
            ..MapFile::default()
        }
    }

    #[test]
    fn zones_named_things_and_kills_are_facts_on_their_level() {
        let errors = errors_for_story(
            r#"rules: [(criteria: [
                BoolIs(key: "Entered.shed", expected: true),
                IntCmp(key: "PlayersIn.shed", op: Ge, value: 2),
                BoolIs(key: "Destroyed.barricade", expected: true),
                IntCmp(key: "Killed.Alien", op: Ge, value: 3),
            ])],
            consequences: [
                Act(Remove("barricade")),
                Act(SpawnEnemies(at: Zone("shed"))),
                Act(DropLoot(table: "crate", at: Named("barricade"))),
            ]"#,
            Some(&yard()),
        );
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn keys_inside_any_of_and_not_are_checked() {
        let errors = errors_for_story(
            r#"rules: [(criteria: [AnyOf([
                BoolIs(key: "Entered.shed", expected: true),
                Not(BoolIs(key: "Entered.garage", expected: true)),
            ])])]"#,
            Some(&yard()),
        )
        .join("\n");
        assert!(
            errors.contains("'Entered.garage', which is never set"),
            "{errors}"
        );
        assert!(!errors.contains("Entered.shed"), "{errors}");
    }

    #[test]
    fn unknown_zones_and_names_are_reported() {
        let errors = errors_for_story(
            r#"rules: [(criteria: [
                BoolIs(key: "Entered.garage", expected: true),
                BoolIs(key: "Destroyed.gate", expected: true),
                IntCmp(key: "Killed.Dragon", op: Ge, value: 1),
            ])],
            consequences: [Act(Remove("gate")), Act(SpawnEnemies(at: Zone("sheds")))]"#,
            Some(&yard()),
        )
        .join("\n");
        for wanted in [
            "'Entered.garage', which is never set",
            "'Destroyed.gate', which is never set",
            "'Killed.Dragon', which is never set",
            "Remove: nothing on the level is named 'gate'",
            "SpawnEnemies: the level has no zone 'sheds' (did you mean 'shed'?)",
        ] {
            assert!(errors.contains(wanted), "missing {wanted:?} in:\n{errors}");
        }
    }

    #[test]
    fn choices_belong_on_a_modal_typewriter() {
        let spec = crate::crawl::parse_crawl(
            "c",
            r#"(lines: ["Hinner vi?"], modal: false,
                choices: [(text: "Ja", sets: "Campaign.Yes"), (text: "Nej →")])"#,
        )
        .unwrap();
        let mut report = Report::default();
        check_choices(&mut report, "c.ron", &spec);
        let all: Vec<String> = report
            .files
            .into_values()
            .flatten()
            .map(|p| p.message)
            .collect();
        let all = all.join("\n");
        for wanted in [
            "only a Typewriter crawl shows them",
            "isn't modal",
            "choice 2: 'Nej →' has letters the font can't draw",
        ] {
            assert!(all.contains(wanted), "missing {wanted:?} in:\n{all}");
        }
    }
}
