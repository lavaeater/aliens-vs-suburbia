//! Game-side glue for the [`turbofacts`] engine. The engine itself (facts store, criteria,
//! stories, persistence) now lives in the standalone `turbofacts` crate; this module hosts
//! only [`FactsGameIntegrationPlugin`], which wires that engine into this game's ECS state,
//! and re-exports the engine API so existing `crate::facts::*` paths keep working.

pub mod actions;
pub mod debug_panel;
pub mod game_integration;
pub mod world;

pub use actions::{StoryAction, StoryActionsPlugin};
pub use debug_panel::StoryPanelPlugin;
pub use game_integration::FactsGameIntegrationPlugin;
pub use world::{EnemyKind, StoryId, WorldFactsPlugin};
pub use turbofacts::*;

/// A story of this game: its consequences may `Act` ([`StoryAction`]).
pub type GameStory = turbofacts::story::Story<StoryAction>;
/// The game's story store.
pub type GameStoryStore = turbofacts::story::StoryStore<StoryAction>;

/// A story file of this game (`turbofacts::persistence::load_stories` for our actions).
pub fn load_game_stories(path: impl AsRef<std::path::Path>) -> std::io::Result<Vec<GameStory>> {
    turbofacts::persistence::load_stories(path)
}

