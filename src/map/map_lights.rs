//! Lights placed around the map, now that there is no ambient light to see by.
//!
//! [`plan_lights`] is pure: it reads the tile grid and decides what goes where. The map's
//! features get their own lights (a sickly green throb at each alien spawn, a red beacon at
//! the goal, a soft lamp at each player spawn); the rest of the floor is covered by lights
//! kept at least [`SPACING`] tiles apart, the ones against a wall first, since that is where
//! a lamp post or a lantern would be. Those cycle through every kind of light on purpose,
//! so one map shows them all side by side: street lamps (a spot pointing down from a post),
//! lanterns (a flickering low point light), floodlights (a spot on a wall, aimed out across
//! the floor) and neon globes (a coloured, pulsing point light). [`LampStyle::White`] (the
//! default, `retro-settings.ron` `lamps`) spawns every one of those as a plain white
//! street lamp instead.
//!
//! `map::streaming` holds the plan per chunk and calls [`spawn_light`] for the chunks near
//! the camera.

use std::collections::HashMap;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::camera::components::GameCamera;
use crate::general::systems::lights_systems::{LightAnimation, LightStyle};
use crate::map::{BitFlags, MapFeatures};

/// Minimum distance between two placed lights, in tiles.
pub const SPACING: f32 = 5.0;

/// What the planned lamps become when they spawn (`retro-settings.ron` `lamps`, the F12
/// panel's Scene row). The plan is the same either way; only the fixtures differ.
#[derive(Resource, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LampStyle {
    /// Plain white street lamps everywhere: no lanterns, floodlights or neon globes.
    #[default]
    White,
    /// Warm street lamps, flickering lanterns, floodlights on the walls and coloured neon
    /// globes in the open.
    Mixed,
}

impl LampStyle {
    pub fn step(self) -> Self {
        match self {
            LampStyle::White => LampStyle::Mixed,
            LampStyle::Mixed => LampStyle::White,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            LampStyle::White => "white street lamps",
            LampStyle::Mixed => "mixed",
        }
    }

    /// The fixture a planned light gets. Spawn, goal and player-start lights mark
    /// something, so they keep their colours.
    pub fn restyle(self, kind: LightKind) -> LightKind {
        match (self, kind) {
            (
                LampStyle::White,
                LightKind::Lantern | LightKind::Floodlight { .. } | LightKind::Neon { .. },
            ) => LightKind::StreetLamp,
            _ => kind,
        }
    }

    fn street_lamp_colour(self) -> Color {
        match self {
            LampStyle::White => Color::srgb(1.0, 0.97, 0.92),
            LampStyle::Mixed => Color::srgb(1.0, 0.78, 0.5),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightKind {
    StreetLamp,
    Lantern,
    /// Mounted on the wall at `wall`, shining out over the tile.
    Floodlight {
        wall: (i32, i32),
    },
    /// `hue` in degrees.
    Neon {
        hue: f32,
    },
    AlienSpawn,
    Goal,
    PlayerSpawn,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightPlan {
    pub kind: LightKind,
    /// Grid `(col, row)` of the tile it stands on.
    pub tile: (i32, i32),
}

fn flags(tiles: &[Vec<u64>], (col, row): (i32, i32)) -> Option<BitFlags<MapFeatures>> {
    let raw = *tiles
        .get(usize::try_from(row).ok()?)?
        .get(usize::try_from(col).ok()?)?;
    (raw != 0).then(|| BitFlags::from_bits_truncate(raw))
}

fn is_open(tiles: &[Vec<u64>], tile: (i32, i32)) -> bool {
    flags(tiles, tile).is_some_and(|f| {
        !f.intersects(MapFeatures::ImpassableForPlayers | MapFeatures::ImpassableForEnemies)
    })
}

fn is_solid_wall(tiles: &[Vec<u64>], tile: (i32, i32)) -> bool {
    flags(tiles, tile).is_some_and(|f| {
        f.contains(MapFeatures::ImpassableForPlayers | MapFeatures::ImpassableForEnemies)
    })
}

/// A stable shuffle key, so lights spread over the map instead of piling into the first
/// rows the scan reaches.
fn scatter_key((col, row): (i32, i32)) -> u32 {
    let mut h = (col as u32).wrapping_mul(0x9e37_79b9) ^ (row as u32).wrapping_mul(0x85eb_ca6b);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^ (h >> 12)
}

const NEIGHBOURS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Decide every light for a (padded) tile grid. Deterministic: the same map always gets
/// the same lights.
pub fn plan_lights(tiles: &[Vec<u64>]) -> Vec<LightPlan> {
    let mut plan = Vec::new();
    let mut open = Vec::new();

    for (row, cols) in tiles.iter().enumerate() {
        for (col, &raw) in cols.iter().enumerate() {
            if raw == 0 {
                continue;
            }
            let tile = (col as i32, row as i32);
            let f = BitFlags::<MapFeatures>::from_bits_truncate(raw);
            let feature = if f.contains(MapFeatures::EnemySpawn) {
                Some(LightKind::AlienSpawn)
            } else if f.contains(MapFeatures::EnemyExit) {
                Some(LightKind::Goal)
            } else if f.contains(MapFeatures::PlayerSpawn) {
                Some(LightKind::PlayerSpawn)
            } else {
                None
            };
            match feature {
                Some(kind) => plan.push(LightPlan { kind, tile }),
                None if is_open(tiles, tile) => open.push(tile),
                None => {}
            }
        }
    }

    let wall_beside = |(col, row): (i32, i32)| {
        NEIGHBOURS
            .iter()
            .map(|(dx, dy)| (col + dx, row + dy))
            .find(|&n| is_solid_wall(tiles, n))
    };
    open.sort_by_cached_key(|&t| (wall_beside(t).is_none(), scatter_key(t)));

    // Placed lights by `SPACING`-sized cell, so a tile only checks the lights around it: a
    // big map plans thousands.
    let cell = |(col, row): (i32, i32)| {
        let size = SPACING as i32;
        (col.div_euclid(size), row.div_euclid(size))
    };
    let mut placed: HashMap<(i32, i32), Vec<(i32, i32)>> = HashMap::new();
    for light in &plan {
        placed.entry(cell(light.tile)).or_default().push(light.tile);
    }
    let far_enough = |placed: &HashMap<(i32, i32), Vec<(i32, i32)>>, tile: (i32, i32)| {
        let (cx, cy) = cell(tile);
        (cy - 1..=cy + 1)
            .flat_map(|y| (cx - 1..=cx + 1).map(move |x| (x, y)))
            .filter_map(|c| placed.get(&c))
            .flatten()
            .all(|other| {
                let (dx, dy) = ((other.0 - tile.0) as f32, (other.1 - tile.1) as f32);
                dx * dx + dy * dy >= SPACING * SPACING
            })
    };

    let (mut along_walls, mut in_the_open) = (0usize, 0usize);
    for tile in open {
        if !far_enough(&placed, tile) {
            continue;
        }
        let kind = if let Some(wall) = wall_beside(tile) {
            along_walls += 1;
            match along_walls % 3 {
                1 => LightKind::StreetLamp,
                2 => LightKind::Lantern,
                _ => LightKind::Floodlight { wall },
            }
        } else {
            in_the_open += 1;
            if in_the_open % 2 == 1 {
                LightKind::Neon {
                    hue: (scatter_key(tile) % 360) as f32,
                }
            } else {
                LightKind::StreetLamp
            }
        };
        plan.push(LightPlan { kind, tile });
        placed.entry(cell(tile)).or_default().push(tile);
    }
    plan
}

// ── Spawning ────────────────────────────────────────────────────────────────

/// Light levels, in lumens (Bevy's unit for point and spot lights alike). Tuned for the
/// default camera exposure, against the 5000 lux the old sun gave.
mod lumens {
    pub const STREET_LAMP: f32 = 80_000.0;
    pub const LANTERN: f32 = 14_000.0;
    pub const FLOODLIGHT: f32 = 120_000.0;
    pub const NEON: f32 = 25_000.0;
    pub const ALIEN_SPAWN: f32 = 45_000.0;
    pub const GOAL: f32 = 45_000.0;
    pub const PLAYER_SPAWN: f32 = 30_000.0;
}

/// Lamps allowed a shadow map at once, the ones nearest the point under the camera. Each one
/// is a render pass of its own, and it is their number that costs, not what they draw: 61
/// took 26 ms a frame, 16 stays at 60 FPS. With lamps about 8 tiles apart this reaches well
/// past the edge of the picture at normal zoom, so a shadow switching off happens off
/// screen.
const SHADOW_LAMPS: usize = 16;

/// Which of these lamps get a shadow map: the `budget` nearest `focus`.
fn shadow_budget(lamps: &[Vec2], focus: Vec2, budget: usize) -> Vec<bool> {
    let mut order: Vec<usize> = (0..lamps.len()).collect();
    order.sort_by(|&a, &b| {
        let distance = |i: usize| lamps.get(i).map_or(f32::MAX, |p| p.distance_squared(focus));
        distance(a).total_cmp(&distance(b))
    });
    let mut chosen = vec![false; lamps.len()];
    for i in order.into_iter().take(budget) {
        if let Some(slot) = chosen.get_mut(i) {
            *slot = true;
        }
    }
    chosen
}

// Maximum projection of a spherical sector onto a plane normal. If the
// normal lies outside the cone, the closest direction is on the rim.
fn cone_reach(dot: f32, sin: f32, cos: f32) -> f32 {
    if dot >= cos {
        1.
    } else {
        (dot * cos + (1. - dot * dot).max(0.).sqrt() * sin).max(0.)
    }
}

fn cone_in_view(
    light: &SpotLight,
    tr: &GlobalTransform,
    view: &bevy::camera::primitives::Frustum,
) -> bool {
    let (sin, cos) = light.outer_angle.sin_cos();
    let axis = *tr.forward();
    let origin = tr.translation().extend(1.);
    view.half_spaces.iter().all(|plane| {
        let side = plane.normal_d().dot(origin);
        side >= 0.
            || side + light.range * cone_reach(plane.normal_d().truncate().dot(axis), sin, cos)
                >= -0.01
    })
}

fn lamp_budget(shadows: bool, mode: Option<crate::retro::LookMode>) -> usize {
    if !shadows {
        0
    } else if mode.is_some_and(|m| {
        m.sable()
            && !matches!(
                m,
                crate::retro::LookMode::WarmSable | crate::retro::LookMode::PixelSable
            )
    }) {
        // Stylized lighting needs few shadow maps. Keep one nearby shadow per
        // split pane at four players and leave the flashlights independent.
        4
    } else {
        SHADOW_LAMPS
    }
}

/// Give the lamps near the camera their shadows and take them from the rest.
pub fn budget_lamp_shadows(
    mut lamps: Query<(&mut SpotLight, &GlobalTransform), With<MapLight>>,
    cameras: Query<
        (&GlobalTransform, Option<&bevy::camera::primitives::Frustum>),
        With<GameCamera>,
    >,
    quality: Option<Res<crate::retro::Quality>>,
    mode: Option<Res<crate::retro::LookMode>>,
) {
    if cameras.is_empty() {
        return;
    };
    let at: Vec<Vec2> = lamps
        .iter()
        .map(|(_, lamp)| lamp.translation().xz())
        .collect();
    let budget = lamp_budget(
        quality.is_none_or(|q| q.lamp_shadows()),
        mode.as_deref().copied(),
    );
    let mut chosen = vec![false; at.len()];
    let count = cameras.iter().count();
    for (index, (camera, _)) in cameras.iter().enumerate() {
        let share = budget / count + usize::from(index < budget % count);
        let nearby = shadow_budget(&at, camera.translation().xz(), share);
        for (selected, near) in chosen.iter_mut().zip(nearby) {
            *selected |= near;
        }
    }
    for ((mut lamp, tr), shadow) in lamps.iter_mut().zip(chosen) {
        let shadow = shadow
            && cameras
                .iter()
                .any(|(_, view)| view.is_none_or(|v| cone_in_view(&lamp, tr, v)));
        // Reading through `Mut` doesn't mark it changed; only a real change should.
        if lamp.shadow_maps_enabled != shadow {
            lamp.shadow_maps_enabled = shadow;
        }
    }
}

const STREET_LAMP_HEIGHT: f32 = 1.4;

/// A placed light's fixture, so it can be found (and filtered out of the inspector).
#[derive(Component)]
pub struct MapLight;

pub struct Fixtures {
    pole: Handle<Mesh>,
    bulb: Handle<Mesh>,
    lantern: Handle<Mesh>,
    flood: Handle<Mesh>,
    metal: Handle<StandardMaterial>,
}

fn glow(
    materials: &mut Assets<StandardMaterial>,
    color: Color,
    strength: f32,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: color,
        emissive: LinearRgba::from(color) * strength,
        unlit: true,
        ..default()
    })
}

impl Fixtures {
    pub fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Self {
        Self {
            pole: meshes.add(Cylinder::new(0.025, STREET_LAMP_HEIGHT)),
            bulb: meshes.add(Sphere::new(0.06)),
            lantern: meshes.add(Cuboid::new(0.08, 0.12, 0.08)),
            flood: meshes.add(Cuboid::new(0.14, 0.08, 0.06)),
            metal: materials.add(StandardMaterial {
                base_color: Color::srgb(0.12, 0.12, 0.13),
                metallic: 0.6,
                perceptual_roughness: 0.5,
                ..default()
            }),
        }
    }
}

fn point(color: Color, intensity: f32, range: f32) -> PointLight {
    PointLight {
        color,
        intensity,
        range,
        shadow_maps_enabled: false,
        ..default()
    }
}

#[allow(clippy::too_many_lines)]
#[allow(clippy::too_many_arguments)]
pub fn spawn_light(
    commands: &mut ChildSpawnerCommands,
    materials: &mut Assets<StandardMaterial>,
    fx: &Fixtures,
    style: LampStyle,
    kind: LightKind,
    at: Vec3,
    tile: f32,
    seed: f32,
) {
    match style.restyle(kind) {
        LightKind::StreetLamp => {
            let warm = style.street_lamp_colour();
            let top = at + Vec3::Y * STREET_LAMP_HEIGHT;
            commands.spawn((
                Name::from("Street Lamp"),
                MapLight,
                Mesh3d(fx.pole.clone()),
                MeshMaterial3d(fx.metal.clone()),
                Transform::from_translation(at + Vec3::Y * STREET_LAMP_HEIGHT * 0.5),
            ));
            let bulb = glow(materials, warm, 8.);
            commands.spawn((
                Name::from("Street Lamp Bulb"),
                MapLight,
                Mesh3d(fx.bulb.clone()),
                MeshMaterial3d(bulb.clone()),
                NotShadowCaster,
                Transform::from_translation(top),
            ));
            commands.spawn((
                Name::from("Street Lamp Light"),
                crate::retro::noir::Street,
                crate::retro::noir::Bulb(bulb, warm),
                MapLight,
                SpotLight {
                    color: warm,
                    intensity: lumens::STREET_LAMP,
                    range: 4.8,
                    outer_angle: 0.95,
                    inner_angle: 0.6,
                    // `budget_lamp_shadows` hands these out.
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(top - Vec3::Y * 0.05).looking_at(at, Vec3::Z),
            ));
        }
        LightKind::Lantern => {
            let flame = Color::srgb(1.0, 0.55, 0.2);
            let spot = at + Vec3::Y * 0.3;
            commands.spawn((
                Name::from("Lantern"),
                MapLight,
                Mesh3d(fx.lantern.clone()),
                MeshMaterial3d(glow(materials, flame, 6.0)),
                NotShadowCaster,
                Transform::from_translation(spot),
            ));
            commands.spawn((
                Name::from("Lantern Light"),
                MapLight,
                point(flame, lumens::LANTERN, 2.8),
                LightAnimation {
                    base: lumens::LANTERN,
                    style: LightStyle::Flicker { seed },
                },
                Transform::from_translation(spot + Vec3::Y * 0.1),
            ));
        }
        LightKind::Floodlight { wall } => {
            let cold = Color::srgb(0.85, 0.92, 1.0);
            // On the face of the wall, a little over head height, aimed away from it and
            // down at the floor two tiles out.
            let wall_at = Vec3::new(tile * wall.0 as f32, at.y, tile * wall.1 as f32);
            let out = (at - wall_at).normalize_or(Vec3::X);
            let mount = wall_at + out * (tile * 0.55) + Vec3::Y * 1.0;
            let target = at + out * (tile * 2.0);
            commands.spawn((
                Name::from("Floodlight"),
                MapLight,
                Mesh3d(fx.flood.clone()),
                MeshMaterial3d(glow(materials, cold, 5.0)),
                NotShadowCaster,
                Transform::from_translation(mount).looking_at(target, Vec3::Y),
            ));
            commands.spawn((
                Name::from("Floodlight Light"),
                MapLight,
                SpotLight {
                    color: cold,
                    intensity: lumens::FLOODLIGHT,
                    range: 6.4,
                    outer_angle: 0.7,
                    inner_angle: 0.45,
                    // `budget_lamp_shadows` hands these out.
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(mount + out * 0.05).looking_at(target, Vec3::Y),
            ));
        }
        LightKind::Neon { hue } => {
            let color = Color::hsl(hue, 0.9, 0.55);
            let spot = at + Vec3::Y * 0.6;
            commands.spawn((
                Name::from("Neon Globe"),
                MapLight,
                Mesh3d(fx.bulb.clone()),
                MeshMaterial3d(glow(materials, color, 10.0)),
                NotShadowCaster,
                Transform::from_translation(spot).with_scale(Vec3::splat(1.5)),
            ));
            commands.spawn((
                Name::from("Neon Light"),
                MapLight,
                point(color, lumens::NEON, 3.2),
                LightAnimation {
                    base: lumens::NEON,
                    style: LightStyle::Pulse {
                        speed: 0.25 + (seed * 0.37).fract() * 0.3,
                        depth: 0.4,
                    },
                },
                Transform::from_translation(spot),
            ));
        }
        LightKind::AlienSpawn => {
            commands.spawn((
                Name::from("Alien Spawn Glow"),
                MapLight,
                point(Color::srgb(0.45, 1.0, 0.3), lumens::ALIEN_SPAWN, 3.6),
                LightAnimation {
                    base: lumens::ALIEN_SPAWN,
                    style: LightStyle::Pulse {
                        speed: 0.8,
                        depth: 0.6,
                    },
                },
                Transform::from_translation(at + Vec3::Y * 0.6),
            ));
        }
        LightKind::Goal => {
            commands.spawn((
                Name::from("Goal Beacon"),
                MapLight,
                point(Color::srgb(1.0, 0.2, 0.15), lumens::GOAL, 3.6),
                LightAnimation {
                    base: lumens::GOAL,
                    style: LightStyle::Pulse {
                        speed: 1.2,
                        depth: 0.7,
                    },
                },
                Transform::from_translation(at + Vec3::Y * 0.7),
            ));
        }
        LightKind::PlayerSpawn => {
            commands.spawn((
                Name::from("Player Spawn Lamp"),
                MapLight,
                point(Color::srgb(0.95, 0.95, 1.0), lumens::PLAYER_SPAWN, 3.2),
                Transform::from_translation(at + Vec3::Y * 1.2),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stylized_lamp_shadow_limits() {
        use crate::retro::LookMode::{WarmSable, WetSable};
        for mode in [
            WetSable,
            crate::retro::LookMode::AnotherWorld2026,
            crate::retro::LookMode::SundayMassacre,
            crate::retro::LookMode::BlackIce,
            crate::retro::LookMode::MidsummerFever,
            crate::retro::LookMode::MeatCircuit,
        ] {
            assert_eq!(lamp_budget(true, Some(mode)), 4);
        }
        assert_eq!(lamp_budget(false, Some(WetSable)), 0);
        assert_eq!(lamp_budget(true, Some(WarmSable)), SHADOW_LAMPS);
        assert_eq!(lamp_budget(true, None), SHADOW_LAMPS);
    }

    #[test]
    fn offscreen_bulb_keeps_shadows_when_its_cone_reaches_the_frame() {
        use bevy::camera::CameraProjection;
        let view = OrthographicProjection {
            area: Rect::new(-1., -1., 1., 1.),
            near: 0.1,
            far: 20.,
            ..OrthographicProjection::default_3d()
        }
        .compute_frustum(&GlobalTransform::IDENTITY);
        let lamp = SpotLight {
            range: 4.,
            outer_angle: 0.5,
            ..default()
        };
        let visible = |x, dir| {
            let at = Transform::from_xyz(x, 0., -5.).looking_to(dir, Vec3::Y);
            super::cone_in_view(&lamp, &GlobalTransform::from(at), &view)
        };
        assert!(visible(2., Vec3::NEG_X));
        assert!(visible(2., Vec3::NEG_Z));
        assert!(!visible(2., Vec3::X));
        assert!(!visible(6., Vec3::NEG_X));
        assert!(visible(0., Vec3::X));
    }

    #[test]
    fn cone_support_includes_the_rim_and_the_apex() {
        let (sin, cos) = 0.95_f32.sin_cos();
        assert_eq!(super::cone_reach(-1., sin, cos), 0.);
        assert_eq!(super::cone_reach(1., sin, cos), 1.);
        assert_eq!(super::cone_reach(0., sin, cos), sin);
        for i in 0..=180 {
            let angle = (i as f32).to_radians();
            let expected = (angle - 0.95).max(0.).cos().max(0.);
            assert!((super::cone_reach(angle.cos(), sin, cos) - expected).abs() < 0.00001);
        }
    }

    #[test]
    fn white_lamps_keep_the_marker_lights() {
        let white = LampStyle::White;
        for kind in [
            LightKind::Lantern,
            LightKind::Floodlight { wall: (1, 0) },
            LightKind::Neon { hue: 120.0 },
        ] {
            assert_eq!(white.restyle(kind), LightKind::StreetLamp);
            assert_eq!(LampStyle::Mixed.restyle(kind), kind);
        }
        for kind in [
            LightKind::AlienSpawn,
            LightKind::Goal,
            LightKind::PlayerSpawn,
        ] {
            assert_eq!(white.restyle(kind), kind);
        }
        assert_eq!(white.step().step(), white);
    }

    #[test]
    fn the_nearest_lamps_get_the_shadows() {
        let lamps = [
            Vec2::new(9.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(5.0, 0.0),
            Vec2::new(2.0, 0.0),
        ];
        assert_eq!(
            shadow_budget(&lamps, Vec2::ZERO, 2),
            vec![false, true, false, true]
        );
    }

    #[test]
    fn a_budget_bigger_than_the_lamps_covers_them_all() {
        let lamps = [Vec2::ZERO, Vec2::X];
        assert_eq!(shadow_budget(&lamps, Vec2::ZERO, 16), vec![true, true]);
        assert!(shadow_budget(&[], Vec2::ZERO, 16).is_empty());
    }

    const FLOOR: u64 = MapFeatures::Floor as u64;
    const WALL: u64 =
        FLOOR | MapFeatures::ImpassableForPlayers as u64 | MapFeatures::ImpassableForEnemies as u64;

    /// A walled yard, `w` x `h` inside, with an alien spawn in one corner.
    fn yard(w: usize, h: usize) -> Vec<Vec<u64>> {
        let mut tiles = vec![vec![WALL; w + 2]; h + 2];
        for row in tiles.iter_mut().take(h + 1).skip(1) {
            for cell in row.iter_mut().take(w + 1).skip(1) {
                *cell = FLOOR;
            }
        }
        tiles[1][1] = FLOOR | MapFeatures::EnemySpawn as u64;
        tiles
    }

    #[test]
    fn features_get_their_own_lights() {
        let plan = plan_lights(&yard(10, 10));
        assert!(
            plan.iter()
                .any(|p| p.kind == LightKind::AlienSpawn && p.tile == (1, 1))
        );
    }

    #[test]
    fn lights_keep_their_distance_and_stand_on_open_floor() {
        let tiles = yard(30, 20);
        let plan = plan_lights(&tiles);
        assert!(
            plan.len() > 6,
            "a big yard gets plenty of lights: {}",
            plan.len()
        );
        for (i, a) in plan.iter().enumerate() {
            assert!(is_open(&tiles, a.tile), "{a:?} is on a wall");
            for b in plan.iter().skip(i + 1) {
                let d = ((a.tile.0 - b.tile.0).pow(2) + (a.tile.1 - b.tile.1).pow(2)) as f32;
                assert!(d >= SPACING * SPACING, "{a:?} and {b:?} too close");
            }
        }
    }

    #[test]
    fn every_kind_shows_up_on_a_big_enough_map() {
        let plan = plan_lights(&yard(30, 20));
        let has = |f: fn(&LightKind) -> bool| plan.iter().any(|p| f(&p.kind));
        assert!(has(|k| matches!(k, LightKind::StreetLamp)));
        assert!(has(|k| matches!(k, LightKind::Lantern)));
        assert!(has(|k| matches!(k, LightKind::Floodlight { .. })));
        assert!(has(|k| matches!(k, LightKind::Neon { .. })));
    }

    #[test]
    fn a_floodlight_hangs_on_a_wall_next_to_its_tile() {
        let tiles = yard(30, 20);
        for p in plan_lights(&tiles) {
            if let LightKind::Floodlight { wall } = p.kind {
                assert!(is_solid_wall(&tiles, wall));
                assert_eq!((wall.0 - p.tile.0).abs() + (wall.1 - p.tile.1).abs(), 1);
            }
        }
    }

    #[test]
    fn the_plan_is_the_same_every_time() {
        let tiles = yard(25, 18);
        assert_eq!(plan_lights(&tiles), plan_lights(&tiles));
    }
}
