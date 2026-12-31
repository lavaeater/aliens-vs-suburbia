// The Wash look (`src/retro/wash.rs`): material colours in two lit/shadow tones and
// restrained watercolour touches (blotchy pigment, darker turned-away edges, paper grain,
// a lifted lit tone).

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
    deep_at: f32,
    deep: f32,
    bleed: f32,
    bleed_size: f32,
    edge: f32,
    paper: f32,
    lift: f32,
    colour: f32,
    lamp_hue: f32,
    sable: f32,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> wash: WashParams;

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

// A restrained set of print pigments in linear space. Keep the street legible
// in night levels by separating the sun-facing planes from actual lamp pools.
fn sable_pigment(base: vec3<f32>, n: vec3<f32>, world: vec3<f32>, light: f32) -> vec3<f32> {
    let c = sqrt(max(base, vec3<f32>(0.0)));
    let value = dot(c, vec3<f32>(0.25, 0.6, 0.15));
    let peak = max(c.r, max(c.g, c.b));
    let chroma = peak - min(c.r, min(c.g, c.b));
    let paper = vec3<f32>(1.0, 0.855, 0.60);
    let rose = vec3<f32>(0.89, 0.39, 0.24);
    let sea = vec3<f32>(0.13, 0.54, 0.56);
    let ink = vec3<f32>(0.046, 0.036, 0.090);
    let paint = floor(c * 6.0 + 0.5) / 6.0;
    var pigment = mix(ink, paper, floor(value * 7.0 + 0.5) / 7.0);
    if chroma > 0.065 {
        let tint = select(sea, rose, c.r > max(c.g, c.b));
        pigment = mix(pigment, tint * (0.46 + value) + paint * 0.22, 0.74);
        if c.r > c.b * 1.55 && c.g > c.r * 0.78 {
            pigment = mix(pigment, vec3<f32>(1.0, 0.58, 0.12), 0.62);
        }
    }
    let flat = n.y > 0.83;
    let lawn = flat && c.g > max(c.r, c.b) * 1.12;
    let road = flat && distance(c, vec3<f32>(0.199,0.206,0.226)) < 0.036;
    if lawn {
        let field = noise(world.xz * 0.22) + 0.18 * noise(world.xz * 1.07);
        pigment = mix(vec3<f32>(0.32,0.76,0.51), vec3<f32>(0.96,0.73,0.25), step(0.52,field));
        pigment = mix(pigment, paper, 0.24 * step(0.77,field));
    }
    if road {
        // Long, wind-blown bands of red dust crossing the asphalt.
        let sand = noise(world.xz * vec2<f32>(0.26,1.3)) + 0.14 * noise(world.xz * 4.0);
        pigment = mix(vec3<f32>(0.85,0.30,0.18), vec3<f32>(0.99,0.49,0.26), step(0.54,sand));
        pigment = mix(pigment, vec3<f32>(1.0,0.66,0.34), step(0.82,sand));
    } else if flat && chroma < 0.08 && value > 0.31 && value < 0.65 {
        // Buff stone, with sparse broken seams and a fine bevel on the sunny side.
        let slab = world.xz * 0.72;
        let offset = vec2<f32>(floor(slab.y)*0.5, 0.0);
        let joint = fract(slab + offset);
        let lip = min(joint.x, joint.y);
        let wear = noise(world.xz * 2.8);
        pigment = mix(vec3<f32>(0.87,0.59,0.32),paper,step(0.34,wear) * 0.40);
        if lip < 0.008 && wear > 0.32 { pigment *= 0.55; }
        if lip > 0.008 && lip < 0.021 { pigment *= 1.13; }
    } else if flat && chroma < 0.08 && value > 0.13 && value <= 0.31 {
        pigment = vec3<f32>(0.225,0.25,0.415);
    } else if !flat && chroma < 0.13 {
        pigment = mix(vec3<f32>(0.11,0.26,0.39),paper,smoothstep(0.24,0.8,value));
    }
    // A hard terminator with cool bounced light, plus a sliver of ochre rim.
    let sun = dot(n, normalize(vec3<f32>(-0.58,0.72,0.38)));
    let shade = mix(ink, vec3<f32>(0.18,0.24,0.60), 0.28 + 0.55 * value);
    var result = mix(shade + 0.13 * pigment, pigment, smoothstep(0.17,0.20,sun));
    result = mix(result, paper, 0.12 * step(0.9,sun));
    result = mix(result, paper, 0.075 * smoothstep(0.16,0.20,light));
    // Small broken strokes anchored in the ground, not in the camera.
    if lawn || road {
        let p = vec2<f32>(world.x + world.z * 0.45,world.z) * vec2<f32>(4.5,8.0);
        let seed = hash(floor(p));
        let local = fract(p) - vec2<f32>(0.5,0.25 + 0.5 * seed);
        let stroke = abs(local.y + local.x * (seed - 0.45));
        let tick = abs(local.y + local.x * 0.82 + 0.14);
        if seed > 0.92 && ((abs(local.x) < 0.17 && stroke < 0.042) ||
                (abs(local.x) < 0.10 && tick < 0.038)) {
            result *= 0.47;
        }
    }
    return result;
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

    // The pigment: authored texture colour (or vertex/material colour on procedural meshes).
    // Keep broad color regions such as skin, gloves, and equipment; the Wash tones replace
    // the texture's baked lighting while the restrained pigment variation remains.
    var pigment = texture.rgb;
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

    var colour = tone;

    // Paper grain, fixed to the screen like the sheet under the paint; the shadows,
    // where the pigment settles into it, take more.
    let px = in.position.xy;
    let grain = noise(px * 0.45) * 0.6 + noise(px * 1.7) * 0.4 - 0.5;
    colour = colour * (1.0 + wash.paper * grain * (2.0 - lit));

    if wash.sable > 0.5 {
        colour = sable_pigment(texture.rgb, pbr_input.N, world, level);
    }

    // Anything that glows on its own still does.
    colour = colour + emissive;
    colour = select(colour, texture.rgb, unlit);

    pbr_input.material.base_color = texture;
    out.color = main_pass_post_lighting_processing(pbr_input, vec4<f32>(colour, texture.a));
    return out;
}
}
