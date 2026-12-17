use bevy::app::{App, Plugin, Update};
use bevy::prelude::IntoScheduleConfigs;

use super::facts_resource::Facts;
use super::consequence::NoAction;
use super::messages::{FactChanged, SetFact, StoryAct, StoryEffect, StoryFired};
use super::story::StoryStore;
use super::systems::{apply_set_fact, arm_story_check, check_stories, emit_fact_changes};

/// Registers the facts subsystem: the [`Facts`] store and [`StoryStore`] resources, the
/// fact/story messages, and the chained systems that drive story reactions.
///
/// `A` is the game's story action type (`Consequence::Act`), delivered as
/// [`StoryAct<A>`](super::StoryAct) messages; [`NoAction`] for none.
pub struct FactsPlugin<A = NoAction>(std::marker::PhantomData<A>);

impl<A> Default for FactsPlugin<A> {
    fn default() -> Self {
        Self(std::marker::PhantomData)
    }
}

impl<A: Clone + Send + Sync + 'static> Plugin for FactsPlugin<A> {
    fn build(&self, app: &mut App) {
        app.init_resource::<Facts>()
            .init_resource::<StoryStore<A>>()
            .add_message::<FactChanged>()
            .add_message::<SetFact>()
            .add_message::<StoryEffect>()
            .add_message::<StoryFired>()
            .add_message::<StoryAct<A>>()
            // Order matters (a shared dirty-flag chain, see docs/turbofacts.md):
            //   apply_set_fact   drain SetFact -> Facts
            //   emit_fact_changes drain Facts dirty -> FactChanged
            //   arm_story_check  FactChanged -> StoryStore.needs_checking
            //   check_stories    evaluate + apply consequences (re-dirties Facts)
            .add_systems(
                Update,
                (
                    apply_set_fact,
                    emit_fact_changes,
                    arm_story_check::<A>,
                    check_stories::<A>,
                )
                    .chain(),
            );
    }
}
