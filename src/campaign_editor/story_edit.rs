//! Editing a level's stories as data (the campaign editor's STORIES section): pure
//! functions over [`StoryList`], so the panel only wires buttons to them.
//!
//! A story's criteria are shown and edited as one list ("when all of"), whatever rules
//! they sit in; a new one goes into the story's last rule. Consequences are one list too.
//! What can be added comes from the level ([`Choices`]): its zones, named placements,
//! enemies, crawls and loot tables, so nothing points at a name the level lacks.

use turbofacts::consequence::Consequence;
use turbofacts::criterion::{Criterion, NumOp};
use turbofacts::fact_value::FactValue;
use turbofacts::keys;
use turbofacts::story::Rule;

use crate::assets::asset_definition::AmmoKind;
use crate::facts::GameStory;
use crate::facts::actions::{Place, StingKind, StoryAction, StoryMood};
use crate::general::systems::lights_systems::LightingPreset;

/// A level's stories, compared by the RON they write (a story holds run-time state that
/// is not part of what it says).
#[derive(Debug, Clone, Default)]
pub struct StoryList(pub Vec<GameStory>);

impl StoryList {
    /// The RON the stories are written as.
    pub fn text(&self) -> String {
        turbofacts::persistence::stories_to_ron(&self.0).unwrap_or_default()
    }

    /// The objective the stories start with: the first `ObjectiveText` among their
    /// `init_facts`.
    pub fn objective(&self) -> Option<String> {
        self.0.iter().find_map(|s| {
            s.init_facts.iter().find_map(|(key, value)| match value {
                FactValue::Text(t) if key == keys::OBJECTIVE_TEXT => Some(t.clone()),
                _ => None,
            })
        })
    }

    /// Set that first starting `ObjectiveText`. Whether there was one.
    pub fn set_objective(&mut self, objective: &str) -> bool {
        for story in &mut self.0 {
            for (key, value) in &mut story.init_facts {
                if key == keys::OBJECTIVE_TEXT {
                    *value = FactValue::Text(objective.to_owned());
                    return true;
                }
            }
        }
        false
    }
}

impl PartialEq for StoryList {
    fn eq(&self, other: &Self) -> bool {
        self.text() == other.text()
    }
}

/// What the level offers to point at, for the add menus.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    pub zones: Vec<String>,
    /// Placement ids.
    pub named: Vec<String>,
    /// Enemy def paths (`defs/Bunny.ron`).
    pub enemies: Vec<String>,
    /// The crawls next to the level (ids), and those of them that offer choices.
    pub crawls: Vec<String>,
    pub choosing: Vec<String>,
    pub loot: Vec<String>,
}

/// A condition the add menu offers.
pub fn conditions(choices: &Choices) -> Vec<(String, Criterion)> {
    let is = |key: String| Criterion::BoolIs {
        key,
        expected: true,
    };
    let at_least = |key: String, value| Criterion::IntCmp {
        key,
        op: NumOp::Ge,
        value,
    };
    let mut out = vec![
        ("level starts".to_owned(), is(keys::LEVEL_STARTED.into())),
        (
            "after 60 s".to_owned(),
            at_least(keys::LEVEL_SECONDS.into(), 60),
        ),
        (
            "wave 2 comes".to_owned(),
            at_least(keys::CURRENT_WAVE.into(), 2),
        ),
        ("all waves done".to_owned(), is(keys::ALL_WAVES_DONE.into())),
        (
            "10 kills".to_owned(),
            at_least(keys::ENEMY_KILL_COUNT.into(), 10),
        ),
    ];
    for zone in &choices.zones {
        out.push((format!("enters {zone}"), is(keys::entered(zone))));
        out.push((
            format!("enemies in {zone}"),
            at_least(keys::enemies_in(zone), 1),
        ));
    }
    for id in &choices.named {
        out.push((format!("{id} destroyed"), is(keys::destroyed(id))));
    }
    for def in &choices.enemies {
        let kind = crate::facts::world::EnemyKind::of_def(def).0;
        out.push((format!("5 {kind} killed"), at_least(keys::killed(&kind), 5)));
    }
    for crawl in &choices.crawls {
        out.push((format!("{crawl} over"), is(keys::crawl_finished(crawl))));
    }
    for crawl in &choices.choosing {
        out.push((
            format!("{crawl}: option 1"),
            Criterion::IntCmp {
                key: keys::chose(crawl),
                op: NumOp::Eq,
                value: 1,
            },
        ));
    }
    out
}

/// The kind of enemy a def spawns, for people: its stem, or `Alien` for none.
fn enemy_kind(def: &str) -> String {
    if def.is_empty() {
        crate::facts::world::EnemyKind::BUILT_IN.to_owned()
    } else {
        crate::facts::world::EnemyKind::of_def(def).0
    }
}

/// An action the add menu offers.
pub fn actions(choices: &Choices) -> Vec<(String, Consequence<StoryAction>)> {
    let act = Consequence::Act;
    let mut out = vec![
        (
            "bark".to_owned(),
            act(StoryAction::Bark("Something's coming.".into())),
        ),
        (
            "objective line".to_owned(),
            Consequence::SetFact {
                key: keys::OBJECTIVE_TEXT.into(),
                value: FactValue::Text("A new objective".into()),
            },
        ),
        (
            "won-card text".to_owned(),
            Consequence::SetFact {
                key: keys::LEVEL_WON_TEXT.into(),
                value: FactValue::Text("The street held.".into()),
            },
        ),
        (
            "aliens at a spawn".to_owned(),
            act(StoryAction::SpawnEnemies {
                def: String::new(),
                count: 5,
                at: Place::Spawn,
                hunt: false,
            }),
        ),
        ("coins".to_owned(), act(StoryAction::GiveCoins(50))),
        ("heal".to_owned(), act(StoryAction::Heal(50))),
        (
            "shells".to_owned(),
            act(StoryAction::GiveAmmo {
                kind: AmmoKind::Shells,
                rounds: 12,
            }),
        ),
        ("next wave now".to_owned(), act(StoryAction::NextWave)),
        (
            "music: tense".to_owned(),
            act(StoryAction::Music(StoryMood::Tense)),
        ),
        (
            "music: dread".to_owned(),
            act(StoryAction::Music(StoryMood::Dread)),
        ),
        (
            "sting: alarm".to_owned(),
            act(StoryAction::Sting(StingKind::Alarm)),
        ),
        (
            "dark".to_owned(),
            act(StoryAction::Lighting(LightingPreset::Dark)),
        ),
        ("shake".to_owned(), act(StoryAction::Shake(0.4))),
        ("win the level".to_owned(), act(StoryAction::Win)),
    ];
    for zone in &choices.zones {
        out.push((
            format!("hunters in {zone}"),
            act(StoryAction::SpawnEnemies {
                def: String::new(),
                count: 3,
                at: Place::Zone(zone.clone()),
                hunt: true,
            }),
        ));
    }
    for id in &choices.named {
        out.push((format!("remove {id}"), act(StoryAction::Remove(id.clone()))));
    }
    for def in &choices.enemies {
        let kind = crate::facts::world::EnemyKind::of_def(def).0;
        out.push((
            format!("{kind} at the players"),
            act(StoryAction::SpawnEnemies {
                def: def.clone(),
                count: 3,
                at: Place::Players,
                hunt: true,
            }),
        ));
    }
    for crawl in &choices.crawls {
        out.push((
            format!("show {crawl}"),
            Consequence::Emit {
                effect: format!("{}{crawl}", keys::CRAWL_EFFECT_PREFIX),
            },
        ));
    }
    for table in &choices.loot {
        out.push((
            format!("loot {table}"),
            act(StoryAction::DropLoot {
                table: table.clone(),
                at: Place::Players,
            }),
        ));
    }
    out
}

/// A new story, named `name`, that fires when the level starts.
pub fn new_story(name: &str) -> GameStory {
    GameStory::new(
        name,
        vec![Rule {
            name: "when".into(),
            criteria: vec![Criterion::BoolIs {
                key: keys::LEVEL_STARTED.into(),
                expected: true,
            }],
        }],
        vec![Consequence::Act(StoryAction::Bark(
            "Here they come.".into(),
        ))],
    )
}

/// A story name not used yet: `Story 1`, `Story 2`, ...
pub fn free_name(list: &StoryList) -> String {
    (1..=list.0.len() + 1)
        .map(|n| format!("Story {n}"))
        .find(|n| !list.0.iter().any(|s| &s.name == n))
        .unwrap_or_default()
}

/// Every criterion of `story`, in order, as one list.
pub fn criteria(story: &GameStory) -> impl Iterator<Item = &Criterion> {
    story.rules.iter().flat_map(|r| r.criteria.iter())
}

fn criterion_mut(story: &mut GameStory, n: usize) -> Option<&mut Criterion> {
    story
        .rules
        .iter_mut()
        .flat_map(|r| r.criteria.iter_mut())
        .nth(n)
}

/// Add `criterion` to the story's last rule (a new rule when it has none).
pub fn add_criterion(story: &mut GameStory, criterion: Criterion) {
    if story.rules.is_empty() {
        story.rules.push(Rule {
            name: "when".into(),
            criteria: Vec::new(),
        });
    }
    if let Some(rule) = story.rules.last_mut() {
        rule.criteria.push(criterion);
    }
}

/// Take criterion `n` (counted over every rule) away; a rule left empty goes too.
pub fn remove_criterion(story: &mut GameStory, mut n: usize) {
    for rule in &mut story.rules {
        if n < rule.criteria.len() {
            rule.criteria.remove(n);
            break;
        }
        n -= rule.criteria.len();
    }
    story.rules.retain(|r| !r.criteria.is_empty());
}

/// What a consequence does, for people.
pub fn describe(consequence: &Consequence<StoryAction>) -> String {
    match consequence {
        Consequence::SetFact { key, value } => format!("set {key} = {}", value_text(value)),
        Consequence::AddInt { key, delta } => format!("add {delta} to {key}"),
        Consequence::Emit { effect } => match keys::crawl_effect(effect) {
            Some(crawl) => format!("show crawl {crawl}"),
            None => format!("effect {effect}"),
        },
        Consequence::Act(action) => describe_action(action),
    }
}

fn value_text(value: &FactValue) -> String {
    match value {
        FactValue::Bool(b) => b.to_string(),
        FactValue::Int(i) => i.to_string(),
        FactValue::Float(f) => f.to_string(),
        FactValue::Text(t) => format!("\"{t}\""),
        FactValue::TextList(_) | FactValue::TextSet(_) => "a list".into(),
    }
}

fn place_text(place: &Place) -> String {
    match place {
        Place::Spawn => "at a spawn".into(),
        Place::Goal => "at the goal".into(),
        Place::Players => "at the players".into(),
        Place::Tile(x, y) => format!("at {x}, {y}"),
        Place::Zone(zone) => format!("in {zone}"),
        Place::Named(id) => format!("by {id}"),
    }
}

fn describe_action(action: &StoryAction) -> String {
    match action {
        StoryAction::SpawnEnemies {
            def,
            count,
            at,
            hunt,
        } => {
            let kind = enemy_kind(def);
            let hunting = if *hunt { ", hunting" } else { "" };
            format!("{count} {kind} {}{hunting}", place_text(at))
        }
        StoryAction::DropItem { def, at } => format!("drop {def} {}", place_text(at)),
        StoryAction::DropLoot { table, at } => format!("loot {table} {}", place_text(at)),
        StoryAction::GiveWeapon { def } => format!("give {def}"),
        StoryAction::GiveAmmo { kind, rounds } => format!("give {rounds} {kind:?} rounds"),
        StoryAction::GiveCoins(n) => format!("give {n} coins"),
        StoryAction::Heal(n) => format!("heal {n}"),
        StoryAction::NextWave => "next wave now".into(),
        StoryAction::Lighting(sky) => format!("sky: {sky:?}"),
        StoryAction::Music(mood) => format!("music: {mood:?}"),
        StoryAction::Sting(sting) => format!("sting: {sting:?}"),
        StoryAction::Shake(by) => format!("shake {by}"),
        StoryAction::Bark(line) => format!("bark \"{line}\""),
        StoryAction::Infect { id, def, delay } => format!("infect {id} with {def} after {delay}s"),
        StoryAction::Remove(id) => format!("remove {id}"),
        StoryAction::Win => "win the level".into(),
        StoryAction::Lose => "lose the level".into(),
    }
}

/// The words of a consequence that has some (a bark, a text fact), for a text field.
pub fn words(consequence: &Consequence<StoryAction>) -> Option<&str> {
    match consequence {
        Consequence::Act(StoryAction::Bark(line)) => Some(line),
        Consequence::SetFact {
            value: FactValue::Text(t),
            ..
        } => Some(t),
        _ => None,
    }
}

/// Replace those words.
pub fn set_words(consequence: &mut Consequence<StoryAction>, new: String) {
    match consequence {
        Consequence::Act(StoryAction::Bark(line)) => *line = new,
        Consequence::SetFact {
            value: FactValue::Text(t),
            ..
        } => *t = new,
        _ => {}
    }
}

/// Which part of a story a number belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Criterion(usize),
    Consequence(usize),
}

/// The number a part carries that `<` / `>` can step, and the step: a count, seconds,
/// coins, a wave. `None` = nothing to step.
pub fn number(story: &GameStory, part: Part) -> Option<(i64, i64)> {
    match part {
        Part::Criterion(n) => match criteria(story).nth(n)? {
            Criterion::IntCmp { key, value, .. } => Some((*value, int_step(key))),
            _ => None,
        },
        Part::Consequence(n) => match story.consequences.get(n)? {
            Consequence::Act(StoryAction::GiveCoins(v) | StoryAction::Heal(v)) => {
                Some((i64::from(*v), 10))
            }
            Consequence::Act(
                StoryAction::SpawnEnemies { count: v, .. }
                | StoryAction::GiveAmmo { rounds: v, .. },
            ) => Some((i64::from(*v), 1)),
            Consequence::AddInt { delta, .. } => Some((*delta, 1)),
            _ => None,
        },
    }
}

fn int_step(key: &str) -> i64 {
    if key == keys::LEVEL_SECONDS { 15 } else { 1 }
}

/// Step that number by `steps` steps (never below 0, or 1 for a count).
pub fn step_number(story: &mut GameStory, part: Part, steps: i64) {
    let Some((now, step)) = number(story, part) else {
        return;
    };
    let next = now.saturating_add(step.saturating_mul(steps)).max(0);
    let count = u32::try_from(next).unwrap_or(u32::MAX).max(1);
    match part {
        Part::Criterion(n) => {
            if let Some(Criterion::IntCmp { value, .. }) = criterion_mut(story, n) {
                *value = next;
            }
        }
        Part::Consequence(n) => match story.consequences.get_mut(n) {
            Some(Consequence::Act(StoryAction::GiveCoins(v) | StoryAction::Heal(v))) => {
                *v = u32::try_from(next).unwrap_or(u32::MAX);
            }
            Some(Consequence::Act(
                StoryAction::SpawnEnemies { count: v, .. }
                | StoryAction::GiveAmmo { rounds: v, .. },
            )) => *v = count,
            Some(Consequence::AddInt { delta, .. }) => *delta = next,
            _ => {}
        },
    }
}

/// Turn a criterion round: a `BoolIs` flips what it expects, anything else is wrapped in
/// (or unwrapped from) `Not`.
pub fn flip_criterion(story: &mut GameStory, n: usize) {
    let Some(c) = criterion_mut(story, n) else {
        return;
    };
    *c = match c.clone() {
        Criterion::BoolIs { key, expected } => Criterion::BoolIs {
            key,
            expected: !expected,
        },
        Criterion::Not(inner) => *inner,
        other => Criterion::Not(Box::new(other)),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choices() -> Choices {
        Choices {
            zones: vec!["yard".into()],
            named: vec!["gate".into()],
            enemies: vec!["defs/Bunny.ron".into()],
            crawls: vec!["l1_crawl_door".into()],
            choosing: vec!["l1_crawl_door".into()],
            loot: vec!["crate".into()],
        }
    }

    #[test]
    fn a_new_story_round_trips_through_ron() {
        let mut list = StoryList::default();
        let name = free_name(&list);
        list.0.push(new_story(&name));
        assert_eq!(free_name(&list), "Story 2");
        let back: Vec<GameStory> = turbofacts::persistence::stories_from_ron(&list.text()).unwrap();
        assert_eq!(StoryList(back), list);
    }

    #[test]
    fn the_menus_offer_what_the_level_has() {
        let when: Vec<String> = conditions(&choices()).into_iter().map(|c| c.0).collect();
        for wanted in [
            "enters yard",
            "gate destroyed",
            "5 Bunny killed",
            "l1_crawl_door: option 1",
        ] {
            assert!(when.iter().any(|w| w == wanted), "{wanted} in {when:?}");
        }
        let then: Vec<String> = actions(&choices()).into_iter().map(|c| c.0).collect();
        for wanted in [
            "hunters in yard",
            "remove gate",
            "show l1_crawl_door",
            "loot crate",
        ] {
            assert!(then.iter().any(|w| w == wanted), "{wanted} in {then:?}");
        }
    }

    #[test]
    fn criteria_are_one_list_over_the_rules() {
        let mut story = new_story("s");
        story.rules.push(Rule {
            name: "more".into(),
            criteria: vec![Criterion::IntCmp {
                key: keys::LEVEL_SECONDS.into(),
                op: NumOp::Ge,
                value: 60,
            }],
        });
        assert_eq!(criteria(&story).count(), 2);
        step_number(&mut story, Part::Criterion(1), 2);
        assert_eq!(number(&story, Part::Criterion(1)), Some((90, 15)));
        flip_criterion(&mut story, 0);
        assert!(
            criteria(&story)
                .next()
                .unwrap()
                .describe()
                .ends_with("false")
        );
        flip_criterion(&mut story, 1);
        assert!(matches!(criteria(&story).nth(1), Some(Criterion::Not(_))));
        remove_criterion(&mut story, 0);
        assert_eq!(story.rules.len(), 1, "the emptied rule went");
        add_criterion(&mut story, Criterion::AnyOf(Vec::new()));
        assert_eq!(criteria(&story).count(), 2);
    }

    #[test]
    fn counts_step_but_stay_above_nothing() {
        let mut story = new_story("s");
        story.consequences = actions(&choices())
            .into_iter()
            .filter(|(label, _)| label == "hunters in yard" || label == "coins")
            .map(|(_, c)| c)
            .collect();
        step_number(&mut story, Part::Consequence(0), -10);
        assert_eq!(number(&story, Part::Consequence(0)), Some((0, 10)), "coins");
        step_number(&mut story, Part::Consequence(1), -10);
        assert_eq!(
            number(&story, Part::Consequence(1)),
            Some((1, 1)),
            "a count stays 1"
        );
        assert_eq!(describe(&story.consequences[1]), "1 Alien in yard, hunting");
    }

    #[test]
    fn words_are_edited_in_place_and_the_objective_is_found() {
        let mut c = Consequence::Act(StoryAction::Bark("hi".into()));
        set_words(&mut c, "hello".into());
        assert_eq!(words(&c), Some("hello"));
        let mut list = StoryList(vec![new_story("s")]);
        assert_eq!(list.objective(), None);
        assert!(!list.set_objective("x"));
        list.0[0]
            .init_facts
            .push((keys::OBJECTIVE_TEXT.into(), FactValue::Text("Hold".into())));
        assert!(list.set_objective("Hold on"));
        assert_eq!(list.objective().as_deref(), Some("Hold on"));
    }
}
