// The Wash look (`src/retro/wash.rs`): flat material colours in two lit/shadow tones,
// irregular broken hatch strokes, and restrained watercolour touches (blotchy pigment,
// darker turned-away edges, paper grain, a lifted lit tone).

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
    mesh_view_bindings::view,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

// Same order as `WashParams` in wash.rs.
struct WashParams {
    shadow: vec4<f32>,
    split: f32,
    soft: f32,
    spacing: f32,
    cover: f32,
    line_shade: f32,
    wobble: f32,
    deep_at: f32,
    deep: f32,
    bleed: f32,
    bleed_size: f32,
    edge: f32,
    paper: f32,
    lift: f32,
    colour: f32,
    lamp_hue: f32,
    _pad: f32,
};

struct WashAlbedo {
    flat_albedo: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> wash: WashParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> albedo: WashAlbedo;

const PAPER: vec3<f32> = vec3<f32>(0.93, 0.89, 0.8);

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2<f32>(1.0, 0.0));
    let c = hash(i + vec2<f32>(0.0, 1.0));
    let d = hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn blotches(p: vec2<f32>) -> f32 {
    return noise(p) * 0.55 + noise(p * 2.3 + 17.0) * 0.3 + noise(p * 5.1 + 3.0) * 0.15;
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );

@if(PREPASS_PIPELINE) {
    return deferred_output(in, pbr_input);
}

@if(!PREPASS_PIPELINE) {
    var out: FragmentOutput;
    let texture = pbr_input.material.base_color;

    // Glows, rings, health bars stay as they are (picked at the end: the derivatives
    // below need every fragment to get there).
    let unlit = (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) != 0u;
    let emissive = pbr_input.material.emissive.rgb;

    // The light alone, on a white matte surface: no specular, so no highlights.
    pbr_input.material.base_color = vec4<f32>(1.0, 1.0, 1.0, 1.0);
    pbr_input.material.metallic = 0.0;
    pbr_input.material.perceptual_roughness = 1.0;
    pbr_input.material.reflectance = vec3<f32>(0.0);
    pbr_input.material.clearcoat = 0.0;
    let light = apply_pbr_lighting(pbr_input).rgb;
    let level = max(light.r, max(light.g, light.b));
    let hue = mix(vec3<f32>(1.0), light / max(level, 0.0001), wash.lamp_hue);

    let world = in.world_position.xyz;
    let right = view.world_from_view[0].xyz;
    let up = view.world_from_view[1].xyz;

    // The pigment: the model's colour, a little less chroma, laid on unevenly.
    var pigment = albedo.flat_albedo.rgb;
@if(VERTEX_COLORS) {
    // Procedural map meshes carry their authored terrain/wall colours here.
    pigment *= in.color.rgb;
}
    let grey = dot(pigment, vec3<f32>(0.2126, 0.7152, 0.0722));
    pigment = mix(vec3<f32>(grey), pigment, wash.colour);
    let blot = blotches(vec2<f32>(dot(world, right), dot(world, up)) / wash.bleed_size) - 0.5;
    pigment = pigment * (1.0 + wash.bleed * 2.0 * blot);
    // Pooled at the edges, where the surface turns away.
    let facing = clamp(dot(pbr_input.N, pbr_input.V), 0.0, 1.0);
    pigment = pigment * (1.0 - wash.edge * pow(1.0 - facing, 3.0));

    // Two tones, a crisp but smooth edge between them.
    let aa = max(fwidth(level), 0.0005);
    let lit = smoothstep(wash.split - aa, wash.split + aa, level);
    var shadow_tone = pigment * wash.shadow.rgb;
    if wash.deep_at > 0.0 {
        let night = 1.0 - smoothstep(wash.deep_at - aa, wash.deep_at + aa, level);
        shadow_tone = shadow_tone * mix(1.0, wash.deep, night);
    }
    let light_tone = mix(pigment * hue, PAPER, wash.lift);
    let tone = mix(shadow_tone, light_tone, lit);

    // Hatching: short, hand-like strokes with stable irregular gaps and edges.
    let across = dot(world, right) / wash.spacing;
    var d = dot(world, up) / wash.spacing;
    let row = floor(d);
    d = d + wash.wobble * 0.6 * (noise(vec2<f32>(across * 0.12, row * 0.37)) - 0.5);
    let darkness = clamp(1.0 - level / wash.split, 0.0, 1.0);
    let in_shadow = wash.cover * mix(0.2, 1.0, darkness);
    var on_lit = 0.0;
    if wash.soft > 0.0 {
        let past = clamp((level - wash.split) / (wash.split * wash.soft), 0.0, 1.0);
        on_lit = wash.cover * 0.2 * (1.0 - past);
    }
    let cover = mix(in_shadow, on_lit, lit);
    let row_id = floor(d);
    let segment = floor(across / 6.0);
    let segment_pos = fract(across / 6.0);
    let seed = vec2<f32>(row_id, segment);
    let start = 0.08 + hash(seed + 13.7) * 0.22;
    let end = 0.68 + hash(seed + 29.1) * 0.26;
    let ends = smoothstep(start, start + 0.06, segment_pos)
        * (1.0 - smoothstep(end - 0.06, end, segment_pos));
    let t = abs(fract(d + 0.5) - 0.5) * 2.0;
    let w = max(fwidth(d) * 2.0, 0.001);
    let roughness = noise(vec2<f32>(across * 0.7, row_id * 3.1));
    let stroke_width = cover * mix(0.72, 1.25, roughness);
    let line = (1.0 - smoothstep(stroke_width - w, stroke_width + w, t)) * ends;
    let line_tone = mix(shadow_tone * wash.line_shade, shadow_tone, lit);
    var colour = mix(tone, line_tone, line * step(0.001, cover));

    // Paper grain, fixed to the screen like the sheet under the paint; the shadows,
    // where the pigment settles into it, take more.
    let px = in.position.xy;
    let grain = noise(px * 0.45) * 0.6 + noise(px * 1.7) * 0.4 - 0.5;
    colour = colour * (1.0 + wash.paper * grain * (2.0 - lit));

    // Anything that glows on its own still does.
    colour = colour + emissive;
    colour = select(colour, texture.rgb, unlit);

    pbr_input.material.base_color = texture;
    out.color = main_pass_post_lighting_processing(pbr_input, vec4<f32>(colour, texture.a));
    return out;
}
}
