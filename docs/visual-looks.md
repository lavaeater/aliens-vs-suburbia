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
  highlights on roads and paving. It does not simulate standing water.
- Fog height is the thickness of a layer centred at the camera focus.
  Density zero disables it. Steps range from 1 to 128. Shafts enable
  volumetric streetlights. Existing distance haze remains independently
  useful. Low graphics disables volumetrics and moon shadows and enforces
  at least two screen pixels per rendered pixel.
- Pixels range from 1 to 8. Nordic starts at 1 and Pixel at 3. Pixel
  uses the existing camera snapping and a full-colour canvas with no
  palette reduction, dithering or ink.
