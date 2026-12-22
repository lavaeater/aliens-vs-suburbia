# Gore sound effects

Drop `.wav` files here and the game plays them automatically — no code changes.
`src/gore/sfx.rs` scans this folder at startup and groups files by **filename prefix**.
Until you add files, the game just runs quiet.

## Naming

A file is matched to a category if its (lower-cased) name **starts with** one of these
prefixes. Add as many variants per category as you like — one is chosen at random per
event, with slight pitch/volume jitter so repeats don't sound identical.

| Prefix   | Plays when...                                   | Example files              |
|----------|-------------------------------------------------|----------------------------|
| `hit`    | a non-lethal hit lands (bullet/ball/melee)      | `hit1.wav`, `hit2.wav`     |
| `death`  | something dies                                  | `death_squelch.wav`        |
| `gib`    | layered under a death (wet burst)               | `gib1.wav`                 |
| `fire`   | a fire field ignites (molotov)                  | `fire_whoosh.wav`          |
| `shoot_<gun>` | that gun is fired (`sound` in its def)     | `shoot_shotgun.wav`, `shoot_shotgun2.wav` |
| `bark`   | a one-liner caption appears                     | `bark1.wav` ... `bark9.wav`|
| `heartbeat` | a player is bleeding out (quickens near death) | `heartbeat.wav`         |

Anything that doesn't match a prefix is ignored. A single looping-style thud works well
for `heartbeat` — the despair system re-triggers it on a tightening cadence, so keep the
sample short (one beat).

## Guns

`shoot_<sound>*.wav`, where `<sound>` is what the gun's def says: `pistol`, `revolver`, `shotgun`,
`sawedoff`, `smg`, `rifle`, `sniper`, `launcher`, `flare`, `flame`, `lightning`, `ray`. All but the
pistol's are stand-ins made by `tools/make_gun_sounds.py`: replace the file with a recording of the
same name, and add `shoot_shotgun2.wav` and so on for variety. A gun without a sound of its own
gets any of them.

## Format gotcha

`bevy_seedling`'s loader rejects some wavs with `malformed fmt_pcm chunk` even when other
tools play them fine. If a sample won't load, re-encode it:

```
ffmpeg -i in.wav -c:a pcm_s16le out.wav
```

## Tuning

Per-category base volume and the concurrent-voice cap live at the top of
`src/gore/sfx.rs` (`emit_combat_sfx` gains, `MAX_VOICES`).

## Current files

All from the Sonniss #GameAudioGDC bundles (royalty-free, editing and redistribution
allowed, no attribution required; browsable at https://gamesounds.xyz/). Each was
downmixed to mono 16-bit 44.1 kHz, trimmed, faded out and peak-normalised.

| File | Source |
|------|--------|
| `hit_flesh.wav` | GDC 2015, Timothy McHugh - Gorification: *crunchy flesh impact and blood squirt - hard - 8* |
| `gib_wet.wav` | GDC 2015, Timothy McHugh - Gorification: *flesh guts gore impact blood squirt wet - hard - 49* |
| `death_groan.wav` | GDC 2019, Glitchedtones - Zombie: *Zombie Subject B Groan (8)* |
| `fire_ignite.wav` | GDC 2018, Gregor Quendel - Designed Fire: *Impacts - Large, ignition 03* (first 2 s) |
| `shoot_pistol.wav` | GDC 2017, Gamemaster Audio - Gun Sound Pack: *gun_revolver_pistol_shot_04* |
| `heartbeat.wav` | GDC 2018, Airborne Sound - Human: *Heartbeat, Sound Design, Pulse, Throb, Steady, Accelerate, Panic, Fear* (first lub-dub) |
