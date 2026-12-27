# Particle renderer changes

Source is the bevy_sprinkles crate at [7d8cae4](https://github.com/doceazedo/sprinkles/tree/7d8cae40af1213990e2586dd20474ba4c91d8539/crates/bevy_sprinkles).
The upstream MIT and Apache licenses are included. Kenney's bundled CC0
particle textures and all shaders are unchanged. The manifest expands
upstream workspace settings for use as a standalone path dependency.

- compute.rs packs the frame's simulation steps into one persistent dynamic
  uniform buffer. The compute pass selects each step by its byte offset.
  Colliders share a separate fixed-size storage buffer.
- sort.rs reuses the sort uniform buffer. Both passes cache bindings in
  reuse.rs using the layout and every bound GPU resource's identity.
  Each frame retires unused entries. A replacement buffer gets a new binding
  even if a Bevy asset handle stays the same.
- spawning.rs compares the draw uniform bytes before mutating a shader
  buffer asset. Simulation uniforms still update every step.

To compare with upstream, replace the path dependency in the game's
Cargo.toml with the original declaration and regenerate the lockfile with
Cargo. Use the same game profile, compiler options and demo seed.

```toml
bevy_sprinkles = { git = "https://github.com/doceazedo/sprinkles", rev = "7d8cae40af1213990e2586dd20474ba4c91d8539" }
```
