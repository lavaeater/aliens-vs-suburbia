# Draft: issue for mcanevet/bevy_playtest (not posted)

A draft for us to post upstream (or not), written 2026-12-15 against 0.39.0. Our workaround is
the copy in `vendor/bevy_playtest` (`README.vendor.md`) and the working folder that
`src/playtest.rs` rebuilds.

---

**Title:** 0.39.0 does not compile on Windows (`populate_symlink_tree`), and the child cwd is
empty without symlink rights

**Body:**

Thanks for the crate! We're using it to playtest a Bevy 0.20 game headless under `cargo
test`, on Windows 11 and Linux. Two things on Windows:

### 1. Compile error

`src/battery.rs`, `populate_symlink_tree`, the `#[cfg(windows)]` branch:

```rust
let is_dir = entry.file_type().map(|t| t.is_dir());
let _ = match is_dir {
    Some(true) => ...,
    Some(false) => ...,
    None => ...,
};
```

`DirEntry::file_type()` returns `io::Result<FileType>`, so `is_dir` is a `Result<bool, _>`
and the `Some`/`None` arms don't type-check (E0308). With one `.ok()` it compiles and works:

```rust
let is_dir = entry.file_type().ok().map(|t| t.is_dir());
```

The branch is `cfg(windows)`, so Linux and macOS CI never compile it. A `cargo check --target
x86_64-pc-windows-msvc` job, or `cargo hack`/`cross` in CI, would catch the next one.

### 2. Without symlink rights the game starts in an empty folder

On Windows, creating a symlink needs Developer Mode or admin rights. Without them every
`symlink_dir`/`symlink_file` call fails, and the errors are dropped (`let _ =`), so the game
binary starts in an empty throwaway folder. For us that showed up as an ERROR from the game
(our campaign file "not found") that failed the run, which took a while to trace back to
the harness.

Suggestions, in rising order of effort:

- Warn (stderr, or a note in the report) when a link can't be made, naming the entry.
- For directories, fall back to a junction (`mklink /J`, or the `junction` crate), which
  needs no special rights. For files, fall back to a copy (or a hard link where the volume
  allows it).

### Also worth knowing (not bugs, maybe docs)

- **Links let the game write into the real tree.** In explore mode the bot reached our level
  editors and saved edited levels, and imported new model definitions, through the links into
  the repository. We now copy our editable content into the run folder and link only the
  read-only media. A sentence in the README about this, or an option to copy a list of paths
  instead of linking them, would help others.
- **The self dev-dependency pattern needs a lib target.** On a bin-only package cargo warns
  "ignoring invalid dependency ... which is missing a lib target". We use an explicit
  `--features playtest` and a `#![cfg(feature = "playtest")]` test file instead.
- **Replay determinism and audio.** `verify_replay` failed for us until we left the
  soundtrack and sound effects out of playtest runs. The audio engine (bevy_seedling) spawns
  and despawns entities on the audio thread's clock, which shifts entity ids between runs, and
  anything that reads entity bits or iterates queries in id order then diverges. This may be
  worth a line in the determinism docs: wall-clock work that spawns or despawns entities
  breaks replays even when no gameplay value reads the clock.
