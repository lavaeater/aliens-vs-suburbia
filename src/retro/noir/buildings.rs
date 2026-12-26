//! Detail the existing chunk batches without adding lights or a draw per window.
use super::{Active, GameCamera, Originals, Quality, noise};
use crate::map::wall_mesh::Panel;
use bevy::{
    core_pipeline::prepass::{DepthPrepass, NormalPrepass},
    pbr::{ScreenSpaceAmbientOcclusion as Ssao, ScreenSpaceAmbientOcclusionQualityLevel as Level},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Settings {
    pub walls: bool,
    pub roofs: bool,
    pub windows: f32,
    pub glow: f32,
    pub tint: [u8; 3],
    pub roof_roughness: f32,
    pub wall_roughness: f32,
    pub ao: bool,
    pub radius: f32,
    pub thickness: f32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            walls: true,
            roofs: true,
            windows: 0.44,
            glow: 3.2,
            tint: [255, 184, 107],
            roof_roughness: 0.54,
            wall_roughness: 0.91,
            ao: true,
            radius: 0.38,
            thickness: 0.16,
        }
    }
}

#[derive(Component)]
pub struct Building;

#[derive(Component)]
pub(crate) struct OwnedPrepasses {
    depth: bool,
    normal: bool,
}

#[allow(clippy::type_complexity)]
pub(crate) fn occlusion(
    mut commands: Commands,
    active: Res<Active>,
    quality: Res<Quality>,
    cameras: Query<
        (
            Entity,
            Has<DepthPrepass>,
            Has<NormalPrepass>,
            Has<Ssao>,
            Option<&OwnedPrepasses>,
        ),
        With<GameCamera>,
    >,
) {
    let settings = active
        .0
        .as_ref()
        .map(|n| &n.buildings)
        .filter(|s| s.ao && *quality == Quality::High);
    for (e, depth, normal, existing, owned) in &cameras {
        let mut c = commands.entity(e);
        if let Some(s) = settings {
            if existing && (owned.is_none() || !active.is_changed()) {
                continue;
            }
            if owned.is_none() {
                c.insert(OwnedPrepasses {
                    depth: !depth,
                    normal: !normal,
                });
            }
            c.insert(Ssao {
                quality_level: Level::Medium,
                radius: s.radius,
                constant_object_thickness: s.thickness,
            });
        } else if let Some(old) = owned {
            c.remove::<(Ssao, OwnedPrepasses)>();
            if old.depth {
                c.remove::<DepthPrepass>();
            }
            if old.normal {
                c.remove::<NormalPrepass>();
            }
        }
    }
}

pub(super) struct Atlas {
    settings: Settings,
    color: Handle<Image>,
    normal: Handle<Image>,
    rough: Handle<Image>,
    light: Handle<Image>,
}

pub(super) fn apply(
    active: Res<Active>,
    buildings: Query<&MeshMaterial3d<StandardMaterial>, With<Building>>,
    mut originals: Local<Originals>,
    mut atlas: Local<Option<Atlas>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    if active.is_changed() {
        for (id, m) in originals.drain() {
            if let Some(mut dst) = materials.get_mut(id) {
                *dst = m;
            }
        }
    }
    let Some(n) = &active.0 else { return };
    let s = &n.buildings;
    if buildings.is_empty() || (!s.walls && !s.roofs && s.windows == 0.) {
        return;
    }
    if atlas.as_ref().is_none_or(|a| &a.settings != s) {
        *atlas = Some(Atlas::new(s, &mut images));
    }
    let Some(a) = atlas.as_ref() else { return };
    originals.retain(|id, _| materials.contains(*id));
    for h in &buildings {
        if originals.contains_key(&h.id()) {
            continue;
        }
        if let Some(mut m) = materials.get_mut(h.id()) {
            originals.insert(h.id(), m.clone());
            m.base_color_texture = Some(a.color.clone());
            m.metallic_roughness_texture = Some(a.rough.clone());
            m.perceptual_roughness = 1.;
            if n.normals {
                m.normal_map_texture = Some(a.normal.clone());
            }
            let [r, g, b] = s.tint;
            m.emissive = LinearRgba::from(Color::srgb_u8(r, g, b)) * s.glow;
            m.emissive_texture = Some(a.light.clone());
        }
    }
}

const SIDE: u32 = 512;
impl Atlas {
    fn new(s: &Settings, images: &mut Assets<Image>) -> Self {
        let mut color = Vec::new();
        let mut light = Vec::new();
        let mut normal = Vec::new();
        let mut rough = Vec::new();
        for y in 0..SIDE {
            for x in 0..SIDE {
                let cell = (x / 64 + 8 * (y / 64)) as u8;
                let px = sample(s, cell, x % 64, y % 64);
                color.extend([px.albedo, px.albedo, px.albedo, 255]);
                light.extend([px.emission, px.emission, px.emission, 255]);
                normal.extend([px.nx, px.ny, 255, 255]);
                rough.extend([255, (px.roughness * 255.) as u8, 0, 255]);
            }
        }
        let mut add = |bytes, format| {
            images.add(Image::new(
                Extent3d {
                    width: SIDE,
                    height: SIDE,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                bytes,
                format,
                default(),
            ))
        };
        Self {
            settings: s.clone(),
            color: add(color, TextureFormat::Rgba8UnormSrgb),
            normal: add(normal, TextureFormat::Rgba8Unorm),
            rough: add(rough, TextureFormat::Rgba8Unorm),
            light: add(light, TextureFormat::Rgba8Unorm),
        }
    }
}

struct Sample {
    albedo: u8,
    emission: u8,
    nx: u8,
    ny: u8,
    roughness: f32,
}
pub(super) fn occupancy(cell: u8, row: u32) -> f32 {
    (room_seed(cell, row) as f32 + 0.5) / 16.
}
fn room_seed(cell: u8, row: u32) -> u32 {
    (u32::from(cell) * 13 + row * 7) % 16
}

fn sample(s: &Settings, cell: u8, x: u32, y: u32) -> Sample {
    let mut p = Sample {
        albedo: 255,
        emission: 0,
        nx: 128,
        ny: 128,
        roughness: 0.92,
    };
    let kind = Panel::from_cell(cell);
    let grit = noise(x as i32 + cell as i32, y as i32, 1);
    let stain = noise(x as i32 + cell as i32 * 7, y as i32, 16);
    match kind {
        Panel::Roof if s.roofs => {
            // Staggered sheet joints, raised ribs and mottled weathering.
            let u = (x + 8 * (y / 32)) % 16;
            let v = y % 32;
            p.albedo = if u == 0 || v == 0 {
                118
            } else if u == 1 {
                250
            } else {
                (172. + 51. * stain + 27. * grit) as u8
            };
            p.nx = match u {
                0 => 62,
                1 => 195,
                _ => 120 + (grit * 16.) as u8,
            };
            p.ny = if v == 1 { 171 } else { 128 };
            p.roughness = (s.roof_roughness + 0.22 * (stain - 0.5)).clamp(0.05, 1.);
        }
        Panel::Brick | Panel::Facade(_) | Panel::Glass => {
            if s.walls && kind != Panel::Glass {
                let u = (x + 8 * (y / 7)) % 16;
                let v = y % 7;
                p.albedo = if u == 0 || v == 0 {
                    148
                } else {
                    (180. + 38. * grit + 36. * stain) as u8
                };
                p.nx = match u {
                    0 => 93,
                    1 => 160,
                    _ => 128,
                };
                p.ny = match v {
                    0 => 84,
                    1 => 166,
                    _ => 128,
                };
                p.roughness = s.wall_roughness;
            }
            let (u, v, row) = match kind {
                Panel::Glass => (x, y, 0),
                Panel::Facade(rows) if s.walls || s.windows > 0. => {
                    let yy = y * u32::from(rows);
                    let v = yy % 64;
                    if !(12..52).contains(&x) || !(15..52).contains(&v) {
                        return p;
                    }
                    if !(15..49).contains(&x) || !(19..49).contains(&v) {
                        p.albedo = if v < 19 { 235 } else { 108 };
                        return p;
                    }
                    ((x - 15) * 64 / 34, (v - 19) * 64 / 30, yy / 64)
                }
                _ => return p,
            };
            if s.windows == 0. && kind == Panel::Glass {
                return p;
            }
            // Vary occupancy by facade and floor, keeping the same home lit after restreaming.
            let seed = room_seed(cell, row);
            let lit = occupancy(cell, row) < s.windows;
            let bar = (30..34).contains(&u) || (kind != Panel::Glass && (43..47).contains(&v));
            p.albedo = if bar {
                121
            } else if lit {
                210
            } else {
                66
            };
            p.roughness = 0.25;
            if lit && !bar {
                let curtain = u < 6 + seed % 9 || u > 55;
                let shade = if curtain {
                    0.36
                } else if v > 55 {
                    0.65
                } else {
                    1.
                };
                p.emission = ((120. + v as f32 * 1.6 + seed as f32 * 2.) * shade) as u8;
            }
        }
        _ => {}
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn occupied_panes_never_light_roofs_or_trim() {
        let mut s = Settings::default();
        let count = |s: &Settings| {
            (0..16)
                .filter(|&i| sample(s, i, 20, 25).emission > 0)
                .count()
        };
        assert_eq!(count(&s), 7);
        s.windows = 1.;
        assert_eq!(count(&s), 16);
        assert!(sample(&s, 16, 24, 30).emission > 0);
        for cell in 48..64 {
            assert_eq!(sample(&s, cell, 20, 25).emission, 0);
        }
        s.windows = 0.;
        assert_eq!(count(&s), 0);
    }
    #[test]
    fn leaving_noir_restores_the_chunk_material_and_msaa() {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_plugins(crate::retro::quality::plugin)
            .add_systems(PostUpdate, (apply, occlusion));
        let profile =
            super::super::parse(include_str!("../../../assets/looks/pixel-noir.ron")).unwrap();
        app.insert_resource(Active(Some(profile)));
        let camera = app.world_mut().spawn((GameCamera {}, Msaa::Sample4)).id();
        let h = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                perceptual_roughness: 0.71,
                ..default()
            });
        app.world_mut().spawn((Building, MeshMaterial3d(h.clone())));
        app.update();
        let material = |app: &App| {
            app.world()
                .resource::<Assets<StandardMaterial>>()
                .get(&h)
                .unwrap()
                .clone()
        };
        assert!(material(&app).emissive_texture.is_some());
        assert!(material(&app).normal_map_texture.is_some());
        assert_eq!(app.world().get::<Msaa>(camera), Some(&Msaa::Off));
        app.insert_resource(Active(None));
        app.update();
        let restored = material(&app);
        assert!(
            restored.emissive_texture.is_none()
                && restored.base_color_texture.is_none()
                && restored.metallic_roughness_texture.is_none()
                && restored.normal_map_texture.is_none()
        );
        assert_eq!(restored.perceptual_roughness, 0.71);
        assert_eq!(app.world().get::<Msaa>(camera), Some(&Msaa::Sample4));
        assert!(app.world().get::<Ssao>(camera).is_none());
    }
    #[test]
    fn occlusion_restores_preexisting_depth_and_releases_normals() {
        let mut app = App::new();
        app.init_resource::<Quality>()
            .insert_resource(Active(Some(
                super::super::parse(include_str!("../../../assets/looks/nordic-noir.ron")).unwrap(),
            )))
            .add_systems(Update, occlusion);
        let e = app.world_mut().spawn((GameCamera {}, DepthPrepass)).id();
        app.update();
        assert!(app.world().get::<Ssao>(e).is_some());
        app.insert_resource(Quality::Low);
        app.update();
        assert!(app.world().get::<Ssao>(e).is_none());
        assert!(app.world().get::<DepthPrepass>(e).is_some());
        assert!(app.world().get::<NormalPrepass>(e).is_none());
    }
}
