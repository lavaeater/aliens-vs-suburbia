// Scanlines over the picture (src/retro/crt.rs): one sample per pixel, darkened in
// horizontal bands fixed to the screen's own pixel rows.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

// Same order as `CrtSettings` in crt.rs.
struct CrtParams {
    scanlines: f32,
    scan_size: f32,
    _pad0: f32,
    _pad1: f32,
};

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var screen_sampler: sampler;
@group(0) @binding(2) var<uniform> crt: CrtParams;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let colour = textureSampleLevel(screen, screen_sampler, in.uv, 0.0).rgb;
    // 1 in the middle of a line, 0 in the gap between two.
    let wave = 0.5 + 0.5 * cos(in.position.y / crt.scan_size * 6.2831853);
    let shade = 1.0 - crt.scanlines * (1.0 - wave);
    return vec4<f32>(colour * shade, 1.0);
}
