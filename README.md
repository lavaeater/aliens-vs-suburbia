# Aliens vs Suburbia

A 3D tower defense game built with Rust and Bevy. Defend your neighborhood against waves of aliens by building towers and using special abilities.

## Running the game

```bash
cargo run
```

For a faster build without debug overhead:

```bash
cargo run --release
```

### Ink looks

```bash
cargo run -- --play --look warm-sable
cargo run -- --play --look pixel-sable
cargo run -- --play --look wet-sable
```

Choose a look in F12 or cycle with Ctrl+K. **Wet Sable** adds slanting rain,
blue-black ink and broken neon reflections on wet streets. It uses the same
resolution as Warm Sable and limits map lamp shadows to four on High.
Flashlight shadows stay enabled. **Warm Sable** and **Pixel Sable** use flat sunlit
colours, violet shadows and ink contours. Warm Sable
renders at native resolution on High and half resolution on Low. Pixel Sable
uses 3× pixels on both settings. The HUD stays at window resolution.

### Illustrated looks

Try `cargo run -- --demo --players 4 --look black-ice` or switch with F12 or Ctrl+K.
These five looks share Wet Sable’s resolution and shadow limits.

| Look | Command-line name | Treatment |
| --- | --- | --- |
| Another World 2026 | `another-world-2026` | Flat indigo and coral planes at dusk |
| Sunday Massacre | `sunday-massacre` | Turquoise asphalt, cherry red and printed halftone dots |
| Black Ice | `black-ice` | Snow, silver scratches and warm pools of light |
| Midsummer Fever | `midsummer-fever` | Lavender shade, honey light and broken brushstrokes |
| Meat Circuit | `meat-circuit` | Pulsing pink growths and acid-green veins painted onto surfaces |

The snow and growths are visual effects. They leave movement and collisions unchanged.

### Unattended demo

```bash
cargo run -- --demo
```

Run `cargo run -- --demo --players 4` for a controller-free squad demo. The team
scouts in four directions, triggering split-screen, then regroups and follows
the mission. Two and three players also work.

With plain `--demo`, watch a solo SWAT player follow the address, fight the infected and hunt nests.
The demo replays the same level after a four-second result card. Each round
has a three-minute limit so a stuck bot cannot leave the display idle. Demo
rounds leave your campaign save untouched.

Add `--no-intro` to skip the flyby on every loop, `--no-music` to keep just
the effects, or `--low-gfx` for a lighter background run. The bot is tuned for
the first GIS level. Press Esc and quit to the menu to return to normal play.

### Monster encounters

Spawn a single test enemy beside the first player on the GIS starting street.
Use either command, or add `--players 2` to test with a second player.

```bash
cargo run -- --play --campaign gis --no-intro --encounter raker
cargo run -- --play --campaign gis --no-intro --encounter mimic
```

- **Raker** locks its aim during a 0.9-second warning. Step out of the marked
  sector or put a wall between you and the claw. Each sweep can hit each
  exposed player once for 14 damage.
- **Mimic** lies still for two seconds. Approach within 1.85 metres or injure
  it to trigger a twitch and a rise. You have 1.2 seconds to back off before
  it can bite. An undisturbed Mimic wakes after 18 seconds.
- **Alien Offspring** (`--encounter alien_offspring`) splits on death unless
  fire lands the killing blow or there is no room for both shards.

Raker and Mimic are opt-in encounters. Map authors can use `defs/raker.ron`
and `defs/mimic.ron` in enemy waves.

## Map Editor TUI

The map editor is a terminal-based tool for creating and editing map files.

```bash
cargo run --features map-editor -- --map-editor
```

To open an existing map:

```bash
cargo run --features map-editor -- --map-editor --file assets/maps/map_1.ron
```

Maps are saved as `.ron` files under `assets/maps/`.

## Generating maps procedurally

```bash
cargo run -- --create-map
cargo run -- --create-map --seed 42 --w 40 --h 16 --output assets/maps/my_map.ron
```

## Help

```bash
cargo run -- --help
```

## Development

```bash
cargo check   # check for compile errors
cargo test    # run tests
```
