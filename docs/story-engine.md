# Story engine: gaps and plan

Facts and stories (`turbofacts/`, glue in `src/facts/`) script a level: systems write facts,
stories wait on them and fire consequences. This plan comes from comparing it with the
Kotlin original in `turbo-rocket-ultra` (`core/src/main/kotlin/turbofacts/`, `story/`, its
`story-roadmap.md`). Content creation is the priority, so the order is what limits a level
designer most.

## Where we stand

Ahead of the Kotlin engine: consequences are data (Kotlin's were lambdas, so code only),
stories load per level from RON and are checked by `--validate`, crawls are triggered by
stories and report back (`CrawlFinished.<id>`; Kotlin's conversation UI was never started
by anything), `exclusive` and the `Any`/`All` criteria are used, `Objective.*` /
`ObjectiveText` drive the HUD, and infestation and townsfolk publish their own facts.

The gaps, in short: stories watch the game but can barely change it (four effects:
`crawl:<id>`, `level_starting`, `level_complete`, `level_failed`); gameplay never reads a
fact; `repeat` did nothing; no time, no places, no named entities, nothing kept between
levels, no choices, and no way to see what the engine is doing.

## Step 1: engine fixes and visibility

- **Story debug panel** (F11 in a match, not in the character editor): every fact, every
  story with its state (waiting / fired / held) and each criterion of a waiting story
  marked pass/fail, plus the last stories fired with the level time they fired at.
- **`LevelSeconds`**: whole seconds since the stories started (the intro flight doesn't
  count), on virtual time so the pause menu and modal crawls stop it.
- **`repeat` means something**: before, a fired story only re-armed on re-activation, and
  stories are rebuilt fresh each match, so `repeat` had no effect. Now a `repeat: true`
  story re-arms once its rules stop passing and fires again the next time they pass (edge
  triggered, so a rule that stays true does not fire every frame). The default is `false`:
  fire once per level, which is what every shipped story relies on.
- **Stories stop outside a match**: `StoryStore::deactivate` on leaving `InGame`.
- **More comparisons**: `NumOp` gains `Ge`, `Le`, `Ne`.
- Cleanup: the unused `Criterion::to_token` (half of the Kotlin text format) and a stray
  tracked `game_integration.rs.tmp.*` file.

## Step 2: stories act on the world (done)

A typed, game-side action list, so `turbofacts` stays generic and `--validate` can check
every argument (enemy defs exist, markers exist, ...).

- `Consequence::Act(..)` carrying game data, or a game-side `StoryAction` enum in its own
  field of a story (decided when building: whichever keeps the RON plainest).
- First actions: `SpawnWave` / `SpawnEnemies { def, count, at: marker }`, `DropItem { def, at }`,
  `DropLoot { table, at }`, `GiveWeapon`, `GiveCoins`, `OpenTiles` / `CloseTiles` (a named
  region: barricades, doors; through `MapGraph::open`/`close` so the flow field follows),
  `Music { mood }` / a stinger, `Lighting(preset)`, `CameraShake`, `Bark(text)`.
- **Waves wait on facts**: `WaveDef::wait_for: Option<String>` (a bool fact), so "the
  next wave comes once `ItemFound.generator`" or "after the intro crawl" is data. The
  Kotlin game's `AcceleratingSpawns` (a fact the spawner read) is the same idea.
- `MapStartMessage` / `MapSuccessMessage` / `MapFailMessage`: the Kotlin keys are gone;
  the card between levels shows the `LevelWonText` / `LevelLostText` text facts instead
  (`campaign::ending_text`). A start message is the intro crawl.

As built: `Consequence::Act(A)` in `turbofacts` (generic over the game's action type,
`NoAction` by default, delivered as `StoryAct<A>` messages), `StoryAction` + `Place` in
`src/facts/actions.rs`, music in `music::game_music_plugin` (`StoryMusic`), barks through
`gore::barks::Say`, `wait:` on a `[waves]` line (`WaveDef::wait_for`, `WaveManager::held`).
Story enemies are counted in `LevelTracker::story_aliens` and don't eat into a wave
(`SpawnAlien::for_wave`). `OpenTiles` / `CloseTiles` moved to step 3: a barricade is a
placement, so it wants named placements first (`Destroy(id)`).

## Step 3: places and named things (done)

- **Zones** in the `.map` (`[zones]`, a name and a rectangle, map coordinates; drawn and
  edited in the campaign editor): `Entered.<zone>` (bool, latched), `PlayersIn.<zone>` and
  `EnemiesIn.<zone>` (counts). Covers "reach the shed", "hold the garage", the Kotlin
  game's touched objectives.
- **Named placements**: an `id` on a `[placements]` line; its death or destruction sets
  `Destroyed.<id>`, and actions can target it.
- **Kills per kind**: `Killed.<def stem>` counts, so "kill the queen" needs no boss code.
  Then `BossIsDead` / `AllObjectivesAreTouched` and the two unused base stories go.

As built: `MapFile::zones` (`Zone { name, area: Region }`, `[zones]`, cut and moved by
`compose`), `TilePlacement::id` (`| id:`), `src/facts/world.rs` (`LevelZones`,
`StoryId`, `EnemyKind`, the zone / destroyed / kill facts), `Remove(id)`,
`Place::Zone` / `Place::Named`. The Kotlin leftovers (`BossIsDead`,
`AllObjectivesAreTouched`, `TargetEnemyKillCount`, `WaveSize`, the `Map*Message` keys,
the boss and kill-count stories) are gone. Not done: drawing zones in the campaign
editor (they are typed into the `.map` for now).

## Step 4: campaign memory (done)

Facts with a `Campaign.` prefix survive from level to level (copied out before the reset
at match start, back in after) and are saved with campaign progress through the existing,
unused `turbofacts::persistence::{save_facts, load_facts}`. A `SaveExists`-style fact
says whether this is a fresh run. Lets level 4 remember the dog saved in level 2.

As built (`src/campaign/memory.rs`): the memory lives on `Campaign` and is seeded over the
stories' starting values in `activate_stories`; it is taken from the facts when a level
is won (`remember_the_level`, on the intermission card) and saved as a `CampaignSave`
(campaign, level, coins, facts) in `campaign-save.ron`, not through `save_facts` (a run is
more than its facts). `CampaignLevel` and `CampaignContinued` are set on every level;
Continue on the menu resumes the save.

## Step 5: choices (done)

Typewriter crawls get `choices: [(text: "..", sets: "<fact>")]` on a page; picking one
sets the bool fact and turns the page. Stories branch on it like on anything else, and
with step 4 the branch can carry across levels.

As built: `CrawlSpec::choices` (`CrawlChoice { text, sets }`), shown under the last page;
`MoveCrawlChoice` moves the highlight, `AdvanceCrawl` picks and `CrawlChose` reports it
(all in `lava_ui_builder::crawl`, `CrawlProgress::move_choice` / `choosing`, tested). The
game forwards up / down and sets the fact (`src/crawl/mod.rs`); `--validate` checks the
crawl and counts the facts as settable.

## The sample

`assets/campaigns/stories/` (pick it on the player setup screen, or
`--play --campaign stories`): **Mrs Berg's Gate** has a `gate` and a `yard` zone, a
`barricade` a choice removes, `mrs_berg` watched by `Destroyed`, a wave that waits for
`Objective.berg`, `Killed.clown_devil` and `LevelSeconds` rewards; **The Square** starts
differently for `Campaign.BergSaved` / `BergLeft` / `BergLost` and `CampaignContinued`,
and ambushes on `Entered.square`.

## Later, if wanted

- A choice also sets `Chose.<crawl id>` (which one, from 1), so `sets` is optional. A
  choice that runs actions itself was left out: the crawl crate stays generic, and a story
  on the fact does the same.

- Zones and placement ids are drawn and named in the campaign editor (tools 4 and 5),
  on levels cut from a base map.

- A story editor in the campaign editor: done for what the menus offer (STORIES under a
  level: add, rename, remove stories; conditions and actions from what the level has;
  numbers and words edited in place). Anything else (`AnyOf`, `DropItem`, `Tile` places,
  `init_facts`) is shown and kept, but written by hand. Editing rewrites the story file,
  dropping comments inside it.
- OR inside a story: done, `Criterion::AnyOf` / `AllOf` / `Not` (nesting, checked by
  `--validate`, shown as `(a or b)` in the F11 panel).
