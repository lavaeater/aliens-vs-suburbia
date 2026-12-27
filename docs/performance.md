# Performance on weak hardware

Findings from 2026-11-05, measured on the low end of what we want to run on: a ThinkPad T14
Gen 1 (i7-10610U, 4 cores / 8 threads, UHD Graphics CML GT2, 32 GB, 1920x1080, Mesa 26.2.6
on COSMIC Wayland, Bluetooth AAC headphones).

Symptom: dreadful audio stutter, while the picture mostly kept up.

## Summary

- **Audio stutter: a compiler setting, not hardware or drivers.** `~/.cargo/config.toml` set
  `codegen-backend = "cranelift"` for the dev profile. Removed; audio no longer underruns.
- **Frame rate: per-pixel lighting and shadows, on a GPU held back by power and heat.** Level 1
  runs at about 24 fps and the OSM map at about 17 fps. Turning off the moon's shadows alone
  gives about 32 and 24.
- **Drivers are fine.** ANV, firmware and adapter selection are all correct.
- **Realtime audio added.** On Linux the game now opens a native PipeWire stream on a
  realtime thread.

## Audio

### Cause

Cranelift applies to dependencies too, and does none of LLVM's inlining or vectorization, so
`opt-level = 3` in `Cargo.toml` doesn't deliver optimised dependencies. Cargo still prints
`opt-level=3`, which hides this. Check the rustc command line with `cargo build -v` and look
for `codegen-backend=`.

The synths suffered most: the voice loops do per-sample work, with atomics, on one audio
thread. Each silent engine still fills its lanes every block.

Debug assertions were not the cause: turning them off for `rusty_music` changed nothing.

| Build | Band, silent (offline) | Band, playing (offline) | Audio thread (live) | Underrun warnings |
|---|---|---|---|---|
| Cranelift, everything | 55% of a core | 149% | ~92% | 19 in 60 s |
| LLVM dependencies | 1.0% | 12% | ~18% | 0 in 50 s |
| Release (no LTO) | 1.1% | 14% | 9-32% | 0 in 60 s |
| LLVM + PipeWire realtime | not measured | not measured | 13-16% | 0 in 50 s, each map |

"Playing" has all 13 engines hitting a note four times a second, which is deliberately heavy.
Underruns are logged at most once every 3 s, so real counts are higher.

The band was: bass, pad, arp, four drums, lead, three stingers and two spawn point hums. Every
spawn point adds a synth, so this grows with the map, but cheaply with LLVM (about 0.7% each
while playing).

### Realtime priority

The audio thread used to run at normal priority, competing with Bevy's task pools.

`cpal`'s `realtime-dbus` feature on its own does **nothing** on a desktop: its ALSA host only
promotes hw-like PCM types, and `default` here is the `pipewire-alsa` plugin. So `Cargo.toml`
also enables the `pipewire` feature. `default_host()` then picks native PipeWire when it is
running, and falls back to ALSA otherwise.

Verified live: device `DeviceId(PipeWire, "output_default")`, thread `pw_out` at `RR 10`, zero
errors in `pw-top`.

A realtime thread comes with a limit: cpal sets `RLIMIT_RTTIME` to one buffer (21 ms), and Linux
kills the game (`SIGXCPU`, exit 152) when the thread uses more CPU than that without a pause.
Mixing stays far below it, but closing the stream, on quitting or when the audio restarts, did
not. `src/music/realtime_limit.rs` raises it to the 200 ms rtkit allows.

Linux builds now need libpipewire, libdbus and clang.

`rodio` (through `bevy_audio`) still opens a second, silent 44.1 kHz stream over ALSA. It costs
almost nothing, so it was left alone.

## Frame rate

### Power

The usual RAPL entry shows 51 W, which is misleading. The limit in force is the MMIO one:

```
intel-rapl:0        package-0  PL1=51W  PL2=51W
intel-rapl-mmio:0   package-0  PL1=17W  PL2=51W
```

Those 17 W are shared by the CPU and the iGPU. Under sustained load both settle at about
1.8 GHz and 900 MHz; the GPU rarely reaches its 1150 MHz. The system was about 67% idle during
play, with CPU threads waiting for the GPU, so **frames are GPU-bound**.

A 100 W USB-C supply raises PL1 to 28 W, but adds no frames: level 1 stayed at 23 fps and the
OSM map at 17. The CPU takes the extra power (3.4 GHz instead of 1.9), the GPU stays near
950 MHz, and the package reaches 96-98 C. Not tested yet: disabling turbo to leave that heat
budget to the GPU.

Temperatures reached 97-99 C in some runs, and the package logged about 74,000 throttle events
in one boot (builds included).

Stay on the `performance` power profile. `balanced` was slower: 20 vs 23 fps on level 1, 15 vs
17 on the OSM map.

### Where a frame goes

`--perf`, dev build, OSM map, one setting changed at a time. The two baselines were 58.0 and
53.9 ms, so differences under about 4 ms mean little:

| Change | Frame | FPS | Main opaque pass | Rest of frame |
|---|---|---|---|---|
| Baseline | 56 ms | 18 | 35 ms | 21 ms |
| Tonemapping and dither off | 55 ms | 18 | 35 ms | 21 ms |
| MSAA off | 56 ms | 18 | 36 ms | 20 ms |
| Shadow filter `Hardware2x2` | 53 ms | 19 | 31 ms | 21 ms |
| No lamp shadows | 47 ms | 21 | 32 ms | 14 ms |
| Flashlight off | 49 ms | 21 | 29 ms | 20 ms |
| **No moon shadows** | 40 ms | 25 | 31 ms | 9 ms |
| Map lamps off | 33 ms | 31 | 18 ms | 14 ms |
| Everything unlit | 26 ms | 38 | 3.4 ms | 23 ms |

What this shows:

- **Geometry and overdraw are not the problem.** About 21,000 vertices, 14,000 triangles and
  2M fragments a frame, which is about one layer of 1080p.
- **Lighting is about 90% of the main pass**, about 20 ns per pixel. Map lamps are about half
  of the pass, because their ranges overlap at `SPACING`.
- **The main pass scales linearly with pixels.** A window that reached 0.63x the pixels took
  0.63x the time. Earlier notes here said resolution helped little: that test's resize to
  960x540 never fully applied, reaching 1.26M pixels and not 0.5M.
- **The moon's shadows are the most expensive single thing.** The night moon is a directional
  light with shadow maps on, at the default cascade count, for barely visible light.
- **Bevy has no timing spans for shadow passes**, so they are only visible as "rest of frame".
  The rest of frame also contains whatever else isn't timed.

### Combinations

| Change | OSM map | Level 1 |
|---|---|---|
| Baseline | 18 fps | 24 fps |
| No moon shadows | 24 fps | 32 fps |
| + `Hardware2x2` | 27 fps | not measured |
| + 6 shadow lamps | 29 fps | 36 fps |
| + 0 shadow lamps | 33 fps | not measured |
| + 6 lamps, MSAA and tonemapping off | 32 fps | not measured |

Render scale should come on top of these, but hasn't been measured properly yet.

### Lamps

OSM map, after the moon change, one setting changed at a time. GPU clock drifts with heat (1135
down to about 960 MHz over a few runs), so options were bracketed by fresh baselines, which
settled at about 42 ms (24 fps):

| Change | Frame | FPS | Lamps planned | Lights in reach, avg / max |
|---|---|---|---|---|
| Baseline, spacing 5 | 42 ms | 24 | 13,325 | 2.5 / 5 |
| Spacing 7 | 35 ms | 28 | 6,774 | 1.9 / 4 |
| Spacing 8 | 34 ms | 30 | 5,207 | 1.5 / 3 |
| Spacing 7, ranges x0.8 | 31 ms | 32 | 6,774 | not measured |

Single runs on a hotter or cooler GPU, so read these as rough:

- Ranges x0.7 cut about 4 ms, x0.5 about 7 ms.
- Hiding all point lights (lanterns, neon, spawn glows) cut about 9 ms from a 38-41 ms frame.
- Hiding street lamps cut about 10-13 ms, partly because they carry most shadow maps.
- Hiding floodlights changed nothing measurable.

Back to back on a cool GPU (about 1140 MHz), with ranges x0.8, the OSM map ran at 32 fps at
spacing 5 and 36 fps at spacing 7. So shorter ranges give most of the gain. Screenshots show
spacing 7 removing most coloured pools from view, leaving the flashlight and little else. Turbo
was off for these two runs, so they don't compare directly with the earlier tables.

**Kept: spacing 5, ranges x0.8.** It keeps the colour and most of the gain.

Unexplained: on level 1, spacing 7 drops `fragment_shader_invocations` from 1.59M to 0.90M and
moves GPU time from the main pass to the rest of the frame, though screenshots show the same
geometry. Don't compare level 1 pass timings across lamp counts until that is understood.

**Cluster layout is not worth tuning.** 2, 4 or 8 depth slices instead of 24 made no difference.
4096 clusters is a hard limit: Bevy panics above it.

The overlap is moderate, not extreme. The cost comes from the number of lit pixels times a few
lights each, so it only falls by removing lights or shrinking their reach, and both change how
levels look.

## Measuring

```bash
cargo run --release -- --play --perf
cargo run --release -- --play --perf --level assets/campaigns/gis/map_01/map_01.map
```

`--perf` (`src/perf.rs`) logs frame time, entity count and render pass timings every 5 seconds.
It also presents uncapped and skips story crawls. `physics/step` is the wall time of one fixed
physics step (the backend's `PhysicsStep` set; interpolation and the game's own ray and shape
casts are outside it), next to `physics/bodies` and `aliens`. At 20 Hz a frame pays for a step
every third frame or so; a step longer than the 50 ms it covers and the game falls behind.

Uncapped matters: with vsync, a window the compositor wasn't showing ran at exactly 1.000 fps.
That was probably a hidden window, though not confirmed. It makes the game look far slower than
it is.

Audio checks while the game runs:

```bash
pw-top                                        # ERR column, and busy time of the game's stream
ps -L -o tid,cls,rtprio,pcpu,comm -p <pid>    # pw_out should be RR
```

The log shows `audio output stream encountered underrun or overrun` on any underrun.

Power checks:

```bash
grep . /sys/class/powercap/intel-rapl-mmio:0/constraint_*_power_limit_uw
cat /sys/devices/system/cpu/cpu0/thermal_throttle/package_throttle_count
cat /sys/class/drm/card1/gt_act_freq_mhz
```

## Limits of these numbers

- Audio was checked by counters, not by ear.
- FPS moved between 11 and 17 on the same OSM setup across runs, so small differences mean
  little.
- The player stood idle, with no large fights. Expect lower numbers in real play.
- Stack sampling and the offline DSP bench were temporary code and aren't in the repo.

## Next steps

1. Done: the Night preset's moon no longer casts shadows (`LightingPreset::sky_shadows`). The
   tables above are from before that change.
2. Try `Hardware2x2` filtering, and a smaller lamp shadow budget, on low-end hardware.
3. Done: lamps stay at spacing 5, with every range cut to x0.8.
4. Test disabling turbo, and measure real render scale.
5. Build the quality system from those: render scale, shadow budget and filter, picked from the
   adapter type at startup.
6. Optionally skip the lane fills for idle synth voices. Not needed with LLVM, at about 1% of a
   core, but it would help on any slower machine.

## Low graphics (2026-12-22)

`--low-gfx`, or Graphics in the F12 panel (saved): `src/retro/quality.rs`. Level 1 with the Wash
look on the T14's UHD Graphics, 1280 x 640, no vsync, one 42 s run each: High 18 FPS (54 ms; main
pass 27 ms, shadow maps 11 ms, grass 6 ms), Low about 52 FPS (19 ms; main pass 5 ms).

A window that is not on screen (the display asleep, another workspace) presents about once a second
and the game crawls with it: unattended runs need `--perf`, which turns vsync off.

## Fjärilstigen 74 demo benchmark, 2026-12-26

Ryzen 7 3800X, Radeon RX 7600 XT, Mesa RADV 26.3.3, 1280×720 window,
High quality. The game crate was compiled at opt-level 2 in the dev
profile with debug assertions, using the existing optimized dependencies.
This is a local comparison. Results may change in a release build or at
other resolutions.

| Look | Infection | Approach FPS | First 5 s FPS | Next 15 s FPS | Full 20 s FPS | First 5 s p99 ms | First 5 s over 16.67 ms |
|---|---|---:|---:|---:|---:|---:|---:|
| Nordic Noir | Off | 70.9 | 63.1 | 67.6 | 66.5 | 19.66 | 24.0% |
| Nordic Noir | On | 69.6 | 62.1 | 66.5 | 65.4 | 20.11 | 30.2% |
| Pixel Noir | Off | 70.0 | 62.6 | 66.5 | 65.5 | 19.77 | 27.5% |
| Pixel Noir | On | 69.9 | 62.1 | 67.0 | 65.7 | 20.35 | 28.5% |

All runs peaked at five live aliens. The slowdown around seconds 2–4 was
present in all four configurations. Over 20 seconds the paired change in
mean frame time with infection enabled was +0.25 ms for Nordic Noir
(+0.04 to +0.38 ms across seeds) and −0.05 ms for Pixel Noir (−0.14 to
+0.03 ms). There is no consistent Pixel Noir speedup. Profile the work
shared by both looks during the transformations before reducing visual
quality. These are elapsed frame times and cannot isolate CPU or GPU cost.

### Repeating a trace

From the repository root, an example for the first seed is

```sh
cargo rustc --offline --bin aliens-vs-suburbia -- -C opt-level=2 -C debuginfo=0
BEVY_ASSET_ROOT="$PWD" target/debug/aliens-vs-suburbia --demo --campaign gis \
  --seed 42 --no-intro --no-music --perf --trace-outbreak --look nordic-noir 2> demo.log
grep '^frame,' demo.log > demo.csv
```

With both `--demo` and `--perf`, `--trace-outbreak` buffers real frame
intervals until 20 seconds after the story sets Outbreak or the match
ends. It quits with an error if arrival takes over 150 seconds. The rows
contain the tag `frame`, seconds from Outbreak, frame duration in ms and
live alien count. The interval ends on the following frame. Exclude
startup and keep frames starting in [−10, 0), [0, 5) and [5, 20).
Compute FPS as frames divided by summed duration, and percentiles by
nearest rank. Average each metric equally across seeds.

Use isolated settings copies with only `infection.enabled` varied in
the selected profile. Keep rain, fog, reflections and gameplay enabled.
A and B are Nordic off and on, C and D are Pixel off and on. Run one
process at a time in order ABDC (42), BCAD (43), CDBA (99), DACB (2718).
The AI plays from the normal spawn, so exact movements can vary.

## 1080p outbreak stress test, 2026-12-27

The same Ryzen 7 3800X and Radeon RX 7600 XT with High quality and the
same optimized dev build settings. The 1920×1080 output uses each look's
normal internal resolution (Pixel Noir uses 3× pixels). All 32 trials
used the real demo AI and the normal level-one spawn with music and intro
skipped. A temporary copy of the Smittan story added these actions after
the shake, keeping all normal infections, waves and AI.

```ron
Act(SpawnEnemies(def: "defs/nurse_satan.ron", count: 12, at: Players, hunt: true)),
Act(SpawnEnemies(def: "defs/clatter_mouth.ron", count: 12, at: Players, hunt: true)),
```

All trials peaked at 24 live monsters. The first five seconds averaged
18.82 live aliens before and 18.72 after. The AI diverges later. A setting
of Off only disables the infection visuals. Use the same four seeds,
orders and averaging method as above. Run the original build first on
42 and 99, the optimized one first on 43 and 2718. Add `--window-1080p`
and check the physical size on the outbreak line. The desktop initially
clamped the window, so the benchmark resized the X11 game window during
warmup and rejected traces with a different final size.

| Look | Infection | First 5 s FPS before → after | First 5 s p99 ms before → after | Full 20 s FPS before → after |
|---|---|---:|---:|---:|
| Nordic Noir | Off | 48.1 → 61.0 | 26.5 → 23.9 | 52.3 → 62.8 |
| Nordic Noir | On | 48.5 → 63.4 | 26.3 → 21.3 | 52.9 → 64.8 |
| Pixel Noir | Off | 48.5 → 62.9 | 26.5 → 21.4 | 52.9 → 65.8 |
| Pixel Noir | On | 47.5 → 61.6 | 26.8 → 21.7 | 52.7 → 63.2 |

The optimization tests each budgeted spotlight's cone against the current
camera frustum before requesting a shadow map. It also releases finished
short bursts in multi-emitter effects such as blood mist while the longer
droplet burst continues. No quality settings changed. The two changes
were tested together. Their individual contributions were not isolated.

Over the first five seconds mean frame time fell from 20.79 to 16.11 ms.
All 16 pairs improved by 3.25–6.15 ms. The share over 16.67 ms dropped
from 95.1% to 35.0%. Some trials tracked 60 FPS closely despite AutoNoVsync.
Keep these in the results and treat small differences between looks or
infection toggles as inconclusive. This is not a locked 60 FPS.

The trace also writes `sample,seconds,path,value` roughly four times a
second using Bevy's rolling diagnostics. Filter with `grep '^sample,'`.
During the first five seconds, auxiliary view costs went from 2.09 to
0.94 ms on CPU and 1.53 to 0.58 ms on GPU. Physics stayed close to
0.27 ms per fixed step. These samples can lag the event and overlap
other work. Do not sum them to estimate frame duration.

## Fast fog comparison, 2026-12-27

Repeated the 1080p swarm test on the same RX 7600 XT, Ryzen 7 3800X and
High settings. The previous shadow and emitter optimizations are active
in *both* columns. A single executable ran 32 times with temporary
profile copies. Each seed, look and infection combination got a pair of
adjacent runs with only `fast_fog` changed. Start with stock for the first
pair on 42 and 99, fast on 43 and 2718, and reverse within each successive
pair. Using the letters above, the orders were BDAC, CADB, ABCD and DCBA
for 42, 43, 99 and 2718 respectively. Each run used 28 fog samples.

| Look | Infection | Fog GPU ms | Total frame ms | FPS, first 5 s | FPS, full 20 s |
|---|---|---:|---:|---:|---:|
| Nordic Noir | Off | 4.97 → 1.92 | 15.83 → 15.70 | 63.3 → 64.0 | 64.1 → 66.0 |
| Nordic Noir | On | 5.41 → 1.93 | 16.31 → 16.32 | 61.4 → 61.4 | 62.0 → 62.8 |
| Pixel Noir | Off | 1.07 → 0.29 | 15.84 → 16.05 | 63.3 → 62.4 | 64.8 → 64.9 |
| Pixel Noir | On | 1.25 → 0.30 | 15.81 → 16.02 | 63.5 → 62.5 | 65.4 → 64.5 |

Arrows show stock → fast. Timings use [0, 5) seconds from Outbreak,
averaging per-run frame durations and per-run rolling GPU diagnostic
samples separately. All 16 pairs spent less GPU time on fog. Across
infection settings Nordic Noir dropped from 5.19 to 1.92 ms and Pixel
Noir from 1.16 to 0.30 ms. The full set covered 65,312 measured frames
including the approach. Every run peaked at 24 monsters.

Total frame time changed little. During arrival, the mean per-run p99
went from 21.68 to 21.89 ms. Some runs paced near 60 FPS. One stock
Nordic run (43, infection on) had a 227 ms frame after the first five
seconds. All measurements are retained. The demo AI and GPU clock can
vary between runs. Neither the outlier nor small FPS differences can be
attributed confidently to fog alone.

Use Fast fog by default on Nordic Noir for GPU headroom. It stays
optional on Pixel Noir given the smaller absolute saving and slightly
lower measured arrival FPS. See [visual looks](visual-looks.md) for the
switch and fallback behavior.

## Swarm CPU comparison, 2026-12-27

The opening five seconds at Fjärilstigen 74 averaged **15.71 → 14.95 ms**
per frame. The optimized build was faster in 15 of 16 matched openings.
The mean share of frames above 16.67 ms fell from 28.3% to 20.3%.
Both builds peaked at 24 monsters in every trial and averaged about
18.75 live monsters during the opening.

| Look | Infection | Opening FPS | Opening p99 ms | Full 20 s FPS |
|---|---|---:|---:|---:|
| Nordic Noir | Off | 62.9 → 68.4 | 22.25 → 19.85 | 65.1 → 72.5 |
| Nordic Noir | On | 63.3 → 65.3 | 21.64 → 22.78 | 64.1 → 66.2 |
| Pixel Noir | Off | 65.5 → 68.3 | 20.21 → 20.06 | 68.6 → 71.6 |
| Pixel Noir | On | 63.8 → 67.1 | 21.19 → 20.74 | 65.5 → 67.0 |

Arrows compare c3284ec with the CPU changes. Each cell averages four
runs per build. The 32 runs used the fast fog comparison's hardware,
1080p High settings, paired order and seeds. Both builds used the shipped
profiles, with fast fog enabled for Nordic and disabled for Pixel.
Only temporary profile copies and the temporary 24-monster ambush
changed the scenario. The comparison executable predates the final
cache reset on game re-entry and extraction of the outline path helper.
Each benchmark starts in a fresh process.

The full outbreak averaged 65.82 → 69.30 FPS, with faster mean frames
in 13 of 16 pairs. Some trials paced near 60 FPS. The AI and surviving
monster count can diverge. Nordic with infection had a worse opening
p99 despite the higher mean FPS. Neither build exceeded 33.33 ms in
the first five seconds. In the optimized Pixel run with infection on
seed 2718, six frames exceeded that threshold between 16.3 and 17.5 s,
including 106 and 117 ms stalls. All are included in the results.

### What changed

- Creature animation now shares graphs with only the active root edge
  connected for single-clip walk, idle and punch. The full graph handles
  blends and other clips. Node indices, masks, timing and stride remain
  intact. Late binding searches only players still missing a graph.
- The Bevy compute pool defaults to a maximum of five workers to limit
  spinning during transform propagation while leaving room for rendering.
  The cap applies throughout the app. Set `AVS_COMPUTE_THREADS=16` on
  this 16-thread machine to allow Bevy's original allocation. This is
  an upper bound. Bevy still budgets for I/O and async work. Retest the
  cap on other CPUs.
- Only enemy mesh paths inherit outlines. This skips unused skeleton
  branches while retaining mesh ancestors. Player equipment keeps the
  original inheritance path. No animation updates, lights, shadows or
  fog samples were dropped.

One separate seed 42 Nordic infection pair used Linux perf at 499 Hz
on the game's user-space threads. Estimated CPU work per opening frame
fell from 3.43 to 1.35 ms for animation, 4.16 to 2.94 ms for transforms
and 0.90 to 0.63 ms for outlines. These are symbol-based estimates across
workers with approximate phase alignment. They can overlap and include
worker spin. Across the 32 unprofiled trials, Bevy's auxiliary-view CPU
diagnostic averaged 0.95 → 0.84 ms during the opening. The comparison
measures the combined changes and cannot isolate the gain from each.

One extra 2718 Pixel infection pair in the same order reached 24
monsters again. The longest outbreak frame was 30.44 ms optimized
and 30.79 ms baseline. The late hitch remains unexplained. This repeat
is separate from the 32 trials above.

## Particle buffer reuse, 2026-12-27

The particle renderer now uploads simulation steps together, reuses
the collider and sort buffers, and caches compute and sort bind groups
until their GPU resources change. Unchanged draw uniforms no longer
trigger shader buffer asset updates. Simulation steps, shaders, draw
order and particle counts are unchanged. This targets CPU preparation
of GPU work. It does not reduce the number of particle dispatches.

The local [Sprinkles copy](../vendor/bevy_sprinkles/LOCAL.md) documents
the source, changes and reversal. Run `cargo test -p bevy_sprinkles --tests`
separately from the game's tests.

### 1080p High, 24 monsters, infection enabled

Eight fresh runs compared the CPU-optimized build with particle reuse
on the same RX 7600 XT. Seeds 42 and 43 each ran Nordic then Pixel.
Seed 42 ran the baseline first for Nordic and second for Pixel. Seed 43
reversed the build order. Each cell averages two runs. Keep comparisons
within this batch because the desktop often paced both builds near 60 FPS.

| Look | Opening FPS | Opening p99 ms | Full 20 s FPS | Full p99 ms |
|---|---:|---:|---:|---:|
| Nordic Noir | 58.25 → 58.94 | 26.78 → 29.22 | 58.69 → 59.40 | 26.04 → 26.98 |
| Pixel Noir | 58.33 → 59.99 | 27.94 → 27.37 | 59.32 → 59.98 | 28.67 → 25.68 |

Mean frame time in the first five seconds fell from 17.16 to 16.82 ms
with 18.75 and 18.72 live monsters respectively. Opening p99 rose from
27.36 to 28.30 ms. Nordic seed 43 with reuse included several approach
stalls up to 146 ms and a 99 ms frame four seconds into combat.
All are retained. Across the full outbreak, the AI faced fewer surviving
monsters with reuse (10.55 vs 12.02 on average). The small FPS gain
alone is inconclusive.

A separate Nordic seed 43 pair sampled user CPU at 499 Hz. Both runs
produced 1,200 outbreak frames, averaging 13.17 and 13.69 monsters.
The longest outbreak frame was 29.52 ms before and 28.56 ms after.
The cause of the earlier stalls is unresolved.

| Sampled CPU work per outbreak frame | Before | With reuse |
|---|---:|---:|
| gpu_allocator symbols | 0.76 ms | 0.41 ms |
| create_bind_group symbols | 0.63 ms | 0.31 ms |
| wgpu symbols | 6.46 ms | 5.09 ms |
| All sampled user threads | 35.43 ms | 31.54 ms |

These estimates use the same approximate phase alignment as the CPU
profile above. Symbol categories overlap. This pair suggests CPU savings
but does not establish a GPU execution time improvement or guarantee
smoother playback.
