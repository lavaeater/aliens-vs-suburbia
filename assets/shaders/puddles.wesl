// Orthographic reflection of local, vertical area lights. Only paved meshes
// draw this pass. Depth testing keeps buildings, road paint and actors in front.
import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::view;

struct Source {
    position: vec4<f32>,
    face: vec4<f32>,
}
struct Water {
    surface: vec4<f32>,
    motion: vec4<f32>,
    lamp: vec4<f32>,
    glass: vec4<f32>,
    sources: array<Source, 24>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> water: Water;

fn hash(p: vec2<f32>) -> f32 {
    let a = fract(p * vec2<f32>(123.34,456.21));
    let b = a + dot(a,a+45.32);
    return fract(b.x*b.y);
}
fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let k = f*f*(3.0-2.0*f);
    return mix(mix(hash(i),hash(i+vec2<f32>(1.0,0.0)),k.x),
               mix(hash(i+vec2<f32>(0.0,1.0)),hash(i+1.0),k.x),k.y);
}

// One expanding ring per cell. Fade before the ring reaches a cell boundary.
fn impact(p: vec2<f32>) -> f32 {
    let id = floor(p);
    let age = fract(water.motion.x*2.15 + hash(id));
    let center = 0.33+0.34*vec2<f32>(hash(id+7.0),hash(id-3.1));
    let d = length(fract(p)-center)-0.32*age;
    return (1.0-age)*(1.0-smoothstep(0.0,0.05,abs(d)));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let world = in.world_position.xyz;
    let p = world.xz/water.surface.y;
    let grain = noise(p*vec2<f32>(36.0,72.0));
    let basin = noise(p*1.63)*0.63+noise(p*4.2+18.0)*0.26+noise(p*14.0)*0.11;
    let coverage = water.surface.x;
    let edge = basin - (0.78 - coverage*0.57);
    let pool = smoothstep(-0.025,0.025,edge)*min(coverage*10.0,1.0);
    let wet = water.surface.z;
    let eye = view.world_from_view[2].xyz;
    let slope = eye.xz/max(eye.y,0.15);
    let axis = normalize(eye.xz+vec2<f32>(0.0001,0.0));
    let side = vec2<f32>(-axis.y,axis.x);
    var ring = 0.0;
    if water.motion.y>0.0 && pool>0.0 {
        ring = impact(world.xz*4.5);
        if water.motion.w>0.5 { ring += impact(world.xz*6.4+5.0)*0.6; }
        ring *= water.motion.y;
    }
    let grit = grain-0.5;
    let distortion = (grit*(0.2-0.13*pool)+ring*0.16);
    let at = world.xz + (axis+side*0.35)*distortion;
    var glow = vec3<f32>(0.0);
    for (var i=0u; i<u32(water.motion.z); i++) {
        let src = water.sources[i];
        let h = src.position.y-world.y;
        let delta = at-src.position.xz;
        // Project the virtual source below the local road plane along the view ray.
        let error = delta - h*slope;
        if h<=0.0 || dot(error,error)>3.24 { continue; }
        if src.position.w==0.0 {
            let streak = vec2<f32>(dot(error,side)*8.0,dot(error,axis)*1.45);
            let d = dot(streak,streak);
            glow += water.lamp.rgb*src.face.w*(0.25/(1.0+d*3.0)+0.72/(1.0+9.0*d));
        } else {
            let normal = src.face.xy;
            let incidence = dot(slope,normal);
            if incidence<0.035 || dot(delta,normal)<0.0 { continue; }
            let dy = dot(error,normal)/incidence;
            let dx = dot(error-slope*dy,vec2<f32>(-normal.y,normal.x));
            let bounds = abs(vec2<f32>(dx,dy))/max(vec2<f32>(src.position.w,src.face.z),vec2<f32>(0.06));
            let pane = (1.0-smoothstep(0.35,0.62,bounds.x))*(1.0-smoothstep(0.29,0.83,bounds.y));
            let frame = 0.20+0.80*smoothstep(0.025,0.09,bounds.x);
            let halo = 0.047/(1.0+dot(error,error)*12.0);
            glow += water.glass.rgb*src.face.w*(pane*frame*0.56+halo);
        }
    }
    let sheen = glow*water.surface.w*wet*(0.44+pool*0.56)*(1.0+grit*0.68);
    let sky = vec3<f32>(0.016,0.027,0.049)*(0.82+grain*0.36+ring*4.2);
    return vec4<f32>(sheen+pool*wet*sky,0.25*wet*pool);
}
