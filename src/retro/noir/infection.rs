//! The story owns the outbreak. This renderer only reads its facts, so the
//! waypoint can disappear and changing looks never advances the mission.
use super::{Active, CameraFocus, Quality};
use crate::{
    facts::world::LevelZones,
    general::{components::map_components::Region, systems::map_systems::TileDefinitions},
    map::ground::GroundHeight,
    physics::prelude::Position,
    player::components::{Player, PlayerDead},
};
use bevy::prelude::*;
use turbofacts::Facts;

const ADDRESS: &str = "fjarilstigen_74";

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Settings {
    pub enabled: bool,
    approach: f32,
    spread: f32,
    pub flicker: bool,
    dimming: f32,
    rate: f32,
    pub fog: bool,
    density: f32,
    pub glow: bool,
    tint: [u8; 3],
    lumens: f32,
    pulse: f32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            approach: 24.,
            spread: 23.,
            flicker: true,
            dimming: 0.79,
            rate: 0.53,
            fog: true,
            density: 2.4,
            glow: true,
            tint: [66, 255, 175],
            lumens: 54000.,
            pulse: 0.32,
        }
    }
}
impl Settings {
    pub fn validate(self) -> Result<(), String> {
        for (name, x, min, max) in [
            ("approach", self.approach, 1., 100.),
            ("spread", self.spread, 1., 100.),
            ("dimming", self.dimming, 0., 1.),
            ("rate", self.rate, 0.05, 1.),
            ("density", self.density, 1., 5.),
            ("lumens", self.lumens, 0., 80000.),
            ("pulse", self.pulse, 0., 1.),
        ] {
            if !(min..=max).contains(&x) {
                return Err(format!("infection.{name} outside {min}..={max}"));
            }
        }
        Ok(())
    }
}

#[derive(Resource, Default, Clone, Copy)]
pub(crate) struct Field {
    center: Vec2,
    strength: f32,
    radius: f32,
    clock: f32,
    settings: Settings,
}

fn smooth(t: f32) -> f32 {
    let k = t.clamp(0., 1.);
    k * k * (3. - 2. * k)
}
impl Field {
    fn sample(
        settings: Settings,
        zone: Region,
        tile: f32,
        players: impl Iterator<Item = Vec2>,
        outbreak: bool,
        clock: f32,
    ) -> Self {
        // Match the half-tile boundaries and one-tile border of zone_facts.
        let half = Vec2::new(zone.width as f32, zone.height as f32) * 0.5;
        let center = Vec2::new(zone.x as f32 + 0.5, zone.y as f32 + 0.5) + half;
        let nearest = players
            .map(|p| ((p / tile - center).abs() - half).max(Vec2::ZERO).length())
            .fold(f32::INFINITY, f32::min);
        let strength = if !settings.enabled {
            0.
        } else if outbreak {
            1.
        } else {
            0.84 * smooth(1. - nearest / settings.approach)
        };
        Self {
            center: center * tile,
            radius: tile * settings.spread * strength.sqrt(),
            strength,
            clock,
            settings,
        }
    }
    fn local(self, p: Vec2) -> f32 {
        let d = p.distance(self.center);
        self.strength * smooth((self.radius - d + 2.) / 5.)
    }
    pub(super) fn lamp(self, p: Vec2) -> f32 {
        if !self.settings.flicker || self.strength == 0. {
            return 1.;
        }
        let k = self.local(p);
        if k <= 0. {
            return 1.;
        }
        // Brief, staggered brownouts. No global flash, and never brighter than baseline.
        let phase = (p.dot(Vec2::new(0.137, 0.271))).rem_euclid(1.);
        let t = (self.clock * self.settings.rate * (0.78 + phase * 0.42) + phase).fract();
        let dip =
            smooth(1. - (t - 0.42).abs() / 0.115) + 0.48 * smooth(1. - (t - 0.62).abs() / 0.065);
        1. - k * self.settings.dimming * dip
    }
    pub(super) fn density(self) -> f32 {
        if self.settings.fog {
            1. + (self.settings.density - 1.) * self.strength
        } else {
            1.
        }
    }
    pub(crate) fn thicken(self, fog: &mut DistanceFog) {
        let factor = self.density();
        if factor > 1.
            && let FogFalloff::Linear { start, end } = fog.falloff
        {
            if self.settings.glow && self.settings.lumens > 0. {
                let [r, g, b] = self.settings.tint;
                let tint = Color::srgb_u8(r, g, b).with_alpha(fog.color.alpha());
                fog.color = fog.color.mix(&tint, 0.35 * self.strength);
            }
            let near = (start - 1.25 * (factor - 1.)).max(0.);
            fog.falloff = FogFalloff::Linear {
                start: near,
                end: near + (end - start) / factor,
            };
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Field>()
        .add_systems(Update, update.before(crate::gore::despair::apply_despair))
        .add_systems(PostUpdate, glow.before(TransformSystems::Propagate));
}
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update(
    mut field: ResMut<Field>,
    active: Res<Active>,
    zones: Option<Res<LevelZones>>,
    facts: Option<Res<Facts>>,
    tiles: Option<Res<TileDefinitions>>,
    time: Res<Time>,
    intro: Option<Res<crate::intro::Intro>>,
    players: Query<&Position, (With<Player>, Without<PlayerDead>)>,
) {
    *field = Field::default();
    let (Some(n), Some(zones), Some(facts), Some(tiles)) = (active.0.as_ref(), zones, facts, tiles)
    else {
        return;
    };
    if !n.infection.enabled || crate::intro::holding_camera(intro) {
        return;
    }
    let Some(zone) = zones.get(ADDRESS) else {
        return;
    };
    let outbreak = facts.try_bool("Outbreak") == Some(true);
    if !outbreak && facts.try_text("Waypoint") != Some(ADDRESS) {
        return;
    }
    *field = Field::sample(
        n.infection,
        zone.area,
        tiles.tile_size,
        players.iter().map(|pos| pos.0.xz()),
        outbreak,
        time.elapsed_secs(),
    );
}

#[derive(Component)]
struct AlienGlow;

// Four neighbouring sites on a world-fixed lattice blend in and out at the
// camera edges. The pools stay anchored to the ground while the team moves.
fn glow(
    mut commands: Commands,
    field: Res<Field>,
    quality: Res<Quality>,
    focus: Option<Res<CameraFocus>>,
    ground: Option<Res<GroundHeight>>,
    tiles: Option<Res<TileDefinitions>>,
    mut lights: Query<(Entity, &mut Transform, &mut PointLight), With<AlienGlow>>,
) {
    let s = field.settings;
    let mut pool = lights.iter_mut();
    if field.strength > 0.
        && s.glow
        && s.lumens > 0.
        && let (Some(f), Some(ground), Some(tiles)) = (focus, ground, tiles)
    {
        let [r, g, b] = s.tint;
        let spacing = 4.5;
        let focus = f.center.xz();
        let cell = (focus - field.center) / spacing;
        let base = if *quality == Quality::Low {
            cell
        } else {
            cell.floor()
        };
        for offset in [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE] {
            let site = base + offset;
            let p = field.center + site * spacing;
            let weight = Vec2::ONE - (cell - site).abs();
            let phase =
                p.distance(field.center) * 1.3 - field.clock * s.pulse * std::f32::consts::TAU;
            let pulse = if s.pulse > 0. {
                0.82 + 0.18 * phase.cos()
            } else {
                1.
            };
            let intensity = s.lumens * field.local(p) * weight.x * weight.y * pulse;
            if intensity < 1. {
                continue;
            }
            let t =
                Transform::from_xyz(p.x, tiles.floor_level + ground.height(p.x, p.y) + 0.85, p.y);
            let light = PointLight {
                color: Color::srgb_u8(r, g, b),
                intensity,
                range: 5.8,
                radius: 0.28,
                shadow_maps_enabled: false,
                ..default()
            };
            if let Some((_, mut tr, mut l)) = pool.next() {
                *tr = t;
                *l = light;
            } else {
                commands.spawn((Name::new("Infection glow"), AlienGlow, t, light));
            }
            if *quality == Quality::Low {
                break;
            }
        }
    }
    for (e, ..) in pool {
        commands.entity(e).try_despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outbreak_survives_waypoint_removal_and_switching_looks_cleans_up() {
        use crate::general::components::map_components::Zone;
        let mut app = App::new();
        let profile =
            super::super::parse(include_str!("../../../assets/looks/nordic-noir.ron")).unwrap();
        let mut zones = LevelZones::default();
        zones.0.push(Zone {
            name: ADDRESS.into(),
            area: Region::new(10, 10, 5, 5),
        });
        let mut facts = Facts::default();
        facts.set_text("Waypoint", ADDRESS);
        facts.set_bool("Outbreak", false);
        app.init_resource::<Time>()
            .init_resource::<Field>()
            .init_resource::<Quality>()
            .init_resource::<GroundHeight>()
            .insert_resource(TileDefinitions::new(1., 32., 9.5, 1.))
            .insert_resource(CameraFocus {
                center: Vec3::new(14., 0., 14.),
                primed: true,
                ..default()
            })
            .insert_resource(Active(Some(profile)))
            .insert_resource(facts)
            .insert_resource(zones)
            .add_systems(Update, (update, glow).chain());
        let id = app
            .world_mut()
            .spawn((Player, Position(Vec3::new(17., 0., 13.))))
            .id();
        app.update();
        let mut q = app
            .world_mut()
            .query_filtered::<&PointLight, With<AlienGlow>>();
        assert_eq!(q.iter(app.world()).count(), 4);
        let mut facts = app.world_mut().resource_mut::<Facts>();
        facts.set_bool("Outbreak", true);
        facts.set_text("Waypoint", "");
        app.world_mut().despawn(id);
        app.insert_resource(Quality::Low);
        app.update();
        assert_eq!(app.world().resource::<Field>().strength, 1.);
        assert_eq!(q.iter(app.world()).count(), 1);
        app.insert_resource(Active(None));
        app.update();
        assert_eq!(q.iter(app.world()).count(), 0);
        assert_eq!(app.world().resource::<Field>().density(), 1.);
    }

    fn sample(x: f32, outbreak: bool) -> Field {
        Field::sample(
            Settings::default(),
            Region::new(10, 10, 5, 5),
            1.,
            [Vec2::splat(75.), Vec2::new(x, 13.)].into_iter(),
            outbreak,
            0.,
        )
    }
    #[test]
    fn approach_uses_the_nearest_player_and_zone_edge() {
        let far = sample(40., false);
        assert_eq!(far.strength, 0.);
        assert_eq!(far.density(), 1.);
        let mid = sample(27.5, false);
        assert_eq!(mid.center, Vec2::splat(13.));
        assert!((mid.strength - 0.42).abs() < 0.001);
        let near = sample(16., false);
        assert!(near.density() > mid.density());
        assert!(near.local(Vec2::new(31., 13.)) > mid.local(Vec2::new(31., 13.)));
        assert_eq!(sample(40., true).strength, 1.);
        assert_eq!(sample(40., false).strength, 0.);
    }
    #[test]
    fn flicker_is_local_and_never_exceeds_normal_brightness() {
        let mut f = sample(13., true);
        let mut min = 1_f32;
        for i in 0..300 {
            f.clock = i as f32 / 60.;
            let v = f.lamp(f.center);
            assert!((0.2..=1.).contains(&v));
            min = min.min(v);
            assert_eq!(f.lamp(Vec2::ZERO + Vec2::splat(80.)), 1.);
        }
        assert!(min < 0.4);
        f.settings.flicker = false;
        assert_eq!(f.lamp(f.center), 1.);
        f.settings.fog = false;
        assert_eq!(f.density(), 1.);
    }
}
