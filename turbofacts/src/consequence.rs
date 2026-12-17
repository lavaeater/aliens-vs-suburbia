use serde::{Deserialize, Serialize};

use super::fact_value::FactValue;
use super::facts_resource::Facts;

/// What a story does when its rules pass.
///
/// The Rust analog of Kotlin's `Consequence`
/// interface. Pure fact writes apply directly to [`Facts`]; side effects that need other
/// systems (cutscenes, UI, state transitions) are surfaced as a named [`StoryEffect`] that
/// the relevant plugin handles, keeping the facts module dependency-free.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Consequence<A = NoAction> {
    SetFact {
        key: String,
        value: FactValue,
    },
    AddInt {
        key: String,
        delta: i64,
    },
    /// Emits a [`StoryEffect`] with this name for game systems to react to.
    Emit {
        effect: String,
    },
    /// A typed action for the game to carry out (`A` is the game's own action type),
    /// surfaced as a [`StoryAct`](super::StoryAct) message. Typed, unlike `Emit`, so the
    /// game can check every argument when the story loads.
    Act(A),
}

/// The action type of a story store that has none: no value exists, so `Act` can't be
/// written. The default `A` for [`Consequence`] and [`Story`](super::Story).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoAction {}

impl<A: Clone> Consequence<A> {
    /// Applies the consequence. Fact writes mutate `facts`; `Emit` pushes a named effect
    /// onto `effects` and `Act` its action onto `acts`, for the caller to dispatch as
    /// messages.
    pub fn apply(&self, facts: &mut Facts, effects: &mut Vec<String>, acts: &mut Vec<A>) {
        match self {
            Self::SetFact { key, value } => match value {
                FactValue::Bool(b) => facts.set_bool(key, *b),
                FactValue::Int(i) => facts.set_int(key, *i),
                FactValue::Float(f) => facts.set_float(key, *f),
                FactValue::Text(t) => facts.set_text(key, t.clone()),
                FactValue::TextList(_) | FactValue::TextSet(_) => {
                    bevy::log::warn!("SetFact consequence on '{}' ignores collection values", key);
                }
            },
            Self::AddInt { key, delta } => {
                facts.add_to_int(key, *delta);
            }
            Self::Emit { effect } => effects.push(effect.clone()),
            Self::Act(action) => acts.push(action.clone()),
        }
    }
}
