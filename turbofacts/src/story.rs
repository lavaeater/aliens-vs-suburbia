use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

use super::consequence::{Consequence, NoAction};
use super::criterion::Criterion;
use super::fact_value::FactValue;
use super::facts_resource::Facts;

/// A named conjunction of [`Criterion`]s — passes when all criteria pass (AND).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rule {
    #[serde(default = "default_rule_name")]
    pub name: String,
    pub criteria: Vec<Criterion>,
}

fn default_rule_name() -> String {
    "Rule".to_string()
}

impl Rule {
    pub fn passes(&self, facts: &Facts) -> bool {
        self.criteria.iter().all(|c| c.evaluate(facts))
    }
}

/// A data-driven story!
///
/// Fires its consequences once all its rules pass. Mirrors Kotlin's
/// `TurboStory`, including the `repeat`/`exclusive` flags, a silent initializer that seeds
/// facts, and the fire-once latch (`finished`/`needs_init`).
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(bound(serialize = "A: Serialize", deserialize = "A: Deserialize<'de>"))]
pub struct Story<A = NoAction> {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Fire again each time the rules pass anew: a repeating story re-arms once its rules
    /// stop passing (edge triggered, so rules that stay true fire it once). `false`, the
    /// default, fires once per level.
    #[serde(default, skip_serializing_if = "is_false")]
    pub repeat: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub exclusive: bool,
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub consequences: Vec<Consequence<A>>,
    /// Facts seeded silently when the story is (re)initialized. The analog of the Kotlin
    /// `initializer` block's `silent { setFact... }` calls.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub init_facts: Vec<(String, FactValue)>,

    #[serde(skip, default = "default_true")]
    needs_init: bool,
    #[serde(skip)]
    finished: bool,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde's skip_serializing_if hands a reference
const fn is_false(b: &bool) -> bool {
    !*b
}

const fn default_true() -> bool {
    true
}

impl<A: Clone> Story<A> {
    /// Builds a story with default flags (repeat=false, exclusive=false, no init facts).
    /// The [`crate::facts::builder`] DSL is the ergonomic front end for this.
    pub fn new(
        name: impl Into<String>,
        rules: Vec<Rule>,
        consequences: Vec<Consequence<A>>,
    ) -> Self {
        Self {
            name: name.into(),
            description: String::new(),
            repeat: false,
            exclusive: false,
            rules,
            consequences,
            init_facts: Vec::new(),
            needs_init: true,
            finished: false,
        }
    }

    /// Total criteria count — the specificity score used to order stories most-specific-first.
    pub fn specificity(&self) -> usize {
        self.rules.iter().map(|r| r.criteria.len()).sum()
    }

    pub fn passes(&self, facts: &Facts) -> bool {
        self.rules.iter().all(|r| r.passes(facts))
    }

    /// Seeds `init_facts` (silently) if this story needs initialization, and clears the
    /// finished latch for repeatable stories.
    pub fn initialize(&mut self, facts: &mut Facts) {
        if !self.needs_init {
            return;
        }
        self.needs_init = false;
        if self.repeat && self.finished {
            self.finished = false;
        }
        let seeds = self.init_facts.clone();
        facts.silent(|f| {
            for (key, value) in seeds {
                f.apply_value(&key, value);
            }
        });
    }

    /// Whether the story has fired and not been re-armed since.
    pub const fn is_finished(&self) -> bool {
        self.finished
    }

    /// Checks the rules and, if they pass, applies consequences. Returns whether it fired.
    /// A fired story latches `finished`; a repeating one is re-armed by the first check
    /// whose rules no longer pass, and fires again when they next do.
    pub fn check_and_apply(
        &mut self,
        facts: &mut Facts,
        effects: &mut Vec<String>,
        acts: &mut Vec<A>,
    ) -> bool {
        if self.finished {
            if self.repeat && !self.passes(facts) {
                self.finished = false;
            }
            return false;
        }
        if !self.passes(facts) {
            return false;
        }
        self.finished = true;
        self.needs_init = true;
        for consequence in &self.consequences {
            consequence.apply(facts, effects, acts);
        }
        true
    }
}

/// Holds all stories (kept sorted most-specific-first), plus the active flag and the
/// dirty `needs_checking` gate. The Rust analog of `TurboStoryManager`.
#[derive(Resource)]
pub struct StoryStore<A: Send + Sync + 'static = NoAction> {
    pub stories: Vec<Story<A>>,
    pub active: bool,
    pub needs_checking: bool,
}

impl<A: Send + Sync + 'static> Default for StoryStore<A> {
    fn default() -> Self {
        Self {
            stories: Vec::new(),
            active: false,
            needs_checking: false,
        }
    }
}

impl<A: Clone + Send + Sync + 'static> StoryStore<A> {
    pub fn add(&mut self, story: Story<A>) {
        self.stories.push(story);
        self.stories
            .sort_by_key(|a| std::cmp::Reverse(a.specificity()));
    }

    pub fn add_all(&mut self, stories: impl IntoIterator<Item = Story<A>>) {
        for story in stories {
            self.add(story);
        }
    }

    /// Activates the store and initializes every story (seeding their `init_facts`). Also
    /// arms a check so stories evaluate on the next `check_stories` run.
    pub fn activate(&mut self, facts: &mut Facts) {
        self.active = true;
        self.needs_checking = true;
        for story in &mut self.stories {
            story.initialize(facts);
        }
    }

    pub const fn deactivate(&mut self) {
        self.active = false;
    }
}
