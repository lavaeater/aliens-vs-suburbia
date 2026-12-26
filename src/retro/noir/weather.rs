//! Shared, depth-tested water layer on the existing paved geometry. Reflections
//! use nearby light sources rather than rendering a second view of the town.
use super::{Active, CameraFocus, GameCamera, Quality, Street, buildings::occupancy};
use crate::map::{streaming::ChunkScenery, wall_mesh::WindowSites};
use bevy::{
    light::NotShadowCaster,
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};

const MAX: usize = 24;
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Settings {
    pub rain: bool,
    pub puddles: bool,
    pub reflections: bool,
    intensity: f32,
    speed: f32,
    wind: f32,
    coverage: f32,
    scale: f32,
    ripples: f32,
    strength: f32,
    budget: usize,
    low_budget: usize,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            rain: true,
            intensity: 0.62,
            speed: 1.,
            wind: 0.18,
            puddles: true,
            coverage: 0.52,
            scale: 1.,
            ripples: 0.65,
            reflections: true,
            strength: 0.78,
            budget: 16,
            low_budget: 5,
        }
    }
}
impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        for (x, min, max) in [
            (self.intensity, 0., 1.),
            (self.wind, -1., 1.),
            (self.speed, 0., 4.),
            (self.scale, 0.1, 10.),
            (self.coverage, 0., 1.),
            (self.ripples, 0., 1.),
            (self.strength, 0., 3.),
        ] {
            if !(min..=max).contains(&x) {
                return Err(format!("weather value {x} outside {min}..={max}"));
            }
        }
        if self.budget > MAX || self.low_budget > MAX {
            return Err(format!("weather budgets must be 0..={MAX}"));
        }
        Ok(())
    }
    fn limit(&self, q: Quality) -> usize {
        if !self.reflections || self.strength == 0. {
            0
        } else if q == Quality::Low {
            self.low_budget
        } else {
            self.budget
        }
    }
}
impl Active {
    pub(crate) fn rain(&self, t: f32, q: Quality) -> Vec4 {
        self.0.as_ref().map_or(Vec4::ZERO, |n| {
            let w = &n.weather;
            if !w.rain {
                return Vec4::ZERO;
            }
            Vec4::new(
                t,
                w.intensity * if q == Quality::Low { 0.65 } else { 1. },
                w.speed,
                w.wind,
            )
        })
    }
}
#[derive(Component)]
pub struct Paved;
#[derive(Component)]
struct Film;

#[derive(Clone, Copy, Default, ShaderType)]
struct Source {
    position: Vec4, // xyz and width (zero for a streetlamp)
    face: Vec4,     // outward xz, height, brightness
}
#[derive(Clone, Default, ShaderType)]
struct Params {
    surface: Vec4, // coverage, scale, wetness, strength
    motion: Vec4,  // clock, ripple amplitude, source count, quality
    lamp: Vec4,
    glass: Vec4,
    sources: [Source; MAX],
}
#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct Water {
    #[uniform(0)]
    params: Params,
}
impl Material for Water {
    fn fragment_shader() -> ShaderRef {
        "shaders/puddles.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}
pub(super) fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<Water>::default())
        .add_systems(
            PostUpdate,
            sync.after(super::atmosphere)
                .before(TransformSystems::Propagate),
        );
}
fn tint([r, g, b]: [u8; 3]) -> Vec4 {
    let l = LinearRgba::from(Color::srgb_u8(r, g, b));
    Vec4::new(l.red, l.green, l.blue, 1.)
}
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn sync(
    mut commands: Commands,
    active: Res<Active>,
    quality: Res<Quality>,
    time: Res<Time>,
    focus: Option<Res<CameraFocus>>,
    camera: Query<&Transform, With<GameCamera>>,
    paved: Query<(Entity, &Mesh3d), (With<Paved>, With<ChunkScenery>)>,
    films: Query<(Entity, &ChildOf), With<Film>>,
    windows: Query<&WindowSites>,
    lamps: Query<(&Transform, &SpotLight), With<Street>>,
    mut materials: ResMut<Assets<Water>>,
    mut handle: Local<Option<Handle<Water>>>,
    mut nearby: Local<Vec<(f32, Source)>>,
    intro: Option<Res<crate::intro::Intro>>,
) {
    let current = active.0.as_ref().filter(|n| {
        n.wetness > 0.
            && ((n.weather.puddles && n.weather.coverage > 0.) || n.weather.limit(*quality) > 0)
    });
    let Some((n, focus)) = current
        .zip(focus)
        .filter(|(_, f)| f.primed && !crate::intro::holding_camera(intro))
    else {
        for (e, _) in &films {
            commands.entity(e).try_despawn();
        }
        *handle = None;
        return;
    };
    let w = &n.weather;
    let h = handle.get_or_insert_with(|| materials.add(Water { params: default() }));
    for (owner, mesh) in &paved {
        if !films.iter().any(|(_, p)| p.parent() == owner) {
            commands.spawn((
                Name::new("Wet pavement"),
                Film,
                ChildOf(owner),
                mesh.clone(),
                MeshMaterial3d(h.clone()),
                NotShadowCaster,
                Transform::from_xyz(0., 0.001, 0.),
            ));
        }
    }
    let Some(mut water) = materials.get_mut(h.id()) else {
        return;
    };
    let p = &mut water.params;
    p.surface = Vec4::new(
        if w.puddles { w.coverage } else { 0. },
        w.scale,
        n.wetness,
        w.strength,
    );
    p.lamp = tint(n.lamp);
    p.glass = tint(n.buildings.tint);
    let limit = w.limit(*quality);
    nearby.clear();
    if limit > 0 {
        let eye = camera.single().map_or(Vec3::Y, |t| *t.back());
        // Use the focus plane only to rank sources. The shader uses the actual pavement height.
        let mut consider = |src: Source| {
            let at = src.position.truncate();
            let hit = at.xz() + eye.xz() * ((at.y - focus.center.y).max(0.) / eye.y.max(0.15));
            let d = hit.distance_squared(focus.center.xz());
            if d < 100. {
                nearby.push((if src.position.w == 0. { d * 0.5 } else { d }, src));
            }
        };
        for (t, light) in &lamps {
            if light.intensity > 0. {
                consider(Source {
                    position: (t.translation + Vec3::Y * 0.05).extend(0.),
                    face: Vec4::W * (light.intensity / 80000.),
                })
            }
        }
        if n.buildings.glow > 0. {
            for sites in &windows {
                for pane in sites.0.iter() {
                    if pane.outward.dot(eye) <= 0.
                        || occupancy(pane.cell, pane.row) >= n.buildings.windows
                    {
                        continue;
                    }
                    consider(Source {
                        position: pane.center.extend(pane.size.x),
                        face: Vec4::new(
                            pane.outward.x,
                            pane.outward.z,
                            pane.size.y,
                            n.buildings.glow / 3.2,
                        ),
                    });
                }
            }
        }
        if nearby.len() > limit {
            nearby.select_nth_unstable_by(limit, |a, b| a.0.total_cmp(&b.0));
            nearby.truncate(limit);
        }
        for (dst, (_, src)) in p.sources.iter_mut().zip(nearby.iter()) {
            *dst = *src;
        }
    }
    let rain = active.rain(time.elapsed_secs(), *quality);
    p.motion = Vec4::new(
        rain.x * rain.z,
        rain.y * w.ripples,
        nearby.len() as f32,
        if *quality == Quality::High { 1. } else { 0. },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    fn profile() -> super::super::Profile {
        super::super::parse(include_str!("../../../assets/looks/nordic-noir.ron")).unwrap()
    }
    #[test]
    fn invalid_weather_is_rejected() {
        let mut w = Settings::default();
        w.budget = MAX + 1;
        assert!(w.validate().is_err());
        w.budget = 0;
        w.wind = f32::NAN;
        assert!(w.validate().is_err());
    }
    #[test]
    fn water_tracks_streaming_budget_and_reset() {
        let mut app = App::new();
        let mut n = profile();
        n.weather.low_budget = 1;
        app.init_resource::<Assets<Water>>()
            .init_resource::<Time>()
            .init_resource::<Quality>()
            .insert_resource(CameraFocus {
                primed: true,
                ..default()
            })
            .insert_resource(Active(Some(n.clone())))
            .add_systems(Update, sync);
        let owner = app
            .world_mut()
            .spawn((Paved, ChunkScenery, Mesh3d::default()))
            .id();
        for x in [1., 2., 25.] {
            app.world_mut().spawn((
                Street,
                SpotLight {
                    intensity: 80000.,
                    ..default()
                },
                Transform::from_xyz(x, 1., 0.),
            ));
        }
        let mut q = app
            .world_mut()
            .query_filtered::<&MeshMaterial3d<Water>, With<Film>>();
        let count = |app: &App, h: &MeshMaterial3d<Water>| {
            app.world()
                .resource::<Assets<Water>>()
                .get(h.id())
                .unwrap()
                .params
                .motion
                .z
        };
        app.update();
        app.update();
        assert_eq!(count(&app, q.single(app.world()).unwrap()), 2.);
        app.insert_resource(Quality::Low);
        app.update();
        assert_eq!(count(&app, q.single(app.world()).unwrap()), 1.);
        n.weather.reflections = false;
        n.weather.rain = false;
        app.insert_resource(Active(Some(n.clone())));
        app.update();
        assert_eq!(
            app.world().resource::<Active>().rain(1., Quality::High),
            Vec4::ZERO
        );
        assert_eq!(count(&app, q.single(app.world()).unwrap()), 0.);
        app.insert_resource(Active(None));
        app.update();
        assert_eq!(q.iter(app.world()).count(), 0);
        app.insert_resource(Active(Some(n)));
        app.update();
        app.world_mut().despawn(owner);
        app.update();
        assert_eq!(q.iter(app.world()).count(), 0);
    }
}
