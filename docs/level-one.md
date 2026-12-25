# Level one · Fjärilstigen 74

**Demo target — 27 December 2026.** Run `cargo run -- --play --campaign gis`
for the drone and call. Add `--no-intro --players 2` to test the approach in co-op.

The [GIS fly-in](intro.md#södertälje-to-salem) follows the eastbound E4/E20
from eastern Södertälje, then turns south into Salem. For a quick look at
the turn, add `--intro-at 12` to the campaign command.

## Unattended demo · 25 December

Run `cargo run -- --demo` to watch a solo SWAT player replay the level.
The behaviour tree in `src/demo.rs` defends against nearby threats, follows the
same route as the arrows, attacks nests, then tracks down surviving monsters.
It uses player movement, aim, firing, ammunition and reloads. A three-minute
limit returns a stalled attempt to the results card. Demo runs leave the
campaign save untouched. To play yourself, quit to the menu from the pause
screen and start a normal match.

In a rendered run with `--demo --seed 42 --low-gfx --no-music`, the bot
completed both nests and cleanup about 137 seconds after starting the flight.
The next flight began six seconds later. Timing and success can vary.
A human playthrough is still useful for checking readability and pacing.

## Implementation status · 24 December

- The opening uses six Swedish typewriter pages followed by *Samtalet bröts.*
  The flight waits at touchdown if the call runs long. The voice and interference
  recordings could not be downloaded, so this build uses captions.
- Follow the gold arrows to the **74** pin. Each standing player gets a route.
  The first to enter the clearing triggers `Outbreak` for the whole party.
  Look in F11 for `PlayerTileX.1`, `PlayerTileY.1` and `Entered.fjarilstigen_74`.
- Three placed neighbours signal for help, then turn into hunters in sequence.
  Destroy both nests and finish the remaining monsters. The level uses the
  campaign's normal win, loss and retry flow.
- Contact damage now receives Jolt contacts. Sustained pursuit tops out at
  2.8 units/s at default settings. Locomotion clips advance with horizontal
  travel. Unmeasured clips use estimates and still need a visual tuning pass.
- The route test follows all 67 grid steps from the landing to the address
  and checks that every possible nest site is connected to that route.
  The automated Salem test steps the actual story, gate and spawn requests.
  It simulates defeating the enemies. Verify the complete fight by hand, including
  shooting nests on slopes. The map and code review below records the original
  findings and design proposals, including optional follow-ups.

## Original plan

**Start with one playable encounter.** Walk from the existing drop point to a marked
address, see a person change there, take real damage if you stand still, then kill the
attacker. Prove that works on the Salem map before tuning the crowd, recording the
call or adding more waves. The biggest risk is a monster that looks like it attacks
but never hurts anyone.

## The brief

Keep the drone flyby. Replace the opening scroll with this Swedish 112 call. Keep
the wording and the escalation from a matter-of-fact operator to a panicked caller.

```text
Operatör: 112, vad har ni för problem
Medborgare: Vi behöver hjälp här, det är nåt konstigt <sprak/knaster>
Operatör: Repetera, vad är det för problem?
Medborgare: Nåt landa för fan på lekplatsen och nu är det åt helvete, vi behöver hjälp!
Operatör: Var är ni nånstans och vad är det för problem?
Medborgare: Salem, det är Fjärilstigen i Salem... <knaster> ... Jävlar jävlar jävlar!
```

The line cuts out. **Play starts at the disconnect.** The angle brackets are sound
directions. Caption the interference for silent play and end with *Samtalet bröts.*

1. **Approach.** Give the players a quiet stretch of ordinary suburbia. Guide them
   slowly towards Fjärilstigen 74 with waypoints and a marked destination on the map.
2. **Arrival.** Make current grid coordinates available as world facts. Reaching the
   vicinity of the address changes a fact that activates the aliens.
3. **Outbreak.** Stage two goes from calm to chaos. An alien contagion turns local
   people into monsters from `assets/monsters/`. They attack the players.
4. **Movement throughout.** Aliens should generally move slightly slower than the
   players. Synchronize stride with travel over the ground for the players and every
   other walking or running character.

## Where the call leads

The caller says the street and mentions a playground. They never give a number.
Let dispatch supply the missing detail at handoff with **“Larmadress: Fjärilstigen 74”**.
Keep **“Ta er till Fjärilstigen 74”** on the HUD. A dropped toy and a patch of
scorched grass near the playground can connect the words to the scene. Let a
neighbour wave as the team approaches. That same neighbour becomes the first threat.

### Map check

Use [the default GIS level](../assets/campaigns/gis/map_01/map_01.map) and its
[base map](../assets/campaigns/gis/world/world.map). No new download is needed.
The [local OSM export](../assets/osm/map-01.osm) contains way `332592326`, a terrace
tagged `addr:street=Fjärilstigen`, `addr:housenumber=74`, `addr:city=Rönninge`.
Keep Salem in the dialogue. Match street and number without filtering on city.
Map data © OpenStreetMap contributors, ODbL.

I projected the footprint using the [import settings](../assets/osm/map-01.osm.ron)
and the geometry in `src/map/osm/` (236 × 236 tiles, about −0.5° rotation). The
exported terrace outline matches at roughly x 145.8–149.7, y 81.0–83.7. The crop
starts at (78, 78) and is 80 × 80. Coordinates below are zero-based (column, row).

| Landmark | Base tiles | Level tiles | Use |
| --- | --- | --- | --- |
| Player marker | (120, 118) | (42, 40) | Keep the current landing |
| Nearby playground, OSM way `332592780` | ≈ (155, 92) | ≈ (77, 14) | Near the east border. Check visibility and add a recognizable prop if needed |
| No. 74 | ≈ (148, 82) | ≈ (70, 4) | Solid wall tiles. Keep the pin off the roof |
| Proposed meeting point | (152, 83) | (74, 5) | Open grass beside the terrace, not a verified front door |

Proposed addition to `map_01.map` in **base tiles**:

```text
[zones]
zone: fjarilstigen_74 | at: 150, 81 | size: 5, 5
```

All 25 cells are grass in the checked-in grid. A four-direction search over open
tiles found a 67-step route to the centre. One possible path goes east to (145, 118),
threads between buildings via (146, 99) and (147, 98), then turns at (152, 98).
The straight line crosses buildings. At one game unit per tile and 3 units/s that
path takes about 22 seconds at full speed. The OSM import uses **three real metres**
per tile. Keep those scales separate. Allow roughly 25–45 seconds for a first visit,
with no deadline or forced slow walk. Verify the route in game with hills, collisions,
camera and scenery. The grid check alone cannot establish those.

### Navigation and facts

- Keep a distinctive ring labelled **74** on the rotating minimap. Use
  `map_pixel` and `turn_for` in `src/ui/minimap.rs`. Add one world arrow towards
  the next walkable turn. Trace a path to the zone on player-traversable tiles,
  skip passed turns and recompute on detour or obstruction. Avoid sending players
  through a house. If pathfinding fails, retain the destination ring. A direct
  approach from another direction must work without collecting checkpoints.
- Use the composed zone centre for both the pin and route. `src/map/compose.rs`
  subtracts the region origin. Runtime `CurrentTile` includes a border. Reuse
  `map_tile` in `src/facts/world.rs` to publish unpadded level coordinates.
  Convert back to padded coordinates only at the grid/render boundary.
- Add integer facts `PlayerTileX.1`, `PlayerTileY.1`, etc. by stable `PlayerSlot`
  (proposed one-based public names). Publish even on maps without zones. Set both
  to −1 for absent, downed or out-of-bounds slots, refresh on respawn, reset on
  load and write only changes. Register keys with validation and inspect in F11.
- Reuse the existing latched `Entered.fjarilstigen_74` and live
  `PlayersIn.fjarilstigen_74`. Use the same position sample for coordinates and
  zone membership. First standing player inside starts stage two once for everyone.
  No averaging, simultaneous-entry requirement or restart on re-entry. Give
  distant teammates the outbreak cue too. Check the shared camera at full spread.

## Make the transition reliable

### Drone and call

The [GIS campaign](../assets/campaigns/gis/campaign.ron) already flies
`new-models/drone.glb`. [The intro](intro.md) plays the level crawl over the flight
and suppresses the subsequent story duplicate. Replace the placeholder
`map_01_crawl_intro.ron` with six auto-advancing, non-modal typewriter pages and
a short disconnect caption. Keep the two speaker labels legible against clouds and
rooftops. Remove the old protective-equipment tagline from the campaign card too.

- Start with Swedish text. [Crawls](crawls.md) and `tools/phone_call.py` already
  support per-line recordings, phone filtering and silent pages. Use two voices
  if recordings are available. Keep the interference short enough to hear “Salem”.
  Check the existing intro track against the dialogue and lower it as needed.
- The configured flight lasts 31 s. `src/intro/mod.rs` releases players and stories
  at landing, about 28 s in, with 3 s of camera handoff left. The crawl runs on
  real time and the flight has its own clock. Time a full read, adjust the low
  pass and hold control until **both** landing and disconnect. Let the drone hover
  if necessary. Test a slow clip and silent playback. Never cut the last line to fit.
- Preserve skip as a single action that ends both, stops voice and clears held
  input. Let missing content, retry and `--no-intro` reach the approach directly.
  The current story also emits the intro on `LevelStarted`. Remove that fallback
  for this map if it replays the call without the drone. Never require a crawl
  completion event on a path that didn't queue one.

### Calm and outbreak

Current `map_01` has 16 townsfolk, four spawners, three waves per spawner and a
20–40 s interval. [Infestation](infestation.md) starts its first countdown at 10 s
of play. That is halfway through even the quick route. It also writes an English
spawner objective every update, overriding the story. A `wait:` on a wave alone
cannot solve this. Infestation takes the waves away from `WaveManager` and builds
its own `SpawnerWave` without the wait condition.

| Moment | Proposed story and gameplay contract |
| --- | --- |
| Load | Initialize level-local `Outbreak=false`, `Objective.arrival=false` and `Objective.spawners=false`. Reset the route, conversions and timers. Keep other maps' current startup behavior. |
| Approach | Show the address and allow civilian routines. Keep unopened spawners counted. Freeze opening and emission timers, hostile cues and combat HUD. Waiting two minutes must stay quiet. |
| First entry after `LevelStarted` | A one-shot story in `map_01_story.ron` sets `Objective.arrival` and `Outbreak` true. Remove the route, show **“De förvandlas! Backa!”** and change the first resident in sight immediately. |
| Attack | Turn two more residents in quick succession from different directions. Let bystanders flee. Open the first nest shortly afterwards and show **“Förstör bona · 0/2”**. Try two reachable nests for the demo. |
| Resolution | Require outbreak and zero remaining nests before setting `Objective.spawners`. Show **“Slå ut de sista monstren”** until all attackers die. Reuse the base win and team-wipe rules, then offer a clear result and retry. |

Add an optional infestation start fact to the map rules. Round-trip it through
loading, writing, validation and the editor. An unset gate preserves existing maps.
Gate `open_spawners`, `run_spawners` and the combat objective writer, keeping the
pending counts in `infestation_facts` alive. Give each phase one HUD writer.
Order position updates, zone evaluation, story checks and outbreak effects explicitly.
Test that the transition frame cannot award a win before queued hunters exist.
Use level facts so retry clears the infection. Avoid a `Campaign.` prefix.

### Make the contagion visible and dangerous

1. Place two or three named `defs/people/` neighbours beside the route using
   placement IDs. Regular townsfolk can be indoors or elsewhere when players arrive.
   Keep the first visible and outside touching range. Preload the selected models
   during the flight. Check that the swap also works after an immediate skip.
2. Give the first resident a short stagger, then replace them at their actual
   position and facing. Repeat the same visual cue on the next two. Use a small
   story action such as `Infect(id, def)` if needed. Capture the transform before
   removal. Existing `SpawnEnemies(at: Named(...))` offsets the spawn randomly.
   A separate remove and spawn can lose the target or leave two bodies.
3. Route the replacement through `SpawnAlien` with `hunts: true`, `for_wave: false`.
   Clean up civilian AI, collider and minimap dot once. Keep conversions separate
   from player kills, loot and rescued/lost counts. Check the automatic
   `Destroyed.<id>` on removal. If a staged resident is missing, use a safe nearby
   spawn so the encounter can still finish. Defer unlimited person-to-person spread.
4. Hunters currently favour neighbours (distance × 0.7). Give the opening group
   a short player-first target preference so players experience the attack.
   Leave the rest free to chase civilians. Stagger attacks and keep one escape lane
   open towards the playground. Use the existing red dots to guide cleanup.
5. **Verify damage before balancing.** [The Jolt notes](jolt-port.md) flag a
   likely missing `CollidingEntities`. Jolt updates existing sets. The touch
   damage query requires one, the alien bundle and spawn path appear to omit it,
   and unit tests manually supply overlaps. Spawn an actual hunter against a player
   and a neighbour in a physics test. Assert health drops on contact and stops
   dropping after separation. If confirmed, require the set on touch damagers.
   Check tower sensors separately if the demo uses them.

### Pursuit and foot contact

All nine GLBs under `assets/monsters/` have matching enemy defs. The two unnamed
wave entries resolve to `clatter_mouth`. The remaining entry names `clown_devil`.
Start with a small mix that players can recognize at a glance.

| Def | Current speed | Proposed use |
| --- | ---: | --- |
| `nurse_satan` | 2.8 | First recognizable human silhouette. Fragile melee healer |
| `clatter_mouth` | 2.0 | Slower second wave. Give players room to turn and fire |
| `clown_devil` | 3.5 | Currently outruns players and lunges at 8.0. Reduce sustained chase before including it |
| `man_bear_pig` | 2.8 | Explodes on death. Save for a later, signalled surprise |
| `alien_offspring`, `marilyn_handsome` | 1.6, 1.2 | Frenzy changes speed. Check peak pursuit before adding |
| `giant_bunny`, `slender_man`, `nurse_void` | 1.2, 1.8, 1.0 | Slam, blink and summon can wait until players know the basics |

- Normal full-input player speed is 3.0 × `player_speed_multiplier` (default 1).
  Try **2.7–2.85** for ordinary pursuers at defaults. Cap sustained chase against
  normal full-input speed across hunters and regular aliens, preserving slower
  specialists. Never scale to a player's current stick deflection, stop or dash.
  Audit frenzy and clearly signal any brief burst. Test on a straight path and
  turning a corner. A running player should open a small gap, a stopped one gets hit.
- [Procedural walking](not-right-now/procedural-walk.md) already advances by
  distance, but player leg IK defaults off and uses a ground plane. The shipping
  clip path in `src/animation/animation_plugin.rs` mostly sets direction (±1).
  Apply shared locomotion playback to players, hunters, goal walkers, placed
  neighbours and roaming townsfolk. Measure **actual** horizontal displacement
  after physics. Calibrate distance per full cycle per rig, scale and clip.
- For a looping clip, rate = measured speed × clip duration / distance per cycle.
  Preserve reverse sign, phase across direction changes and upper-body aim.
  Ease into idle when blocked. Ignore teleports, knockback, airborne motion and
  pause. Leave attacks, hit reactions and death at authored speed. Avoid double
  correction when F9 IK is active.
- Compare planted feet to a ground mark at half and full stick, strafing,
  reversing, stopping against a wall and climbing the hill. Test at low and high
  frame rates. If cadence is right but feet float on slopes, check model offsets
  and sample terrain under each foot separately. Full ankle and slope IK can follow.

## Other findings from the docs

The current campaign, source and assets take precedence over older checklists.
These are the review items most likely to affect a live demo.

| Evidence | Action |
| --- | --- |
| [December checklist](seven-days-of-christmas.md) reports buried spawners. `spawners.rs` now uses `lying_at` and tests a hill. | Verify model, collider and bullet hits uphill and downhill on the actual map. A position test alone cannot prove a nest is killable. Reject isolated random sites or use fixed clearings. |
| The checklist also mentions every gun and identical monsters. `full_arsenal` now defaults false and the nine defs have distinct traits. | Check a clean launch and saved settings. Give a dependable starting weapon, one useful ammo pickup before the fight and a deliberate drop after it. Tune the current random bags only after watching a run. |
| [Gameplay](gameplay.md), [roadmap](roadmap.md) and [iterations](iterations.md) ask for co-op clarity. Camera framing, ammo, loot and revive code already exist. | Test keyboard plus pad from joining to retry. Check the address, player identification, health, ammo and revive prompt at maximum zoom. Add a short character ability card if selection confuses testers. |
| [Performance](performance.md) measured about 18 vs 52 FPS on High vs Low on one laptop. [Retro look](retro-look.md) and the art references favour strong silhouettes. | Measure the flight, first swap and busiest fight on demo hardware. Check text contrast, pin shape and who is infected in fog and low graphics. Have `--low-gfx` ready. Keep shake and [gore](ultraviolence.md) brief enough to see the change. |
| [Crawls](crawls.md) still says ASCII only and cites an older campaign. [Story engine](story-engine.md) mixes early gaps with later completed features. [Playtest](playtest.md) describes earlier level lists. | After implementation, update examples to GIS, Swedish glyphs, existing zone tools and the actual six-level list. Check the font for å, ä, ö. Replace English placeholders visible on win or loss. |
| [Playtest automation](bevy-playtest.md) includes useful crash and replay coverage. Level-one scenarios skip the flight, and the campaign smoke run forces a win after 30 s. | Add a deterministic arrival and real victory scenario. Keep a separate full-flight manual run. A chaos bot might never reach the address. |

Defer the [ride](ride.md) finale, English dub, extra weapons, split screen, new
[MotionGfx](motiongfx.md) dependency, renderer or physics upgrades, and editor
redesign. The archive and deferred design notes are useful for co-op goals,
blocking, animation and presentation. They are historical context for this demo.
The existing GIS data, [map format](map-text-format.md), [character editor](character-editor.md)
and [content tools](content-creation-guide.md) cover the proposed work.

## Three days to a demo

| Date | Deliverable | Exit check |
| --- | --- | --- |
| 24 Dec | Prove contact damage, mark the zone, publish tile facts, hold infestation, show one transformation and a basic pin. | Wait 120 s safely. Walk in, take damage, kill the hunter. Leave and re-enter without a second outbreak. |
| 25 Dec | Complete the call and handoff, waypoint turns, conversion group, pursuit and stride pass. Connect nests, victory, wipe and retry. | A solo run from New Game to a real result. A second player can trigger it independently. |
| 26 Dec | Rehearse on demo hardware. Tune readability, foot slip, sound timing, pacing, spawn heights and frame time. Freeze content and keep a known-good build. | Two consecutive runs including skip, death, retry and a win with no forced completion. |
| 27 Dec | Smoke-test the prepared build with the intended controllers and settings. | Start fresh, see the call once and finish without debug controls. |

**If time slips**, keep the complete Swedish text and disconnect, accurate pin,
quiet approach, visible conversions, slower attackers, stride pass and real ending.
Cut extra enemy types and secondary effects first. If nests still block completion,
propose a finite group of infected with a clear-all objective and no pending spawners.

### Verification for implementation

- Add focused tests for crop and padding, tile changes without zones, downed and
  respawned players, two players crossing together, gate reset, ordinary ungated
  maps, one conversion per person, real contact damage, pending enemies and victory.
- Run `cargo fmt --all -- --check`, `cargo test` and `cargo run -- --validate`.
  Run `cargo test --features playtest --test playtest -- --ignored --test-threads=1`
  and inspect reports under `target/playtest/`. Check that the new scenario actually
  reached stage two and won.
- Play `cargo run -- --play --campaign gis` with the full intro and repeat with
  `--no-intro --players 2`. Try skip on the final line, a detour, a teammate left
  behind, pause during conversion, a wipe, retry and the next-level card.
  Ask a fresh player where they were going and what happened to the first resident.

**Decisions for discussion.** Should the first standing player trigger the outbreak,
or should the group gather? Should the demo end by clearing two nests and their
infected, or with a shorter fight at the address? My starting choices are first
arrival and two nests, with the first playable test limited to one hunter.
