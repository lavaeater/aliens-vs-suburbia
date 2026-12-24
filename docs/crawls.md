# Story crawls

Text that rolls up the screen (Star Wars) or types into a dialog box, triggered by the
facts engine. Two halves:

- **`lava_ui_builder::crawl`** (generic, no game knowledge): `CrawlSpec` data, the
  `CrawlQueue`, `ShowCrawl` / `AdvanceCrawl` / `ClearCrawls` / `CrawlFinished` messages,
  layout, scrolling, typing and fades. Runs on `Time<Real>`. Example:
  `cd lava_ui_builder && cargo run --example crawl`.
- **`src/crawl/`** (the game): the crawl library, the story hook, input, and pausing.

## From a fact to a crawl

```
fact changes -> story rules pass -> Emit(effect: "crawl:<name>")
             -> crawl file <name>.ron queued -> shown
             -> on finish: fact CrawlFinished.<name> = true
```

1. Write the crawl next to the level's map: `assets/campaigns/main/level_0N/level_0N_crawl_<what>.ron`
   (a `CrawlSpec`; every field optional). Its id, `<name>` above, is the whole file stem
   (`level_01_crawl_intro`), so ids are unique across levels (`--validate` errors on a
   clash). A crawl no level owns goes in `assets/crawls/`. The header of
   `level_01/level_01_crawl_intro.ron` lists the fields. The game font includes Swedish letters.
2. Write a story that emits it, usually in the level's story file (below):
   `consequences: [Emit(effect: "crawl:<name>")]`.
3. Chain off the end with `BoolIs(key: "CrawlFinished.<name>", expected: true)`.

`CrawlShowing` is true while a crawl is up or queued.

## Level stories

A map names its own story file, which sits next to it:
`stories: campaigns/main/level_01/level_01_story.ron` under `[properties]` in the `.map`
(quoted in a `.ron`; paths are from `assets/`). It is a RON
list of `Story` (format: `turbofacts/assets/stories/example.ron`), loaded on top of the
base level-flow stories when the map loads. Useful keys: `LevelStarted`,
`LevelComplete`, `LevelFailed`, `EnemyKillCount`, `CurrentWave`, ... (`turbofacts/src/keys.rs`).

## Story items

An `Item` def with `kind: Key(id: "<id>")` (e.g. `assets/defs/story_letter.ron`) sets
`ItemFound.<id>` when picked up. Place it with the map editor or a `[placements]` line.

## Modal vs not

- `modal: true` (default): the match goes into `PauseState::Cutscene` (virtual time
  stopped, player input closed, like the pause menu). Fire / Place / Interact / Pause
  or Enter, keyboard or any pad, advance or skip.
- `modal: false`: plays over the running game; only Interact (E / Circle) and Enter
  advance it. Pair with `auto_advance` for typewriters.

The level-end transition (`level_state_system`) waits until every crawl has finished,
so an outro on `LevelComplete` plays before the game returns to the menu.

## Voice

A crawl can be read aloud, a clip per line:

```ron
lines: ["Skyddsutrustning?", "", "Ingen kunde ge oss ett svar."],
voice: ["campaigns/gis/map_01/voice/01.ogg", "", "campaigns/gis/map_01/voice/02.ogg"],
```

`voice` goes line by line with `lines` (inside `assets/`, mp3 / ogg / wav); `""` or a
shorter list leaves a line silent. Each clip starts when its line comes up: a scroll line
when it has risen a little way up the screen, a typewriter page when it shows. While a
clip is still speaking, a scroll waits with the next voiced line at that point, and a
typewriter page does not turn by itself (`auto_advance`), so the two never drift apart,
whatever the window size or `speed`. Set `speed` so the text rarely has to wait. Turning a
page by hand cuts its clip; skipping or clearing the crawl stops it. `--validate` checks
the clips exist.

The timing lives in `lava_ui_builder::crawl` (`CrawlLineReached`,
`CrawlQueue::set_voice_busy`), the playback in `src/crawl/voice.rs`.

### A phone call

`tools/phone_call.py <script.txt> <recordings/> <level folder>` makes a call to 112 of a script
(one `Who: what they say` per line) and one recording per line, in name order: trims them, puts
them down a phone line, and writes `<level>_crawl_intro.ron`, a typewriter crawl typed about as
fast as it is spoken. Lines without a recording yet are typed in silence.

## Languages

`map_01_crawl_intro.en.ron` beside `map_01_crawl_intro.ron` is shown instead of it when
`language` in `game-settings.ron` is `"en"`. Stories and facts go by the plain name. The phone
call tool writes one with `--lang en`.

## Choices

A typewriter crawl can end on a choice:

```ron
style: Typewriter,
lines: ["Grannens hund skäller bakom staketet.", "Hinner vi?"],
choices: [
    (text: "Bryt upp grinden", sets: "Campaign.DogSaved"),
    (text: "Spring vidare", sets: "Campaign.DogLeft"),
],
```

Once the last page is typed, the options show under it; up / down (the move keys, the
arrow keys or the d-pad) moves the highlight and the advance input picks one, which turns
its `sets` bool fact true (`sets` may be left out), sets the int fact `Chose.<crawl id>`
to the option's number (from 1; 0 until picked) and closes the crawl. The last page
never turns by itself. `IntCmp(key: "Chose.level_02_crawl_door", op: Eq, value: 2)`
reads the pick without a fact per option; `Chose.*` is not remembered across levels,
so a choice a later level needs still sets a `Campaign.*` fact.
Stories branch on the fact like on any other; name it `Campaign.<something>` and later
levels remember it (`docs/content-creation-guide.md`, Campaign memory). `--validate`
accepts these facts in stories, and reports choices on a scroll (ignored there), on a
non-modal crawl (up / down would also walk the player), or with no text.

The picking lives in `lava_ui_builder::crawl` (`CrawlSpec::choices`, `MoveCrawlChoice`,
`CrawlChose`), the fact in `src/crawl/mod.rs` (`crawl_facts`).

## GIS level one

The [112 call](../assets/campaigns/gis/map_01/map_01_crawl_intro.ron) plays
directly from the drone intro. The story sets the address on `LevelStarted`.
Leave the call out of that story so retries and `--no-intro` skip it.

## Older level 1 sample

`assets/campaigns/main/level_01/level_01_story.ron`: an intro scroll on `LevelStarted`, a non-modal
typewriter letter when `ItemFound.letter` (the papers placed at 7,10), an outro scroll on
`LevelComplete` (and not `LevelFailed`).

**Not playtested visually yet**: the scroll's tilt/speed, the letter def's scale (1.0)
and its placement are first guesses.
