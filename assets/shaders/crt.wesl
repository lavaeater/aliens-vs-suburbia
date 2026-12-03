// A CRT monitor over the picture (src/retro/crt.rs): bulging glass with rounded corners,
// red and blue apart towards the edges, glow round bright parts, scanlines that thin
// where it is bright, an aperture grille, darker corners, flicker and static.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

// Same order as `CrtSettings` in crt.rs.
struct CrtParams {
    curvature: f32,
    scanlines: f32,
    scan_size: f32,
    mask: f32,
    mask_size: f32,
    aberration: f32,
    glow: f32,
    vignette: f32,
    flicker: f32,
    noise: f32,
    brightness: f32,
    time: f32,
};

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var screen_sampler: sampler;
@group(0) @binding(2) var<uniform> crt: CrtParams;

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

fn fetch(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(screen, screen_sampler, uv, 0.0).rgb;
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(screen));
    let px = 1.0 / size;

    // The glass: pushed out more the further from the middle, along the other axis too.
    var c = in.uv * 2.0 - 1.0;
    c = c + c * (c.yx * c.yx) * crt.curvature;
    let uv = c * 0.5 + 0.5;

    // Red and blue drift apart outwards.
    let out = (uv - 0.5) * 2.0;
    let shift = out * crt.aberration * px;
    var colour = vec3<f32>(
        fetch(uv + shift).r,
        fetch(uv).g,
        fetch(uv - shift).b,
    );

    // Glow: a soft ring of taps, squared so only the bright parts bleed.
    var blur = vec3<f32>(0.0);
    for (var i = 0; i < 8; i = i + 1) {
        let a = f32(i) * 0.785398;
        let d = vec2<f32>(cos(a), sin(a)) * px;
        blur = blur + fetch(uv + d * 3.0) + fetch(uv + d * 7.0);
    }
    blur = blur / 16.0;
    colour = colour + crt.glow * blur * blur;

    // Scanlines: a beam per line, wider (so the gap thinner) where it is bright.
    let line = uv.y * size.y / crt.scan_size;
    let f = fract(line) - 0.5;
    let lum = max(colour.r, max(colour.g, colour.b));
    let sigma = mix(0.22, 0.42, clamp(lum, 0.0, 1.0));
    let beam = exp(-(f * f) / (2.0 * sigma * sigma));
    colour = colour * mix(1.0, beam, crt.scanlines);

    // Aperture grille, fixed to the screen's own pixels; averages to 1.
    let stripe = u32(floor(in.position.x / crt.mask_size)) % 3u;
    let dark = 1.0 - crt.mask;
    let grille = vec3<f32>(
        select(dark, 1.0, stripe == 0u),
        select(dark, 1.0, stripe == 1u),
        select(dark, 1.0, stripe == 2u),
    );
    colour = colour * grille * (3.0 / (1.0 + 2.0 * dark));

    // Darker corners.
    let v = clamp(16.0 * uv.x * uv.y * (1.0 - uv.x) * (1.0 - uv.y), 0.0, 1.0);
    colour = colour * pow(v, crt.vignette * 0.5);

    // Flicker at mains rate and a slow band rolling up the screen.
    let band = exp(-pow((fract(uv.y * 0.7 - crt.time * 0.12) - 0.5) * 9.0, 2.0));
    colour = colour * (1.0 + crt.flicker * (0.5 * sin(crt.time * 377.0) + band));

    // Static.
    let n = hash(in.position.xy + fract(crt.time * 13.7) * 97.0) - 0.5;
    colour = colour + crt.noise * n;

    colour = colour * crt.brightness;

    // Outside the glass is black; the corners round off with the bulge.
    // A rounded box's signed distance, in the glass's -1..1 units (one pixel is 2 * px).
    let radius = crt.curvature * 0.8;
    let q = abs(c) - vec2<f32>(1.0 - radius);
    let edge = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
    let inside = 1.0 - smoothstep(-3.0 * px.y, 0.0, edge);
    colour = colour * inside;

    return vec4<f32>(max(colour, vec3<f32>(0.0)), 1.0);
}
