//! Well-known fact keys. The Rust analog of Kotlin's `Factoids` object — a central place
//! for the string keys used across systems so they don't drift.

pub const LEVEL_STARTED: &str = "LevelStarted";
pub const LEVEL_COMPLETE: &str = "LevelComplete";
pub const LEVEL_FAILED: &str = "LevelFailed";
pub const GOTO_NEXT_LEVEL: &str = "GotoNextLevel";
/// Whole seconds since the level's stories started (the game's own clock: pausing and
/// modal crawls stop it). For timed stories: `IntCmp(key: "LevelSeconds", op: Ge, value: 180)`.
pub const LEVEL_SECONDS: &str = "LevelSeconds";

/// Facts named `Campaign.<something>` are carried from level to level and saved with the
/// run (the game's campaign memory).
pub const CAMPAIGN_PREFIX: &str = "Campaign.";
/// The level being played in its campaign, from 1.
pub const CAMPAIGN_LEVEL: &str = "CampaignLevel";
/// True when the run was picked up from a save (Continue), not started fresh.
pub const CAMPAIGN_CONTINUED: &str = "CampaignContinued";

/// Prefix of a level's own objectives: a bool fact `Objective.<name>` per objective, false
/// until done. Clearing the aliens only wins once every one is true.
pub const OBJECTIVE_PREFIX: &str = "Objective.";
/// True when every `Objective.*` fact is true (or there are none); derived by the game.
pub const OBJECTIVES_DONE: &str = "ObjectivesDone";
/// Text the HUD shows as the current objective, set by a level's stories. Empty = none.
pub const OBJECTIVE_TEXT: &str = "ObjectiveText";
/// Text the card between levels shows when the level is won, set by a level's stories
/// (a `\n` starts a new line). Empty = the card's own words.
pub const LEVEL_WON_TEXT: &str = "LevelWonText";
/// Text the card shows when the level is lost, in place of "The neighbourhood has fallen".
pub const LEVEL_LOST_TEXT: &str = "LevelLostText";

pub const ENEMY_KILL_COUNT: &str = "EnemyKillCount";
pub const ENEMY_COUNT: &str = "EnemyCount";
pub const ALIENS_TO_SPAWN: &str = "AliensToSpawn";

/// Derived win/lose condition bools that stories read (set by `derive_world_facts`).
pub const ALL_ALIENS_DEAD: &str = "AllAliensDead";
pub const ALL_PLAYERS_DEAD: &str = "AllPlayersDead";
pub const TOO_MANY_ALIENS_ESCAPED: &str = "TooManyAliensEscaped";

pub const ALIENS_ESCAPED: &str = "AliensEscaped";
pub const ALIENS_ESCAPED_CUTOFF: &str = "AliensEscapedCutoff";

pub const SHOTS_FIRED: &str = "ShotsFired";
pub const SHOTS_HIT: &str = "ShotsHit";

pub const CURRENT_WAVE: &str = "CurrentWave";
pub const WAVE_COUNT: &str = "WaveCount";
pub const ALL_WAVES_DONE: &str = "AllWavesDone";

pub const LIVING_PLAYER_COUNT: &str = "LivingPlayerCount";
pub const COINS: &str = "Coins";

/// Prefix of a [`StoryEffect`](crate::messages::StoryEffect) that shows a story crawl:
/// `Emit(effect: "crawl:level_01_intro")` shows `assets/crawls/level_01_intro.ron`.
pub const CRAWL_EFFECT_PREFIX: &str = "crawl:";
/// True while a crawl is on screen or queued.
pub const CRAWL_SHOWING: &str = "CrawlShowing";

/// Set true once crawl `id` has run to its end (or been skipped), so a story can follow
/// on from it.
pub fn crawl_finished(id: &str) -> String {
    format!("CrawlFinished.{id}")
}

/// Which choice of crawl `id` was picked, counted from 1 (0 = none yet): every pick sets
/// it, beside the choice's own `sets` fact.
pub fn chose(id: &str) -> String {
    format!("Chose.{id}")
}

/// True once a player has stood in zone `name` (a map's `[zones]`).
pub fn entered(zone: &str) -> String {
    format!("Entered.{zone}")
}

/// How many living players stand in zone `name` now.
pub fn players_in(zone: &str) -> String {
    format!("PlayersIn.{zone}")
}

/// How many enemies stand in zone `name` now.
pub fn enemies_in(zone: &str) -> String {
    format!("EnemiesIn.{zone}")
}

/// How many neighbours and townsfolk (out of doors) stand in zone `name` now.
pub fn neighbours_in(zone: &str) -> String {
    format!("NeighboursIn.{zone}")
}

/// True once the placement named `id` is dead or gone.
pub fn destroyed(id: &str) -> String {
    format!("Destroyed.{id}")
}

/// How many enemies of `kind` (their def's file stem; the built-in alien is `Alien`)
/// have been killed.
pub fn killed(kind: &str) -> String {
    format!("Killed.{kind}")
}

/// Set true when a player picks up a story item (`ItemKind::Key { id }`).
pub fn item_found(id: &str) -> String {
    format!("ItemFound.{id}")
}

/// The crawl a story effect asks for, if it is a crawl effect: `"crawl:intro"` -> `"intro"`.
pub fn crawl_effect(effect: &str) -> Option<&str> {
    effect
        .strip_prefix(CRAWL_EFFECT_PREFIX)
        .map(str::trim)
        .filter(|id| !id.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crawl_effects_name_their_crawl() {
        assert_eq!(crawl_effect("crawl:intro"), Some("intro"));
        assert_eq!(crawl_effect("crawl: intro "), Some("intro"));
        assert_eq!(crawl_effect("crawl:"), None);
        assert_eq!(crawl_effect("level_complete"), None);
    }
}
