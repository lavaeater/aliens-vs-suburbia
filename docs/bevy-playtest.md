# bevy_playtest: a bot that plays the game under `cargo test`

Status: **steps 0-4 in place** (2026-12-15, branch `bevy-playtest`): replays, campaign-wide
runs, match rules, co-op, a seed sweep, a CI workflow. See *The
playtests*, *Determinism* and *Findings fixed*. Crate:
<https://github.com/mcanevet/bevy_playtest>, read at 0.39.0 (last commit 2026-12-15, built for
Bevy 0.20.1).

```bash
cargo test --features playtest --test playtest -- --ignored --test-threads=1
```

Each run's report is kept in `target/playtest/<scenario>.json`.

`docs/playtest.md` ("Crashes") asks for "a stupid player-ai ... walking hither and dither and
basically playing the game to find crashes". This crate is that, plus a set of judges that fail a
plain `cargo test` when something goes wrong.

## What it is

- **Takeover.** With the `playtest` feature built in and `BEVY_PLAYTEST_SCENARIO` set, our own
  binary runs headless: winit is dropped for a schedule loop, rendering, assets and audio stay
  (so a GPU adapter is still needed). Without the env var the plugin does nothing, and in
  normal/release builds there is no bevy_playtest code at all (an optional dep, switched on
  through a self dev-dependency only for test builds).
- **Bots.** `chaos` (seeded random keys/clicks at 10 Hz; `explore: true` remembers what it tried
  on each screen, clicks real UI widgets, backs out with Escape, tries 27 common keys and
  Ctrl/Shift/Alt combos) or `synthetic_keyboard` (frame-indexed script). Any bot can also have
  scripted mouse clicks/motion/scroll and **gamepads** (`gamepad_connects`,
  `gamepad_buttons`, `gamepad_axes`, driving the real Bevy gamepad pipeline). `bots: [...]` is
  co-op: several scripted players on one keyboard (keyboard-only in v1).
- **Finds our inputs.** The built-in battery scans `src/` for `KeyCode`s, and the
  `input-readers` feature reads Leafwing `InputMap`s by reflection (no Leafwing link; works on
  RON-loaded maps, so `input-bindings.ron` is fine). It reports `declared_but_dead` when a
  bound key was pressed and its action never fired.
- **Oracles on every run.** Non-finite `Transform`, runaway geometry (outside +-1000 and still
  moving away), frozen world (nothing moved for 2 s), panics (status Crash), ERROR logs (WARN is
  a note, or a failure with `strict_warnings`), a guard against a run that saw nothing.
- **Rules we can write** (JSON scenarios, read through reflection of our own types):
  `resource_check`, `stagnant_resource`, `growing_since`, `stays`, `component_check`,
  `forbidden_region`, `eventually_enters`, `entity_stagnation`, `spawn_safety`,
  `pairwise_separation`, `entity_containment`, `nodes_in_bounds`, `action_effect`, ...
  `ensure` plants state before the run (spawn, set a resource, patch a `Name`d entity).
- **Repro tools.** Seeded everything; `verify_replay` runs twice and compares per-frame
  fingerprints; the minimizer delta-debugs a failing input stream down to a short replayable
  key list; seed sweeps with an issues file of known findings; JSON/JUnit reports.

The crate is young and moving fast (0.39 and committed to today); pin the version and expect
to bump it on purpose.

## How it fits this game

What already lines up:

| | |
|---|---|
| Bevy | 0.20.1, same as ours |
| Leafwing | 0.22, same as ours; the reader is tested against it (and against a real game, Theta Wave, with RON-loaded maps) |
| Toolchain | needs Rust 1.97, we are on 1.101 nightly |
| Platforms | Windows is handled (child kill, symlinks); the Linux-only part is the `getrandom` shim |

Frictions to sort out (each has a step in the plan):

1. **We start in the menu.** The battery launches the binary with no arguments, so the bot
   meets Menu -> PlayerSetup. Explore mode will click its way around the menus (worth having),
   but a match needs `--play`. The battery strips only `BEVY_PLAYTEST*` from the child's
   environment, so our own variable passes through: under the `playtest` feature, `main.rs`
   appends the words of `AVS_PLAYTEST_ARGS` to `args` (`--play --level 2 --no-intro --flat`).
2. **Things that pause the world look like a soft-lock.** The intro flight, modal crawls
   (`PauseState::Cutscene`) and the pause menu (Escape, which explore mode presses to "back out")
   stop `Time<Virtual>`. The frozen-world oracle may fire on them. Match scenarios: `--no-intro`,
   leave Escape and the pause binding out of `raw_surface`, and either let the bot advance
   crawls (Enter is in its prior keys) or add a test-only flag that skips crawls. To be measured
   in the spike, not guessed.
3. **Cwd and HOME.** The child runs in a throwaway dir whose top level symlinks to ours, so
   `assets/`, `game-settings.ron` and `input-bindings.ron` still read; new files
   (`campaign-save.ron`, `editor-prefs.ron`) land in the throwaway dir. But a file we *overwrite*
   in place writes through to the real tree: check that a match doesn't rewrite
   `input-bindings.ron`/`retro-settings.ron` (it shouldn't unless a key changes a setting: the
   bot will press Ctrl+K, Ctrl+O, F12, ... so it may). On Windows the symlinks need developer
   mode; without it the run falls back to an empty cwd and our raw `fs` reads of `assets/`
   fail. Bevy's asset server is unaffected (`CARGO_MANIFEST_DIR`).
4. **Logging.** `main.rs` builds `DefaultPlugins.set(LogPlugin { .. })`. bevy_playtest needs its
   own log subscriber in first; the report says `log_capture_available: false` if ours won.
   Check in the spike; the fix is in their lost-log-capture how-to.
5. **Our RNG is seeded from the clock** in `loot/bags.rs:148`, `townsfolk/mod.rs:414`,
   `map/text_format.rs:1002` (seed 0 generators), `main.rs:78`. That doesn't stop a run, but it
   breaks `verify_replay`, the minimizer and seed sweeps. Fix: one `RunSeed` resource, from
   `AVS_SEED` when set, else the clock, which those places draw from.
6. **Other nondeterminism.** Jolt's job system and the music's audio thread. Audio is on its own
   thread and only listens (stingers read state, nothing reads back), so it should not touch the
   fingerprint; Jolt might. If replay diverges in physics, try a single-threaded Jolt job system
   under the feature before anything else.
7. **No audio device / no GPU on CI.** Linux CI needs `mesa-vulkan-drivers` (lavapipe) for the
   renderer; check whether `bevy_seedling` logs an ERROR with no audio device (that fails a run)
   and give it a quiet fallback if so. Local runs on the dev machines have both.
8. **Reflection.** Rules read resources and components through the type registry, and most of
   ours aren't `Reflect` (`LevelTracker`, `AlienCounter`, `TeamWallet`, `WaveManager`,
   `LevelClock` are plain `Resource`s; `Health` already is). Each one a rule names gets
   `#[derive(Reflect)]` + `#[reflect(Resource)]` + `register_type`.
9. **Time.** The battery's timeout is 300 s wall clock and runs are in game seconds at 60 tps;
   a dev build loading a GIS level is slow. Test builds should use the same `opt-level = 3` for
   dependencies (`[profile.test.package."*"]`), and the first scenarios use small levels.

What it will *not* do for us: judge the look (its pixel oracle is 2D only, and the retro canvas is
a 3D render into an image), judge fun or balance, or drive the editors meaningfully (they will at
least get the panic/error/NaN watch if the bot wanders into them from the menu).

## Relation to what we have

- `--validate` checks content without running it; `the_shipped_campaigns_read_and_every_level_loads`
  loads each level. bevy_playtest runs the game.
- `--smoke` drives towers, kills, blasts and throws by itself but has no judge beyond "didn't
  crash". Run it under the harness with a `passive` bot (`AVS_PLAYTEST_ARGS="--play --smoke"`)
  and it gets the NaN / runaway / error-log / panic oracles for free: probably the cheapest
  win in this plan.
- The `--shot` / XWayland notes in CLAUDE.md go away for this: no window at all.

## Spike results (2026-12-15)

What is in:

- `Cargo.toml`: `bevy_playtest` (optional, `input-readers`) behind our `playtest` feature, and a
  `[patch.crates-io]` to `vendor/bevy_playtest`: **0.39.0 doesn't compile on Windows** (its
  symlink code matches a `Result` as an `Option`; one `.ok()` fixes it, see the vendor README).
  Report upstream, then drop the copy.
- **No self dev-dependency.** The README's pattern needs a lib target; on our bin-only package
  cargo warns "ignoring invalid dependency" (the feature still reaches the binary, but by luck).
  It would also make every plain `cargo test` build a second Bevy. Instead the feature is
  explicit and `tests/playtest.rs` is `#![cfg(feature = "playtest")]`, its tests `#[ignore]`d.
  Release purity holds: `cargo tree -e normal` has no `bevy_playtest`.
- `main.rs`: `default_plugins()` (`PlaytestDefaultPlugins` under the feature) and
  `PlaytestPlugin` last. Our `LogPlugin` settings don't get in the way: the group drops
  `LogPlugin` under a scenario, and the report says `log_capture_available: true`.
- `src/playtest.rs`: the game's arguments come from `<scenario>.args` next to the scenario
  (or `AVS_PLAYTEST_ARGS`). It also **rebuilds the run's working folder**. On Windows without
  developer mode the harness can't make its symlinks, so the game started in an empty folder
  (`campaign.ron: path not found`, ERROR, failing the run). And where it *can* link (Linux), the
  links let the bot write into the real tree. **That happened in the first runs:** explore mode
  got from a paused match to the campaign editor, typed into gis_02's name, moved its goal and
  F5-saved; in the character editor's library it imported two models as new defs (all
  reverted). Now `assets/` in the run folder is copies of everything except the media folders
  (`MEDIA`: packs, people, sounds, shaders... linked; a junction on Windows), plus copies of the
  root settings files. Re-running that scenario reached both editors again and the tree stayed
  clean.
- Scenarios in `tests/playtest/`, 60 s each unless noted:
  - `menu_battery`: the built-in battery (20 s, explore mode, no args). Reaches the character
    editor, house editor and player setup. Passes.
  - `smoke`: `--play --smoke --no-intro`, a scripted Enter every 45 frames for the first 20 s.
    Passes; aliens die, coins move.
  - `level_01`: `--play --level 1 --no-intro`, chaos with the match's keys and Enter. Passes.
- About 30-50 s wall time per minute of game on this machine (dev build).

What we learned about scenarios:

- **No explore mode inside a match.** It backs out with Escape whatever keys are listed, so it
  pauses, picks "Quit to menu" and wanders off into the editors. Use plain `chaos` with
  `raw_surface` in a match, and explore only for the menu battery.
- **Crawls need an Enter.** With nobody at the keys the level's modal intro crawl holds
  `Cutscene` for ~20 s, and `frozen_world` fails the run: a paused world looks dead to it.
- `frozen_world` also fired on an idle campaign editor as "phantom writes": something sets
  `Transform`s every frame to the same value. Cheap to look for (a system writing
  `&mut Transform` unconditionally defeats change detection).

What the bot found:

- **A crash (fixed).** Menu -> character editor -> menu -> character editor within a few
  frames: on the second visit the model is already loaded, so the skeleton resolves in the same
  frame `swap_player_model` despawns the player, and `resolve_legs` / `resolve_torso_twist`
  queued inserts onto it. Bevy panics on an insert into a despawned entity. Both now
  `try_insert`/`try_remove`. Other setup systems that insert onto a just-spawned character may
  have the same hole; the battery will say. It showed up on a later run of the same seed only
  because the game isn't deterministic yet (step 3); once it was found it repeated exactly.

Warnings (in the reports, not failing):

- **Jolt refused 3 bodies** in level 1 at frame ~2480: "position must be finite and within
  MAX_POSITION". The NaN-transform oracle didn't fire, so the bad value never reached a
  `Transform`: something hands Jolt a non-finite or huge position. Worth chasing first.
- `bevy_behave`: "Given node (NodeId(18)) result for a non-spawned entity node?" ~60-90 times a
  minute with townsfolk on the level.
- Despawn of an already despawned entity (3-17 a run), a `ChildOf` to a missing parent (8 in
  level 1).
- "Tab navigation error: No tab groups found": Tab is `NextWeapon`, and Bevy's input focus
  also tries to tab between UI nodes.
- A `Camera` with no render graph in the menu/editors.
- Leafwing: `PrevBuildItem`/`NextBuildItem` are disabled until build mode, so a run that never
  builds notes them as "dead wiring" (informational).

Next: chase the Jolt finding, decide which warnings to fix and which to pin
(`run_and_expect_scoped_findings`), then step 2.

## Determinism (2026-12-15)

A playtest run replays exactly: `replay_level_01` (chaos bot in level 1, `verify_replay: true`)
passes, and four traced runs of a 1300-frame chaos run in level 1 came out byte for byte the
same, with Jolt on its usual worker threads. What it took:

- **A run seed** (`src/run_seed.rs`): `--seed N`, else `AVS_SEED`, else under a scenario the
  scenario's seed (`BEVY_PLAYTEST_SEED`, or 1). `run_seed::fresh(salt)` hands out seeds: with a
  run seed they come from the seed, the salt and how many that salt has handed out (so one
  system asking more often doesn't move another's); without one, from the clock as before.
  Used by the generator's "seed 0", the loot bags and the townsfolk.
- **Scene loads finish the frame after they're asked for** (`SyncLoadsPlugin`, playtest only):
  before `handle_internal_asset_events` it waits (wall clock, 30 s cap) until every pending
  `WorldAssetRoot` has loaded. Otherwise a slow disk spawns a character a frame later, and
  everything after shifts.
- **The cloud noise for the intro is waited for** when a run seed is set (`intro/clouds.rs`):
  it's a resource made on a task pool, and when it lands moves every entity id after it.
- **No soundtrack and no sound effects in a playtest.** The band (`rusty_music`) plays on the
  audio clock and spawns, mutes and swaps resources when the audio thread says so, and a
  sound's sampler voice is handed back on the audio thread's time. Both move Bevy's entity ids
  between runs. Gameplay reads entity bits (the hunters' rethink spread, for one) and query
  order follows ids, so a different id is a different game a few hundred frames later.
  `--no-music` (set by itself under a scenario) leaves the band out but keeps the audio engine;
  `gore::sfx::SfxOff` (inserted by `SyncLoadsPlugin`) silences effects.

**How it was found:** `AVS_PLAYTEST_TRACE=<file>` (and `AVS_PLAYTEST_TRACE_FRAMES`, default 600)
makes `TracePlugin` write every frame's transforms (name or components, entity id, position,
rotation, velocity, health) and a count of the entities without one (UI, audio, resources) by
their components. Run the binary twice by hand with the same scenario and diff the files; the
first frame that differs, and the entity ids in it, point at the cause. A run by hand:

```bash
mkdir run1 && cd run1 && CARGO_MANIFEST_DIR=<repo> BEVY_PLAYTEST_SCENARIO=<repo>/tests/playtest/level_01.json \
  BEVY_PLAYTEST_REPORT=report.json AVS_PLAYTEST_TRACE=trace.txt <repo>/target/debug/aliens-vs-suburbia.exe
```

(`CARGO_MANIFEST_DIR` so the asset server finds `assets/`; `BEVY_PLAYTEST_SEED=<n>` for a sweep
member's seed.) The tracer keeps its state in a static, not a resource: a resource is an entity,
and adding one shifted every id after it, so the traced run wasn't the run it traced. What it rules out on the way: Jolt
is deterministic in call order and sorts its contact events; the hash maps are Bevy's fixed
hasher; nothing in gameplay reads `Time<Real>` or `Instant`.

## The playtests (2026-12-15)

`cargo test --features playtest --test playtest -- --ignored --test-threads=1` runs:

| test | what | args |
|---|---|---|
| `menu_battery` | the built-in battery: explore mode from the menu (20 s) | none |
| `smoke` | `--smoke` drives the fight, the bot presses Enter | `--play --smoke --no-intro` |
| `level_01` | chaos bot in level 1, with the match rules | `--play --level 1 --no-intro` |
| `replay_level_01` | the same, 30 s, run twice: the fingerprints must match | as `level_01` |
| `coop_level_01` | keyboard player + a pad (left stick walks, right aims, R2 fires) | `--players 2` |
| `campaigns` | every level of every campaign, 50 s each, won after 30 s | `--campaign c --level n --win-after 30` |
| `sweep_level_01` | `level_01` from five seeds, two at a time, gated by an issues file | as `level_01` |

`sweep_level_01` gates on `tests/playtest/bevy_playtest.issues.json` (absent while there are no
known issues): a finding recorded there as open passes with a note, a new one fails. Record
with `BEVY_PLAYTEST_UPDATE_ISSUES=1`.

`campaigns` writes its scenarios to `target/playtest/scenarios/` (a seeded scripted player,
`scripted_player` in `tests/playtest.rs`), runs them all and lists the failures at the end. Each
run goes level -> intermission card -> the next level, so the hand-over between levels (the
`Campaign.*` facts, the card, a fresh `LevelTracker`) is covered too. A new campaign or level
is picked up by itself.

Game flags made for this, useful by hand too: `--seed N` (same game every run), `--no-music`,
`--win-after <secs>` (every level won after that much level time), `--players N` (keyboard plus
pads, without the setup screen).

**Rules** (`tests/playtest/match_invariants.json`, used by `level_01`, `coop_level_01` and every
campaign run): `AlienCounter.count`, `LevelTracker.aliens_killed` and
`LevelTracker.aliens_left_to_spawn` never below zero, and no alien or player under the world
(y < -30) or off the map's west/north edge (x or z < -5). For that, `TeamWallet`,
`AlienCounter`, `LevelTracker`, `LevelClock` and `TownCensus` are reflected resources and
`Alien` a reflected component. Not yet: the east/south edges (they depend on the level; the
campaign test could read the map size), aliens reaching the goal (`eventually_enters`, needs the
goal's position), stuck walkers (`entity_stagnation`; aliens stand still to punch, so it needs a
precondition).

The Salem approach can run for minutes without spawning a monster. In
`level_01` and `coop_level_01`, the progress check also samples
`PlayerProgress` every 0.1 seconds. It records half-unit positions and eight
facing directions by player slot. For a downed player it tracks the remaining
seconds to bleed-out. The ten-second revive window can span an entire
eight-second stall check. An idle team in an unchanging world still
triggers the stall check. The chaos bot may never visit the address. Run
`cargo test salem_waits` for the scripted transition and victory conditions.

**Reports**: `target/playtest/<name>.json`, plus `<name>.junit.xml` for CI.

**CI**: `.github/workflows/playtest.yml`, on pull requests to `main`, every push, nightly and
by hand, on Ubuntu with Mesa's lavapipe:
the release purity check (`cargo tree -e normal` has no `bevy_playtest`), `--validate`, the
playtests, reports uploaded, JUnit published. **It has not run on GitHub yet**: the submodules
are SSH URLs (rewritten to HTTPS; a private one needs a token), and there's no sound device on a
runner, which may log an error from the audio backend and fail every run. Expect a round of
fixes on its first run.

**Upstream**: `docs/upstream/bevy_playtest-windows-issue.md` is a draft issue (the Windows
compile fix, the empty working folder without symlink rights, notes). Not posted.

## Findings fixed (2026-12-15, second round)

With runs that replay, each warning could be traced to its frame and entity
(`AVS_PLAYTEST_TRACE_FROM`), and most were real bugs:

- **Townsfolk sank through hilly levels.** `ground_follow::adopt_walkers` took players and
  aliens only, so townsfolk stood on the terrain collider as plain bodies; 11 of 16 in level 1
  sank through it and walked about 60 m under the map a minute in. They're adopted now, and
  the `nobody_under_the_world` rule watches `Neighbour`s too.
- **Thrown balls and gibs fell through the terrain** (a 6 cm sphere at 12 m/s crosses a
  heightfield between two 20 Hz steps), kept falling, and at kilometres down Jolt refused to
  re-create their bodies: the "position must be finite" warning. A new `SweptCcd` component
  (Avian's name; Jolt's `MotionQuality::LinearCast`) is on balls, projectiles and gibs, and a
  kill floor (`general::systems::out_of_world`) despawns any debris 60 m under the ground with a
  warning naming it.
- **bevy_behave's "result for a non-spawned entity node"** (60-90 a minute): the townsfolk's
  task systems reported a result again every tick until the task entity was despawned, and a
  late report could have finished the node's next run. Each reports once (`Reported`).
- **A muzzle flash parented to a gun that was switched out that frame** (dangling `ChildOf`),
  and the flash's own despawn after the gun took it with it: the parent is checked when the
  command runs, and the fade uses `try_despawn`.
- **Double despawns on leaving a level**: `ui::cleanup_state` and the sweep both despawned
  the HUD; `try_despawn` now.
- **"Tab navigation error: No tab groups found"** on every Tab (Tab switches guns): feathers'
  `TabNavigationPlugin` is left out, so lava's own Tab handling applies, which leaves Tab alone
  when nothing is focused.
- **A thrown ball despawned twice** when two contacts in one frame both counted it past its
  bounce limit (found by the seed sweep, seed 1234).
- **Two more replay hazards**: dismembered parts were grouped in a std `HashMap` (spawn order
  differed per process) and chunks leaving the view were despawned in hash order. A
  `BTreeMap` and a sort.

Dismembered body parts are lifted onto the ground and swept too; in `smoke` 19 of the 164 still
fall out (likely flung into a house's collider and pushed out underneath), and one launcher
projectile did in gis_02 (fired from a muzzle inside a hill?). The kill floor cleans them up
and its warning names them.

`level_01` and `coop_level_01` now run with `strict_warnings`: any WARN fails them. `smoke` and
the campaign runs don't yet, because of the fallers above.

Left: a `Camera` without a render graph in the menu/editors, "phantom writes" on an idle
campaign editor (frozen_world), and leafwing's build-mode actions flagged as dead wiring in runs
that never build. None fails a run.

## Plan

### Step 0: the spike (half a day)

The three-file integration from their README, nothing else:

- `Cargo.toml`: `bevy_playtest = { version = "0.39", optional = true, features = ["input-readers"] }`,
  `[features] playtest = ["dep:bevy_playtest", "bevy_playtest/takeover"]`, and the self
  dev-dependency `aliens-vs-suburbia = { path = ".", features = ["playtest"] }`.
- `main.rs`: a `default_plugins()` pair (`PlaytestDefaultPlugins` under the feature,
  `DefaultPlugins` otherwise), and `app.add_plugins(bevy_playtest::PlaytestPlugin)` after every
  plugin group, just before `run()`.
- `tests/playtest.rs`: `battery::run_and_expect_clean(env!("CARGO_BIN_EXE_aliens-vs-suburbia"), BUILTIN_BATTERY)`.

Run `cargo test --test playtest -- --test-threads=1` on Windows and Linux. Write down: does it
boot, how long, what the report says (findings, `log_capture_available`, `lw_declared`, the
`exploration` section: which screens the bot reached from the menu). Also check release
purity: `cargo tree -e normal | grep "bevy_playtest v"` must be empty.

Go/no-go here. If it boots and the findings are real or explainable, carry on.

### Step 1: into a match

- `AVS_PLAYTEST_ARGS` (above), read only under `cfg(feature = "playtest")`.
- `tests/playtest/` holds the scenarios as JSON; `tests/playtest.rs` gets one test per scenario,
  each setting `AVS_PLAYTEST_ARGS` before `battery::run` (tests run one at a time anyway).
- First scenarios, all `chaos` + `explore`, 60-120 s of game time:
  - `menu`: no args, the built-in battery (what step 0 ran).
  - `level_smoke`: `--play --level 1 --no-intro`, Escape/pause out of the key surface.
  - `smoke_passive`: `--play --smoke --no-intro`, `passive: true`.
  - `infestation`: a `gis_05`-like level, with hunters and townsfolk on the A* paths.
- Each known finding we decide to live with gets pinned with
  `run_and_expect_scoped_findings` (rule + justification + frame window), so it can't hide
  a new one.

### Step 2: rules that know the game

Make the resources involved `Reflect`, then write invariants. Candidates, roughly by value:

- **Aliens reach the goal** on a classic level: `eventually_enters` the goal region within N s
  (a flow-field or `DestroyTheMap` regression shows up as aliens that never arrive).
- **No stuck walkers**: `entity_stagnation` on `Alien`, `Neighbour`/`Townsfolk` (the A* walkers
  with stuck checks), exempting `Indoors`.
- **Nothing leaves the map**: `forbidden_region` / `entity_containment` with the map's bounds,
  for aliens, players, gibs and projectiles (the runaway oracle only sees +-1000).
- **Progress**: `liveness.progress` on `LevelTracker`/`AlienCounter`/`LevelClock`, so a stalled
  match fails instead of being an advisory note.
- **Respawns are safe**: `spawn_safety` for players coming back from `RespawnQueue`.
- **Bodies don't stack**: `pairwise_separation` for aliens (physics overlap after spawn bursts).
- **Wallet never negative**, **health within 0..max**: `resource_check` / `component_check`.
- **Co-op**: a scenario with `gamepad_connects` + buttons/axes for a second player (pads are
  what we actually play with on the big screen), checking `assign_gamepads` and the twin-stick
  path. Two keyboard players via `bots` don't apply (we bind one keyboard player).
- **Bindings**: assert no `declared_but_dead` across a long chaos run (catches a rebind or a
  `gate_player_input` change that silently kills an action).

### Step 3: determinism and repros

- `RunSeed` from `AVS_SEED` (friction 5); the harness's `getrandom` shim covers `rand::rng()` on
  Linux, the clock seeds it can't.
- A `verify_replay: true` scenario on a small level. If it diverges, the report names the first
  frame; chase it (Jolt threads, `HashMap` iteration order in systems that spawn things).
- Once it replays: the minimizer for anything the bots find, and a seed sweep (say 20 seeds)
  gated by a checked-in issues file.

### Step 4: CI

A Linux job (lavapipe + Bevy's link deps) running the playtest tests nightly or on PRs to
`main`, JUnit output, the `cargo tree` purity check. Windows stays a local run.

## Open questions

- Is a passive run of `--smoke` enough as a first CI gate, before any authored rule?
- Do we want the editors in the chaos battery at all (the menu leads there), or a
  `AVS_PLAYTEST_ARGS` that hides those menu buttons? Finding a panic there is still a find.
- Crawls: let the bot click through them, or a `--skip-crawls` test flag? The first is more
  honest (it tests `AdvanceCrawl`), the second keeps runs about combat.
- Does it pay to turn `--smoke`'s own driving into a scenario, so the harness's seeded
  bot replaces our ad-hoc one and failures become minimizable?

## Splitting the campaign run

`campaigns` plays the levels one after another. To run them side by side (on a
machine with the graphics card for it: on the T14 three at once were too slow for the 300 s
limit), or to keep building meanwhile, give each process some of the levels and a copy of the game built with the feature:

```bash
cargo test --features playtest --test playtest --no-run && cp target/debug/aliens-vs-suburbia /tmp/game
PLAYTEST_GAME=/tmp/game PLAYTEST_ONLY=gis_01,gis_02 \
  cargo test --features playtest --test playtest campaigns -- --ignored
```
