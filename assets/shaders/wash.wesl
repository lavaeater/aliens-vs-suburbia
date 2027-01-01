// The Wash look (`src/retro/wash.rs`): material colours in two lit/shadow tones and
// restrained watercolour touches (blotchy pigment, darker turned-away edges, paper grain,
// a lifted lit tone).

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
    mesh_view_bindings::view,
    mesh_view_bindings::globals,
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

// Rain-dark ink. The surface pattern belongs to the world, so the puddles
// stay put when the squad moves and agree between split-screen cameras.
fn wet_pigment(base: vec3<f32>, n: vec3<f32>, world: vec3<f32>, light: vec3<f32>, facing: f32) -> vec3<f32> {
    let c = sqrt(max(base, vec3<f32>(0.0)));
    let value = dot(c, vec3<f32>(0.24,0.64,0.12));
    let chroma = max(c.r,max(c.g,c.b)) - min(c.r,min(c.g,c.b));
    let ink = vec3<f32>(0.004,0.010,0.024);
    let jade = vec3<f32>(0.028,0.64,0.36);
    let ice = vec3<f32>(0.39,0.92,0.91);
    let amber = vec3<f32>(1.0,0.24,0.031);
    let p = world.xz;
    let lamp = smoothstep(0.055,0.27,max(light.r,max(light.g,light.b)));
    // Separate moving figures from the street, even when their shoulders
    // have the same normal and colour as a paving slab.
    @if(SKINNED) {
        let suit = select(vec3<f32>(0.12,0.56,0.68),amber,c.r > c.b*1.22);
        let side = step(-0.02,dot(n,normalize(vec3<f32>(0.24,0.72,-0.65))));
        let rim = 1.0-smoothstep(0.12,0.42,facing);
        let cloth = mix(suit, c*c, 0.33) * (0.32+value) * (0.35+0.74*side);
        return ink + cloth + ice * (rim*0.94 + 0.095*lamp);
    }
    @if(!SKINNED) {
        let lawn = n.y > 0.83 && c.g > max(c.r,c.b)*1.12;
        let paving = n.y > 0.83 && chroma < 0.095 && value > 0.12 && value < 0.66;
        if paving {
            let stone = step(0.31,value);
            let slab = p*0.72;
            let seam = fract(slab + vec2<f32>(floor(slab.y)*0.5,0.0));
            let joint = min(seam.x,seam.y);
            let tar = mix(vec3<f32>(0.015,0.032,0.061),vec3<f32>(0.048,0.104,0.125),stone);
            let wet = noise(p*1.12) + 0.24*noise(p*4.2) + 0.07*noise(p*17.0);
            let pool = smoothstep(0.54,0.566,wet);
            var ground = tar * (0.68 + 0.47*step(0.43,wet));
            if stone > 0.5 && joint < 0.013 { ground *= 0.21; }
            if stone > 0.5 && joint > 0.013 && joint < 0.024 { ground += ice*0.06; }
            ground += lamp * (0.04*ice + min(light,vec3<f32>(1.0))*0.10);
            if wet > 0.526 && wet < 0.54 { ground += ice*0.095; }
            if pool == 0.0 { return ground; }
            // Elongated bands of reflected colour broken by wavelets and dry islands.
            let across = normalize(view.world_from_view[0].xz);
            let along = vec2<f32>(dot(p,across),dot(p,vec2<f32>(across.y,-across.x)));
            let ripple = noise(along * vec2<f32>(3.0,22.0) + vec2<f32>(0.0,globals.time*0.85));
            let stripe = noise(vec2<f32>(along.x*1.38 + ripple*0.23,along.y*0.22));
            let sign = mix(jade,amber,step(0.65,noise(p*0.39+7.0)));
            let reflection = sign * (0.13*step(0.52,stripe) + 0.93*step(0.72,stripe));
            ground += pool * (vec3<f32>(0.012,0.047,0.074) + reflection*(0.6+ripple) + ice*0.22*step(0.86,ripple));
            // A drop opens a thin ring then dissolves into the reflected colour.
            let cell = p*1.48;
            let seed = hash(floor(cell));
            let age = fract(globals.time*0.87 + seed*5.0);
            let local = fract(cell)-vec2<f32>(0.32+0.36*seed,0.32+0.36*fract(seed*17.0));
            let ring = abs(length(local)-age*0.22);
            ground += pool*ice*(1.0-age)*0.48*(1.0-smoothstep(0.004,0.017,ring));
            return ground;
        }
        if lawn {
            let tuft = noise(p*1.6)+0.23*noise(p*9.0);
            var green = mix(vec3<f32>(0.004,0.034,0.046),vec3<f32>(0.009,0.085,0.063),step(0.6,tuft));
            let blade = fract(vec2<f32>(p.x+p.y*0.36,p.y)*vec2<f32>(13.0,5.0) + tuft*1.7);
            if tuft > 0.76 && blade.x < 0.13 && blade.y < 0.57 {green += jade*0.32;}
            return green + jade*lamp*0.09;
        }
        // Deep fills, hard bands of side light and a narrow luminous rim.
        let key = dot(n,normalize(vec3<f32>(-0.64,0.58,0.48)));
        let band = 0.15 + 0.38*step(0.05,key) + 0.32*step(0.64,key);
        let warm = c.r > c.b*1.27 && c.r > c.g*1.06;
        let dye = select(mix(ice,jade,step(0.11,chroma)),amber,warm);
        var paint = ink + dye * (0.065+value*value) * (band+lamp*0.21);
        let hatch = fract((world.x-world.z+world.y*0.64)*21.0);
        if key < 0.05 && hatch < 0.20 { paint *= 0.43; }
        paint += ice * 0.82 * (1.0-smoothstep(0.10,0.29,facing));
        return paint;
    }
}

// LookMode::sable_pass 3–7. Keep texture detail on moving figures and
// anchor large marks in world space so they agree across split panes.
fn illustrated(base: vec3<f32>, n: vec3<f32>, world: vec3<f32>, light: vec3<f32>, facing: f32) -> vec3<f32> {
    let c = sqrt(max(base, vec3<f32>(0.0)));
    let v = dot(c, vec3<f32>(0.25,0.6,0.15));
    let spread = max(c.r,max(c.g,c.b))-min(c.r,min(c.g,c.b));
    var flat = n.y > 0.83;
    @if(SKINNED) { flat = false; }
    let grass = flat && c.g > max(c.r,c.b)*1.12;
    let road = flat && spread < 0.08 && v > 0.12 && v < 0.31;
    let stone = flat && spread < 0.08 && v >= 0.31 && v < 0.66;
    let red = c.r > c.g*1.3 && c.r > c.b*1.3;
    let key = dot(n,normalize(vec3<f32>(-0.64,0.7,0.33)));
    let sun = step(0.12,key);
    let lamp = smoothstep(0.06,0.31,max(light.r,max(light.g,light.b)));
    let p = world.xz + world.y*vec2<f32>(0.68,0.84);
    let rim = 1.0-smoothstep(0.08,0.32,facing);
    var paint = base;
    @if(SKINNED) {
        paint = base*1.45 + vec3<f32>(0.055,0.069,0.13);
    }

    // Another World 2026: unbroken planes with a single hard terminator.
    if wash.sable == 3.0 {
        let night = vec3<f32>(0.032,0.018,0.084);
        let coral = vec3<f32>(0.98,0.21,0.16);
        if road { return vec3<f32>(0.115,0.075,0.21); }
        if stone { return vec3<f32>(0.95,0.34,0.27); }
        if grass { return vec3<f32>(0.16,0.066,0.22); }
        let face = select(vec3<f32>(0.23,0.14,0.39),coral,red || v > 0.61);
        var fill = face * (0.32+step(0.34,v)*0.68);
        @if(SKINNED) { fill = floor(paint*5.0)*0.2 + night; }
        return mix(night,fill,sun) + coral*(0.1*lamp + 0.21*step(0.86,key));
    }
    // Sunday Massacre: separate process colours under the print screen.
    if wash.sable == 4.0 {
        if road { paint = vec3<f32>(0.083,0.43,0.44); }
        if stone { paint = vec3<f32>(0.98,0.71,0.42); }
        if red { paint = vec3<f32>(0.91,0.049,0.017); }
        if grass {
            paint = mix(vec3<f32>(0.19,0.38,0.026),vec3<f32>(0.71,0.76,0.073),step(0.58,noise(p*2.6)+0.26*noise(p*19.0)));
        }
        if grass && hash(floor(p*31.0)) > 0.94 { paint *= 0.43; }
        return mix(vec3<f32>(0.013,0.036,0.052)+paint*0.13,paint,sun) + vec3<f32>(0.06,0.036,0.009);
    }
    // Black Ice: exposed asphalt, broken snow cover and warm light pools.
    if wash.sable == 5.0 {
        let frost = vec3<f32>(0.68,0.78,0.99);
        var tone = 0.014 + v*v*(0.045+0.21*sun)+rim*0.19;
        if grass || stone || road {
            let drift = noise(p*0.84)+0.3*noise(p*6.8);
            tone = select(0.18+0.55*step(0.49,drift),0.025+0.045*drift,road);
        }
        // Preserve the silhouette in overlapping flashlight beams.
        var pool = lamp;
        @if(SKINNED) {
            tone = 0.015+0.11*sun+0.48*rim;
            pool *= 0.09;
        }
        let stain = select(vec3<f32>(0.0),vec3<f32>(0.38,0.009,0.006),red);
        return frost*tone + stain + pool*(0.17+min(light,vec3<f32>(1.0)))*vec3<f32>(0.82,0.54,0.26);
    }
    // Midsummer Fever: broken dabs on two scales, broad shadows, flower heads.
    if wash.sable == 6.0 {
        let q = vec2<f32>(p.x+p.y*0.56,p.y)*vec2<f32>(17.0,10.0);
        let brush = q + vec2<f32>(0.44,0.76)*noise(p*7.0);
        let dab = hash(floor(brush+vec2<f32>(hash(floor(brush.yy)),0.0)));
        let field = noise(p*1.64)+0.23*dab;
        let lavender = vec3<f32>(0.22,0.17,0.36);
        let honey = vec3<f32>(1.0,0.64,0.25);
        if road { paint = mix(lavender,vec3<f32>(0.56,0.39,0.34),step(0.79,field)); }
        if stone { paint = vec3<f32>(0.91,0.61,0.38); }
        if grass {
            paint = mix(vec3<f32>(0.054,0.16,0.046),vec3<f32>(0.58,0.64,0.088),field);
            if dab > 0.94 { paint = select(honey,vec3<f32>(1.0,0.88,0.73),dab > 0.97); }
        }
        let undercoat = mix(lavender*0.52+paint*0.17,paint,smoothstep(-0.15,0.43,key));
        return undercoat*(0.78+0.39*dab) + honey*(0.046+0.17*step(0.88,field));
    }
    // Meat Circuit: two branching contours around pulsing, ribbed nodules.
    let bile = vec3<f32>(0.48,1.2,0.008);
    let blood = vec3<f32>(1.4,0.006,0.27);
    let tar = vec3<f32>(0.009,0.004,0.018);
    let pulse = 0.68+0.32*sin(globals.time*2.7+dot(p,vec2<f32>(1.7,0.8)));
    @if(!SKINNED) {
        let tissue = noise(p*1.32)+0.19*noise(p*6.4);
        let vein = abs(tissue-0.58);
        let width = select(0.058,0.014,road || stone);
        if vein < width { return tar + bile*pulse*(1.0-smoothstep(0.0,width*0.33,vein)); }
        if tissue > 0.77 && !road && !stone {
            let rib = fract(tissue*19.0);
            return tar + blood*pulse*smoothstep(0.77,0.94,tissue)*(0.32+0.68*step(0.24,rib));
        }
        if grass { return tar + blood*0.026; }
        if stone || road { paint = vec3<f32>(0.088,0.065,0.096); }
    }
    return tar + paint*(0.22+0.72*sun) + mix(bile,blood,sun)*rim*0.35;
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
    let world = in.world_position.xyz;
    let facing = clamp(dot(pbr_input.N, pbr_input.V), 0.0, 1.0);
    // Uniform style selection keeps derivatives valid and skips the five
    // watercolour noise samples for every Sable fragment.
    var colour: vec3<f32>;
    if wash.sable >= 3.0 {
        colour = illustrated(texture.rgb, pbr_input.N, world, light, facing);
    } else if wash.sable > 1.5 {
        colour = wet_pigment(texture.rgb, pbr_input.N, world, light, facing);
    } else if wash.sable > 0.5 {
        colour = sable_pigment(texture.rgb, pbr_input.N, world, level);
    } else {
        let hue = mix(vec3<f32>(1.0), light / max(level, 0.0001), wash.lamp_hue);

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

        colour = tone;

        // Paper grain, fixed to the screen like the sheet under the paint; the shadows,
        // where the pigment settles into it, take more.
        let px = in.position.xy;
        let grain = noise(px * 0.45) * 0.6 + noise(px * 1.7) * 0.4 - 0.5;
        colour = colour * (1.0 + wash.paper * grain * (2.0 - lit));
    }

    // Anything that glows on its own still does.
    colour = colour + emissive;
    colour = select(colour, texture.rgb, unlit);

    pbr_input.material.base_color = texture;
    out.color = main_pass_post_lighting_processing(pbr_input, vec4<f32>(colour, texture.a));
    return out;
}
}
