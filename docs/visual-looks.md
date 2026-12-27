# Visual looks

## Art direction

Salem on a wet November night. Cold moonlight catches roof edges and damp
asphalt. Amber pools around the lamps guide the players past dark lawns.
Keep the neighbourhood recognisably Swedish. Reserve the strongest unnatural
colours for the infection. Use *Replaced* and *The Last Night* as references
for light, depth and silhouette readability.

## Plan

1. Preserve the existing looks. Compare the same camera position without
   restarting. Separate quality from art direction.
2. Build Nordic Noir with textured roads and lawns, varied roughness, wetness,
   restrained bloom, moon shadows, warm lamps and optional volumetric mist.
3. Derive Pixel Noir with full colour, crisp low-resolution rendering and a
   native-resolution HUD. Compare both at the spawn, playground and outbreak.
4. Evaluate ambient occlusion, illuminated windows, surface blending, weathering,
   rain, puddles and reflections against GPU frame time.
5. Prototype Neon Noir, The Mist and Outbreak. Drive flicker, colour and
   contaminated ground from story facts. Keep player silhouettes, pickups and
   the waypoint legible even in combat.

## Try the first two presets

Run either command at the repository root. Omit `--no-intro` for the flight.
The regional fly-in uses its own baked, unlit scenery. Terrain changes apply
to the streamed town, including the landing area.

```sh
cargo run -- --play --campaign gis --no-intro --look nordic-noir
cargo run -- --play --campaign gis --no-intro --look pixel-noir
```

| Control | Action |
|---|---|
| Ctrl+K / Ctrl+Shift+K | Cycle all eight modes forward / backward |
| Ctrl+Backquote | Compare the current look with Nordic Noir, or Pixel Noir when starting on Nordic. Press again to return |
| Pause | Freeze an active match without the menu. Pause or Escape resumes |
| F12 | Tune the current look. Noir rows control textures, normals, wetness, moon shadows, mist density, lamp shafts, bloom and pixel size |
| Ctrl+U / Ctrl+I | Decrease / increase rendered pixel size |
| Ctrl+O | Cycle Off, Haze and Thick. Off disables the Noir volume too |
| Ctrl+L | Cycle sky presets. Choose Night for the moon settings |
| Ctrl+Insert | Save the current Noir values to that preset's local copy, replacing any previous local copy |

### Configuration and reset

The shipped profiles live in `assets/looks/nordic-noir.ron` and
`assets/looks/pixel-noir.ron`. The corresponding `.local.ron` file wins
when present. Move it aside to restore the shipped preset. The active file
is polled every half second, including during a freeze. Invalid edits log a
warning and keep the last valid settings for that look. Unsaved Noir panel
edits last until switching profiles or editing the file. The existing
`retro-settings.ron` still holds the selected mode and shared F12 settings
including quality, sky and lamp style. The six older looks keep their
existing configuration. Switching away removes the Noir overrides.

- Colours are sRGB byte triples. Moon and streetlight strengths multiply
  the existing lights. Exposure, saturation and shadow contrast compose
  with the game's dread grade. Set outline and bloom to zero to disable.
- The ground uses a shared procedural set of colour, normal and roughness
  textures with surface-specific tints and roughness. Repeat is the width
  of one texture in world units. Wetness runs from 0 to 1 and changes
  highlights on roads and paving. It also scales the water layer described below.
- Fog height is the thickness of a layer centred at the camera focus.
  Density zero disables it. Steps range from 1 to 128. Shafts enable
  volumetric streetlights. Existing distance haze remains independently
  useful. Low graphics disables volumetrics and moon shadows and enforces
  at least two screen pixels per rendered pixel.
- Pixels range from 1 to 8. Nordic starts at 1 and Pixel at 3. Pixel
  uses the existing camera snapping and a full-colour canvas with no
  palette reduction, dithering or ink.

## Building materials and ambient occlusion

In Nordic Noir or Pixel Noir, press Pause near a row of houses. Open F12
and try **Brickwork**, **Roofs**, **Windows**, **Spill** and **SSAO** separately.
Ctrl+Insert saves these settings with the rest of the profile. Switching
to another family of looks restores the original building materials.
Older Noir profiles without a `buildings` section use the defaults below.

```ron
buildings: (
    walls: true, roofs: true, windows: 0.44, glow: 3.2,
    tint: (255, 184, 107), roof_roughness: 0.54, wall_roughness: 0.91,
    ao: true, radius: 0.38, thickness: 0.16,
),
```

- `windows` controls the fraction of occupied rooms from 0 to 1. The
  same panes light up on each visit. The terraced houses use their
  modelled glass. Simpler imported buildings use one to three rows of
  windows based on storeys. Ordinary perimeter walls get no windows.
  The warm glow comes from an emission map and the existing bloom.
  Nearby panes also light the ground when Spill is on. Adjust `glow` (0–20) and
  `tint` (sRGB bytes) to change the light.
- `walls` adds brickwork and `roofs` adds weathered sheet seams. Both
  roughness settings accept 0.05–1. Lower values give tighter highlights.
  The profile's Normals toggle also controls the surface relief.
- `ao` enables medium-quality screen-space ambient occlusion on High.
  Tune `radius` (0.01–3) for the reach of contact shadows and `thickness`
  (0.01–2) for the assumed depth of objects. Start small to avoid halos.
  SSAO switches off MSAA while active. Turning SSAO off returns to the
  quality preset's anti-aliasing. Low graphics skips SSAO.
- These effects cover the town's streamed wall and house meshes. The
  regional flight scenery still uses its baked materials.

## Window spill

Use **F12 → Spill** to compare the same lit windows with and without light
on the street. Both profiles accept this top-level setting. Older profiles
get these defaults automatically.

```ron
spill: (enabled: true, lumens: 4500.0, range: 2.2, budget: 12, low_budget: 3),
```

- The game places spotlights at occupied panes and aims them down and out.
  They share the windows' tint. Lumens (0–50000) sets the intensity at
  the default glow of 3.2. Changing glow scales the spill proportionally.
  Range (0.1–6) is in world units. Short ranges limit light leaking
  through obstacles because these lights cast no shadows.
- High and Low have separate caps (0–48). Zero disables spill for that
  quality level. Nearby lit windows compete for the available lights.
  More distant panes retain their emissive appearance. Window lights use
  neither volumetric beams nor streetlamp shadow slots.
- Only streamed gameplay buildings receive these lights. The selection
  refreshes when the camera focus moves 0.2 units, chunks change or a
  setting changes. Unloading the building removes its lights.
- To measure a change, use `--perf` with a fixed seed and camera position.
  After warm-up, compare the five-second frame-time summaries and light
  counts with Spill on and off.

## Rain and reflected light

Use **F12 → Rain**, **Puddles** and **Reflections** independently. Turn off
Rain to see the wet street after a storm. Turn off Puddles to keep just the
thin sheen on wet paving. Set Wetness to zero to remove the water layer.
Switching out of Noir removes the overlay and rain. Ctrl+Insert saves the
current choices to the local profile. Both Noir profiles accept the following
top-level block, also used as defaults for older files.

```ron
weather: (
    rain: true, intensity: 0.62, speed: 1.0, wind: 0.18,
    puddles: true, coverage: 0.52, scale: 1.0, ripples: 0.65,
    reflections: true, strength: 0.78, budget: 16, low_budget: 5,
),
```

- Streaks animate on the scene canvas behind the HUD. Intensity (0–1)
  controls density, wind (−1 to 1) controls slant, and speed (0–4)
  controls time. Pausing freezes both rain and ripples.
- Puddles stay fixed to the streamed road and pavement geometry. Adjust
  coverage (0–1), pattern scale (0.1–10) and ripple strength (0–1).
  These are visual effects. They do not change movement or accumulate water.
- The water shader projects glowing window rectangles and streetlamp bulbs
  onto the local road plane along the orthographic view direction. Strength
  (0–3) controls brightness. Reflections follow window occupancy and work
  independently of spill. They approximate nearby light sources and do not
  trace scene occlusion or mirror characters and other geometry.
- Budgets (0–24) limit the combined source count. Low graphics uses fewer
  sources, sparser rain and one ripple layer. The water material shares
  existing mesh handles and needs no additional lights or reflection camera.

## Infection around Fjärilstigen 74

In either Noir look, **F12 → Infection** switches the whole effect on or
off. **Flicker**, **Alien fog** and **Alien glow** work separately.
Ctrl+Insert saves local changes. Turning off infection leaves the mission
and the existing weather, danger grading and lamp settings intact.

The closest living player sets the buildup. It starts at the configured
distance from the edge of the composed address zone. Backing away eases
it until the story sets `Outbreak`. That fact keeps the infection active
after the waypoint clears. The effect skips the intro and other maps
without the address. Restarting takes its state from the new match.

Both profiles accept this top-level block. Older files use these defaults.

```ron
infection: (
    enabled: true, approach: 24.0, spread: 23.0,
    flicker: true, dimming: 0.79, rate: 0.53,
    fog: true, density: 2.4,
    glow: true, tint: (66, 255, 175), lumens: 54000.0, pulse: 0.32,
),
```

- Approach and maximum spread are in tiles (1–100). The glow and lamp
  disturbances expand from the address, with a soft boundary.
- Dimming (0–1) controls the maximum fraction lost by a lamp. Rate
  (0.05–1) is the approximate number of dimming cycles per second.
  Lamps run out of phase. Disable Flicker for steady lighting.
- Density (1–5) scales the existing fog. Low graphics uses distance haze.
  High also thickens the volumetric layer. Ctrl+O still controls scene fog.
- Tint is an sRGB byte triple. Lumens (0–80000) controls the local glow.
  Pulse (0–1 cycles per second) sets the outward pulse speed. Zero keeps
  the light steady. No infection lights cast shadows.

The glow uses up to four nearby lights on High and one at the camera
focus on Low. With both Alien fog and Alien glow on, the haze also picks
up the configured tint as density increases. The streetlamp bulbs, light
pools and wet-road reflections dim together.

## Fast volumetric fog

On High, open **F12 → Fast fog** to compare the optimized light integration
with Bevy's original volumetric fog. Ctrl+Insert saves the active look's
local profile. The equivalent top-level RON field is `fast_fog: true` or
`fast_fog: false`. It defaults on in the shipped Nordic Noir profile and
off in Pixel Noir. Older local profiles without the field keep stock fog.
The toggle changes the shader and can cause a brief pipeline rebuild.
Low quality and Ctrl+O fog-off still skip the volumetric pass.

The optimized path uses the same density, colour, shadows, lamp flicker
and `fog_steps`. On a ray entirely inside one lighting cluster it reads
the light list once, then integrates each lamp along the ray. Samples
outside that lamp's range or cone skip shadow sampling. The accumulation
order changes, so tiny floating-point differences are possible. Rays
crossing cluster boundaries and textured densities keep Bevy's loop.

The code specializes Bevy 0.20's embedded WESL source in memory. Disabling
Fast fog or leaving Noir restores the original asset. On engine upgrades
check the insertion point in `src/retro/noir/fog.rs` and test the shader
in-game. An unrecognized insertion point leaves the stock shader in place.
