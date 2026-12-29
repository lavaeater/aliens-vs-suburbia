//! Runtime overrides. Keep the saved F12 settings and the original assets intact.
pub(super) mod buildings;
mod fog;
pub(crate) mod infection;
pub(crate) mod spill;
mod weather;
use super::{
    LookMode,
    look::RetroLook,
    mode::PsxLook,
    quality::Quality,
    rows::{LookChanged, Row},
};
use crate::{
    assets::paths::disk_path,
    camera::{
        components::{CameraFocus, GameCamera},
        fog::FogLevel,
    },
    character_editor::state::EditorSession,
};
use bevy::{
    camera::Hdr,
    light::{FogVolume, VolumetricFog, VolumetricLight},
    post_process::bloom::Bloom,
    prelude::*,
};
pub use buildings::Building;
use serde::Deserialize;
use std::collections::HashMap;
pub use weather::Paved;

#[derive(Clone, Debug, Deserialize, serde::Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    #[serde(default)]
    buildings: buildings::Settings,
    #[serde(default)]
    spill: spill::Settings,
    #[serde(default)]
    weather: weather::Settings,
    #[serde(default)]
    infection: infection::Settings,
    textures: bool,
    repeat: f32,
    normals: bool,
    wetness: f32,
    grass: [u8; 3],
    asphalt: [u8; 3],
    pavement: [u8; 3],
    pub moon: [u8; 3],
    pub moon_strength: f32,
    pub shadows: bool,
    lamp: [u8; 3],
    lamp_strength: f32,
    fog_density: f32,
    fog_height: f32,
    fog_steps: u32,
    #[serde(default)]
    fast_fog: bool,
    shafts: bool,
    bloom: f32,
    pub exposure: f32,
    pub saturation: f32,
    pub contrast: f32,
    pub outline: f32,
    pixels: u32,
}

fn parse(s: &str) -> Result<Profile, String> {
    let p: Profile = ron::from_str(s).map_err(|e| e.to_string())?;
    p.spill.validate()?;
    p.weather.validate()?;
    p.infection.validate()?;
    for (value, min, max) in [
        (p.buildings.windows, 0., 1.),
        (p.buildings.glow, 0., 20.),
        (p.buildings.wall_roughness, 0.05, 1.),
        (p.buildings.roof_roughness, 0.05, 1.),
        (p.buildings.radius, 0.01, 3.),
        (p.buildings.thickness, 0.01, 2.),
        (p.repeat, 0.1, 100.),
        (p.wetness, 0., 1.),
        (p.moon_strength, 0., 10.),
        (p.lamp_strength, 0., 10.),
        (p.fog_density, 0., 1.),
        (p.fog_height, 0.1, 50.),
        (p.bloom, 0., 1.),
        (p.exposure, -5., 5.),
        (p.saturation, 0., 3.),
        (p.contrast, 0., 3.),
        (p.outline, 0., 10.),
    ] {
        if !(min..=max).contains(&value) {
            return Err(format!("{value} outside {min}..={max}"));
        }
    }
    if !(1..=8).contains(&p.pixels) || !(1..=128).contains(&p.fog_steps) {
        return Err("invalid pixels or fog_steps".into());
    }
    Ok(p)
}

#[derive(Resource, Default, PartialEq)]
pub struct Active(pub Option<Profile>);
impl Active {
    pub fn canvas(&self, q: Quality, m: LookMode, r: &RetroLook, p: &PsxLook) -> Option<RetroLook> {
        if let Some(n) = &self.0 {
            let pixels = n.pixels.max(if q == Quality::Low { 2 } else { 1 });
            // Even at native resolution, resolve HDR into a separate target before the HUD.
            return Some(RetroLook {
                pixel_size: pixels,
                palette: 0,
                dither: 0.,
                ..default()
            });
        }
        q.canvas_look(m, r, p)
    }
}
pub fn plugin(app: &mut App) {
    app.add_plugins((weather::plugin, infection::plugin))
        .init_resource::<Active>()
        .add_systems(PreUpdate, reload)
        .add_systems(Update, (compare, fog::sync))
        .add_systems(PostUpdate, spill::sync.before(TransformSystems::Propagate))
        .add_systems(
            PostUpdate,
            (terrain, buildings::apply).before(TransformSystems::Propagate),
        );
    configure_views(app);
}

fn configure_views(app: &mut App) {
    // camera_follow creates split panes with deferred commands. Apply HDR and SSAO
    // before quality::set_msaa and render extraction, including their first frame.
    app.add_systems(
        PostUpdate,
        (atmosphere, buildings::occlusion)
            .after(crate::camera::systems::camera_follow)
            .before(TransformSystems::Propagate),
    );
}

fn compare(
    keys: Res<ButtonInput<KeyCode>>,
    mut mode: ResMut<LookMode>,
    active: Res<Active>,
    mut previous: Local<Option<LookMode>>,
    mut changed: MessageWriter<LookChanged>,
) {
    if !keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) {
        return;
    }
    if keys.just_pressed(KeyCode::Insert)
        && let Some(n) = &active.0
    {
        let path = match *mode {
            LookMode::NordicNoir => "looks/nordic-noir.local.ron",
            LookMode::PixelNoir => "looks/pixel-noir.local.ron",
            _ => return,
        };
        match ron::ser::to_string_pretty(n, default())
            .map_err(|e| e.to_string())
            .and_then(|s| std::fs::write(disk_path(path), s).map_err(|e| e.to_string()))
        {
            Ok(()) => info!("Saved {path}"),
            Err(e) => warn!("Could not save {path}: {e}"),
        }
    }
    if keys.just_pressed(KeyCode::Backquote) {
        let other = previous.unwrap_or(if *mode == LookMode::NordicNoir {
            LookMode::PixelNoir
        } else {
            LookMode::NordicNoir
        });
        *previous = Some(*mode);
        *mode = other;
        changed.write(LookChanged(Row::Mode));
    }
}
fn reload(
    mode: Res<LookMode>,
    time: Res<Time<Real>>,
    editor: Option<Res<EditorSession>>,
    mut active: ResMut<Active>,
    mut last: Local<(String, f32, String)>,
) {
    let path = match (*mode, editor.is_none()) {
        (LookMode::NordicNoir, true) => "looks/nordic-noir.ron",
        (LookMode::PixelNoir, true) => "looks/pixel-noir.ron",
        _ => {
            active.set_if_neq(Active(None));
            last.0.clear();
            return;
        }
    };
    let custom = disk_path(path).with_extension("local.ron");
    let now = time.elapsed_secs();
    if last.0 == path && now - last.1 < 0.5 {
        return;
    }
    last.1 = now;
    let source = std::fs::read_to_string(if custom.is_file() {
        custom
    } else {
        disk_path(path)
    })
    .unwrap_or_default();
    if last.0 == path && last.2 == source {
        return;
    }
    if last.0 != path {
        active.set_if_neq(Active(None));
    }
    match parse(&source) {
        Ok(p) => {
            active.set_if_neq(Active(Some(p)));
        }
        Err(e) => warn!("{path}: {e}"),
    }
    last.0 = path.into();
    last.2 = source;
}

#[derive(Component)]
pub struct Street;
#[derive(Component)]
pub(crate) struct Bulb(pub Handle<StandardMaterial>, pub Color);
#[derive(Component)]
struct OriginalLamp(Color, f32);
#[derive(Component)]
struct Mist;
#[derive(Component)]
struct OriginalCamera(bool, Option<Bloom>);
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn atmosphere(
    mut commands: Commands,
    active: Res<Active>,
    quality: Res<Quality>,
    fog: Res<FogLevel>,
    focus: Option<Res<CameraFocus>>,
    cameras: Query<(Entity, Has<Hdr>, Option<&Bloom>, Option<&OriginalCamera>), With<GameCamera>>,
    field: Option<Res<infection::Field>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut lamps: Query<
        (
            Entity,
            &mut SpotLight,
            Option<&OriginalLamp>,
            Option<&Transform>,
            Option<&Bulb>,
        ),
        With<Street>,
    >,
    mut volumes: Query<(Entity, &mut Transform, &mut FogVolume), (With<Mist>, Without<Street>)>,
) {
    let n = active.0.as_ref();
    let high = *quality == Quality::High;
    let mist =
        n.filter(|p| high && *fog != FogLevel::Off && p.fog_density > 0. && !cameras.is_empty());
    let refresh = active.is_changed() || quality.is_changed() || fog.is_changed();
    for (e, hdr, bloom, old) in &cameras {
        if !refresh && old.is_some() == n.is_some() {
            continue;
        }
        let mut c = commands.entity(e);
        if let Some(p) = n {
            if old.is_none() {
                c.insert(OriginalCamera(hdr, bloom.cloned()));
            }
            if p.bloom > 0. {
                c.insert(Bloom {
                    intensity: p.bloom,
                    ..default()
                });
            } else {
                c.remove::<Bloom>();
            }
            if let Some(v) = mist {
                c.insert(VolumetricFog {
                    step_count: v.fog_steps,
                    ..default()
                });
            } else {
                c.remove::<VolumetricFog>();
            }
        } else if let Some(old) = old {
            c.remove::<(OriginalCamera, VolumetricFog, Bloom)>();
            if !old.0 {
                c.remove::<Hdr>();
            }
            if let Some(b) = &old.1 {
                c.insert(b.clone());
            }
        }
    }
    let field = field.as_deref().copied().unwrap_or_default();
    for (e, mut light, old, transform, bulb) in &mut lamps {
        let factor = transform.map_or(1., |t| field.lamp(t.translation.xz()));
        if let Some(b) = bulb
            && let Some(base) = materials.get(&b.0)
        {
            let emission = LinearRgba::from(b.1) * (8. * factor);
            if base.emissive != emission
                && let Some(mut m) = materials.get_mut(&b.0)
            {
                m.emissive = emission;
            }
        }
        if let (Some(p), Some(o)) = (n, old) {
            let intensity = o.1 * p.lamp_strength * factor;
            if light.intensity != intensity {
                light.intensity = intensity;
            }
        }
        if !refresh && old.is_some() == n.is_some() {
            continue;
        }
        let mut c = commands.entity(e);
        if let Some(p) = n {
            if old.is_none() {
                c.insert(OriginalLamp(light.color, light.intensity));
            }
            let [r, g, b] = p.lamp;
            light.color = Color::srgb_u8(r, g, b);
            light.intensity = old.map_or(light.intensity, |o| o.1) * p.lamp_strength * factor;
            if mist.is_some() && p.shafts {
                c.insert(VolumetricLight);
            } else {
                c.remove::<VolumetricLight>();
            }
        } else if let Some(o) = old {
            light.color = o.0;
            light.intensity = o.1;
            c.remove::<(OriginalLamp, VolumetricLight)>();
        }
    }
    let center = focus.map_or(Vec3::ZERO, |f| f.center);
    for (e, mut t, mut volume) in &mut volumes {
        if refresh || mist.is_none() {
            commands.entity(e).despawn();
        } else {
            t.translation = center;
            if let Some(p) = mist {
                volume.density_factor = p.fog_density * field.density();
            }
        }
    }
    if let Some(p) = mist
        && (refresh || volumes.is_empty())
    {
        commands.spawn((
            Mist,
            FogVolume {
                density_factor: p.fog_density * field.density(),
                fog_color: Color::srgb_u8(178, 204, 238),
                ..default()
            },
            Transform::from_translation(center).with_scale(Vec3::new(100., p.fog_height, 100.)),
        ));
    }
}

#[derive(Component)]
pub struct Ground;
type Originals = HashMap<AssetId<StandardMaterial>, StandardMaterial>;
fn terrain(
    active: Res<Active>,
    grounds: Query<&MeshMaterial3d<StandardMaterial>, With<Ground>>,
    mut originals: Local<Originals>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut maps: Local<Option<Maps>>,
) {
    if active.is_changed() {
        for (id, m) in originals.drain() {
            if let Some(mut dst) = materials.get_mut(id) {
                *dst = m;
            }
        }
    }
    let Some(p) = &active.0 else { return };
    let maps = maps.get_or_insert_with(|| Maps::new(&mut images));
    originals.retain(|id, _| materials.contains(*id));
    for h in &grounds {
        if originals.contains_key(&h.id()) {
            continue;
        }
        if let Some(mut m) = materials.get_mut(h.id()) {
            originals.insert(h.id(), m.clone());
            style(&mut m, p, maps);
        }
    }
}
fn style(m: &mut StandardMaterial, p: &Profile, maps: &Maps) {
    let [r, g, b, _] = m.base_color.to_srgba().to_u8_array();
    let (rgb, roughness) = match [r, g, b] {
        [56, 140, 56] => (p.grass, 0.96),
        [56, 58, 64] => (p.asphalt, 0.84 - 0.44 * p.wetness),
        [132, 129, 122] | [140, 133, 122] => (p.pavement, 0.93 - 0.24 * p.wetness),
        [38, 90, 179] => ([53, 95, 119], 0.2),
        [226, 220, 198] => return,
        _ => ([r, g, b], 0.92),
    };
    m.base_color = Color::srgb_u8(rgb[0], rgb[1], rgb[2]);
    m.perceptual_roughness = roughness;
    if p.textures {
        m.uv_transform = bevy::math::Affine2::from_scale(Vec2::splat(1. / p.repeat));
        m.base_color_texture = Some(maps.color.clone());
        if p.normals {
            m.normal_map_texture = Some(maps.normal.clone());
        }
        if p.wetness > 0. && roughness < 0.9 {
            m.metallic_roughness_texture = Some(maps.rough.clone());
        }
    }
}
struct Maps {
    color: Handle<Image>,
    normal: Handle<Image>,
    rough: Handle<Image>,
}
impl Maps {
    fn new(images: &mut Assets<Image>) -> Self {
        use bevy::{
            image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
            render::render_resource::{Extent3d, TextureDimension, TextureFormat},
        };
        let mut make = |bytes, format| {
            let mut image = Image::new(
                Extent3d {
                    width: 128,
                    height: 128,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                bytes,
                format,
                default(),
            );
            image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                ..ImageSamplerDescriptor::linear()
            });
            images.add(image)
        };
        let mut color = vec![];
        let mut normal = vec![];
        let mut rough = vec![];
        for y in 0..128 {
            for x in 0..128 {
                let h = |i: i32, j: i32| {
                    noise(i, j, 32) * 0.45 + noise(i, j, 8) * 0.25 + noise(i, j, 1) * 0.3
                };
                let v = (150. + 105. * h(x, y)) as u8;
                color.extend([v, v, v, 255]);
                normal.extend([
                    (128. + 80. * (h(x - 1, y) - h(x + 1, y))) as u8,
                    (128. + 80. * (h(x, y - 1) - h(x, y + 1))) as u8,
                    255,
                    255,
                ]);
                rough.extend([255, (95. + 160. * noise(x, y, 32)) as u8, 0, 255]);
            }
        }
        Self {
            color: make(color, TextureFormat::Rgba8UnormSrgb),
            normal: make(normal, TextureFormat::Rgba8Unorm),
            rough: make(rough, TextureFormat::Rgba8Unorm),
        }
    }
}
// Periodic value noise so the wet patches and grit cross tile and chunk seams.
fn noise(x: i32, y: i32, s: i32) -> f32 {
    let hash = |i: i32, j: i32| {
        let k = (i.rem_euclid(128 / s) + 128 * j.rem_euclid(128 / s)) as u32;
        let v = k.wrapping_mul(0x9e3779b9);
        (v ^ (v >> 16)).wrapping_mul(0x85ebca6b) as f32 / u32::MAX as f32
    };
    let (i, j) = (x.div_euclid(s), y.div_euclid(s));
    let row = |k| hash(i, k).lerp(hash(i + 1, k), x.rem_euclid(s) as f32 / s as f32);
    row(j).lerp(row(j + 1), y.rem_euclid(s) as f32 / s as f32)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Knob {
    Textures,
    Normals,
    Wetness,
    Shadows,
    Fog,
    FastFog,
    Shafts,
    Bloom,
    Pixels,
    Walls,
    Roofs,
    Windows,
    Spill,
    Rain,
    Puddles,
    Reflections,
    Infection,
    Flicker,
    AlienGlow,
    InfectedFog,
    Occlusion,
}
impl Knob {
    pub const ALL: [Self; 21] = [
        Self::Textures,
        Self::Normals,
        Self::Wetness,
        Self::Shadows,
        Self::Fog,
        Self::FastFog,
        Self::Shafts,
        Self::Bloom,
        Self::Pixels,
        Self::Walls,
        Self::Roofs,
        Self::Windows,
        Self::Spill,
        Self::Rain,
        Self::Puddles,
        Self::Reflections,
        Self::Infection,
        Self::Flicker,
        Self::AlienGlow,
        Self::InfectedFog,
        Self::Occlusion,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Textures => "Textures",
            Self::Normals => "Normals",
            Self::Wetness => "Wetness",
            Self::Shadows => "Moon shadows",
            Self::Fog => "Mist density",
            Self::FastFog => "Fast fog",
            Self::Shafts => "Lamp shafts",
            Self::Bloom => "Bloom",
            Self::Pixels => "Pixels",
            Self::Walls => "Brickwork",
            Self::Roofs => "Roofs",
            Self::Windows => "Windows",
            Self::Spill => "Spill",
            Self::Rain => "Rain",
            Self::Puddles => "Puddles",
            Self::Reflections => "Reflections",
            Self::Infection => "Infection",
            Self::Flicker => "Flicker",
            Self::AlienGlow => "Alien glow",
            Self::InfectedFog => "Alien fog",
            Self::Occlusion => "SSAO",
        }
    }
    pub fn step(self, p: &mut Profile, d: i32) {
        use super::mode::nudge;
        match self {
            Self::Walls => p.buildings.walls = !p.buildings.walls,
            Self::Roofs => p.buildings.roofs = !p.buildings.roofs,
            Self::Rain => p.weather.rain = !p.weather.rain,
            Self::Puddles => p.weather.puddles = !p.weather.puddles,
            Self::Infection => p.infection.enabled = !p.infection.enabled,
            Self::Flicker => p.infection.flicker = !p.infection.flicker,
            Self::AlienGlow => p.infection.glow = !p.infection.glow,
            Self::InfectedFog => p.infection.fog = !p.infection.fog,
            Self::Reflections => p.weather.reflections = !p.weather.reflections,
            Self::Spill => p.spill.enabled = !p.spill.enabled,
            Self::Windows => p.buildings.windows = nudge(p.buildings.windows, 0.1, d, 0., 1.),
            Self::Occlusion => p.buildings.ao = !p.buildings.ao,
            Self::Textures => p.textures = !p.textures,
            Self::Normals => p.normals = !p.normals,
            Self::Shadows => p.shadows = !p.shadows,
            Self::FastFog => p.fast_fog = !p.fast_fog,
            Self::Shafts => p.shafts = !p.shafts,
            Self::Wetness => p.wetness = nudge(p.wetness, 0.1, d, 0., 1.),
            Self::Fog => p.fog_density = nudge(p.fog_density, 0.006, d, 0., 1.),
            Self::Bloom => p.bloom = nudge(p.bloom, 0.05, d, 0., 1.),
            Self::Pixels => p.pixels = p.pixels.saturating_add_signed(d).clamp(1, 8),
        }
    }
    pub fn value(self, p: &Profile) -> String {
        match self {
            Self::Walls => p.buildings.walls.to_string(),
            Self::Roofs => p.buildings.roofs.to_string(),
            Self::Rain => p.weather.rain.to_string(),
            Self::Puddles => p.weather.puddles.to_string(),
            Self::Reflections => p.weather.reflections.to_string(),
            Self::Infection => p.infection.enabled.to_string(),
            Self::Flicker => p.infection.flicker.to_string(),
            Self::AlienGlow => p.infection.glow.to_string(),
            Self::InfectedFog => p.infection.fog.to_string(),
            Self::Spill => p.spill.enabled.to_string(),
            Self::Windows => format!("{:.0}%", 100. * p.buildings.windows),
            Self::Occlusion => p.buildings.ao.to_string(),
            Self::Textures => p.textures.to_string(),
            Self::Normals => p.normals.to_string(),
            Self::Shadows => p.shadows.to_string(),
            Self::FastFog => p.fast_fog.to_string(),
            Self::Shafts => p.shafts.to_string(),
            Self::Wetness => format!("{:.2}", p.wetness),
            Self::Fog => format!("{:.3}", p.fog_density),
            Self::Bloom => format!("{:.2}", p.bloom),
            Self::Pixels => p.pixels.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const N: &str = include_str!("../../assets/looks/nordic-noir.ron");
    const P: &str = include_str!("../../assets/looks/pixel-noir.ron");
    #[test]
    fn profiles_and_bad_edits() {
        assert_eq!(parse(N).unwrap().pixels, 1);
        assert_eq!(parse(P).unwrap().pixels, 3);
        assert!(parse(&N.replace("0.72", "NaN")).is_err());
        assert!(parse(&P.replace("pixels: 3", "pixels: 0")).is_err());
    }
    #[test]
    fn tuning_roundtrips_and_respects_quality() {
        let mut p = parse(N).unwrap();
        for k in Knob::ALL {
            k.step(&mut p, 1);
        }
        assert_eq!(
            parse(&ron::ser::to_string_pretty(&p, default()).unwrap()).unwrap(),
            p
        );
        let a = Active(Some(parse(N).unwrap()));
        let canvas = |q| a.canvas(q, LookMode::NordicNoir, &default(), &default());
        assert_eq!(canvas(Quality::High).unwrap().pixel_size, 1);
        assert_eq!(canvas(Quality::Low).unwrap().pixel_size, 2);
    }
    #[test]
    fn seamless_detail() {
        for s in [1, 8, 32] {
            for i in -1..128 {
                assert_eq!(noise(i, -1, s), noise(i + 128, 127, s));
            }
        }
    }
    #[test]
    fn split_views_have_matching_msaa_on_the_first_frame() {
        use crate::camera::components::{CameraOffset, CameraShake, CameraTarget};
        use crate::camera::systems::camera_follow;
        use crate::player::components::PlayerSlot;
        use crate::settings::resources::GameSettings;
        use bevy::window::PrimaryWindow;

        let mut app = App::new();
        app.register_required_components::<Camera, Msaa>();
        crate::retro::quality::plugin(&mut app);
        configure_views(&mut app);
        app.init_resource::<Assets<StandardMaterial>>()
            .init_resource::<FogLevel>()
            .init_resource::<Time>()
            .init_resource::<CameraFocus>()
            .init_resource::<CameraShake>()
            .insert_resource(GameSettings {
                zoom: 1.0,
                ortho_viewport_height: 1.75,
                pitch_degrees: -54.0,
                ..default()
            })
            .insert_resource(Active(Some(parse(N).unwrap())))
            .add_systems(PostUpdate, camera_follow);
        let world = app.world_mut();
        world.spawn((Window::default(), PrimaryWindow));
        world.spawn((
            GameCamera {},
            Camera3d::default(),
            CameraOffset(Vec3::Y + Vec3::Z),
        ));
        world.spawn((CameraTarget::default(), PlayerSlot(0), Transform::default()));
        let second = world
            .spawn((CameraTarget::default(), PlayerSlot(1), Transform::default()))
            .id();
        app.update();
        for (x, count) in [(0.5, 1), (100., 2), (0.5, 1), (100., 2)] {
            app.world_mut()
                .get_mut::<Transform>(second)
                .unwrap()
                .translation
                .x = x;
            app.update();
            let world = app.world_mut();
            let mut cameras = world.query_filtered::<(&Msaa, Has<bevy::pbr::ScreenSpaceAmbientOcclusion>), With<GameCamera>>();
            assert_eq!(cameras.iter(world).count(), count);
            for (msaa, ao) in cameras.iter(world) {
                assert!(ao);
                assert_eq!(*msaa, Msaa::Off);
            }
        }
    }

    #[test]
    fn terrain_and_camera_restore() {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Quality>()
            .init_resource::<FogLevel>()
            .insert_resource(Active(Some(parse(N).unwrap())))
            .add_systems(
                Update,
                (terrain, atmosphere, buildings::apply, buildings::occlusion),
            );
        let handle = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color: Color::srgb_u8(56, 58, 64),
                ..default()
            });
        app.world_mut()
            .spawn((Ground, MeshMaterial3d(handle.clone())));
        let camera = app.world_mut().spawn(GameCamera {}).id();
        let lamp = app
            .world_mut()
            .spawn((
                Street,
                SpotLight {
                    intensity: 500.,
                    ..default()
                },
            ))
            .id();
        app.update();
        assert!(app.world().get::<Bloom>(camera).is_some());
        assert!(app.world().get::<VolumetricFog>(camera).is_some());
        assert!(
            app.world()
                .resource::<Assets<StandardMaterial>>()
                .get(&handle)
                .unwrap()
                .normal_map_texture
                .is_some()
        );
        app.insert_resource(Active(Some(parse(P).unwrap())));
        app.update();
        assert_eq!(app.world().get::<SpotLight>(lamp).unwrap().intensity, 600.);
        app.insert_resource(Active(None));
        app.update();
        assert!(app.world().get::<Bloom>(camera).is_none());
        assert!(app.world().get::<Hdr>(camera).is_none());
        assert!(app.world().get::<VolumetricFog>(camera).is_none());
        assert_eq!(app.world().get::<SpotLight>(lamp).unwrap().intensity, 500.);
        assert!(
            app.world()
                .resource::<Assets<StandardMaterial>>()
                .get(&handle)
                .unwrap()
                .normal_map_texture
                .is_none()
        );
    }
}
