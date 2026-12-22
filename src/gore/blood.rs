//! Blood: a particle *spray* at the moment of impact (`crate::fx`, the effects are
//! `assets/fx/blood_*.ron`), plus a persistent *decal* stain dropped on the ground that
//! dirties up the map. Both subscribe to [`DamageDealt`]; the decal is budget-capped
//! via [`GoreBudget`]. Structures don't bleed: a shot that hits one throws sparks
//! (`shoot_weapons`).
//!
//! The textures are generated procedurally at startup, so the decals have no art
//! dependency: a few each of splats, streaks thrown out behind a hit, and pools, which
//! spread. Walls close behind catch some; severed parts leave a trail ([`Bleeding`]).
//!
//! The stains are alpha-*masked*, not blended. Blended, they went into the transparent
//! pass, which sorts by distance only, so a stain sorted after a translucent wall or a
//! faded mesh painted straight over it. Masked, they draw in the opaque pass with a
//! real depth test.

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::image::Image;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::fx::{FxKind, SpawnFx};
use crate::general::damage::Faction;
use crate::general::systems::map_systems::TileDefinitions;
use crate::general::components::{CollisionLayer, Health};
use crate::gore::components::{DECAL_LIFT, DamageDealt, DamageKind, GoreBudget};
use crate::map::ground::GroundHeight;
use crate::physics::prelude::{SpatialQuery, SpatialQueryFilter};

/// What a stain looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stain {
    /// A blob with droplets round it.
    Splat,
    /// Thrown: drops stretched along the quad's -Z.
    Streak,
    /// Run together: round, dark, no droplets.
    Pool,
}

/// How many textures there are of each.
const VARIANTS: usize = 4;

/// Shared, pre-built blood art.
#[derive(Resource)]
pub struct BloodAssets {
    /// Flat quad facing +Y, one world unit across, for ground decals.
    decal_mesh: Handle<Mesh>,
    /// Shared decal materials (alpha-masked), [`VARIANTS`] of each stain: every one of a
    /// kind reuses them, so they batch.
    splats: Vec<Handle<StandardMaterial>>,
    streaks: Vec<Handle<StandardMaterial>>,
    pools: Vec<Handle<StandardMaterial>>,
}

impl BloodAssets {
    fn material(&self, stain: Stain, roll: f32) -> Handle<StandardMaterial> {
        let of = match stain {
            Stain::Splat => &self.splats,
            Stain::Streak => &self.streaks,
            Stain::Pool => &self.pools,
        };
        let pick = (roll * of.len() as f32) as usize;
        of.get(pick).or_else(|| of.first()).cloned().unwrap_or_default()
    }
}

const TEX_SIZE: u32 = 96;

/// Deterministic little PRNG so the texture looks organic without pulling in a dep.
struct Rng(u32);
impl Rng {
    const fn next(&mut self) -> u32 {
        // xorshift32
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    fn f32(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// Paint a stain: an irregular central blob (a few sine lobes on the radius) and its
/// droplets, with a soft alpha edge.
fn make_blood_texture(stain: Stain, seed: u32) -> Image {
    let n = TEX_SIZE as usize;
    let mut data = vec![0u8; n * n * 4];
    let mut rng = Rng(0x000B_100D ^ seed.wrapping_mul(0x9E37_79B9));

    // The droplets: (cx, cy, radius, how much longer than wide) in [0,1] texel space.
    let mut droplets = Vec::new();
    let count = match stain {
        Stain::Splat => 14,
        Stain::Streak => 16,
        Stain::Pool => 0,
    };
    for _ in 0..count {
        let (ang, far) = (rng.f32() * std::f32::consts::TAU, rng.f32());
        droplets.push(if stain == Stain::Streak {
            // Fanning out towards the top of the texture, smaller further out.
            let up = 0.75 - far * 0.7;
            let across = 0.5 + (rng.f32() - 0.5) * (0.12 + far * 0.55);
            (across, up, 0.045 - far * 0.028, 2.0 + far * 3.0)
        } else {
            let dist = 0.24 + far * 0.22;
            let at = Vec2::from_angle(ang) * dist + 0.5;
            (at.x, at.y, 0.05 - far * 0.036 + rng.f32() * 0.012, 1.0)
        });
    }
    // Lobe phases for the irregular main blob.
    let lobe_phase = rng.f32() * std::f32::consts::TAU;
    let (centre, reach, wobble) = match stain {
        Stain::Splat => (Vec2::ZERO, 0.24 + rng.f32() * 0.06, 0.05),
        Stain::Streak => (Vec2::new(0.0, 0.32), 0.1, 0.02),
        Stain::Pool => (Vec2::ZERO, 0.42, 0.025),
    };

    for y in 0..n {
        for x in 0..n {
            let fx = (x as f32 + 0.5) / n as f32 - 0.5;
            let fy = (y as f32 + 0.5) / n as f32 - 0.5;
            let from = Vec2::new(fx, fy) - centre;
            let r = from.length();
            let ang = from.y.atan2(from.x);

            // Irregular boundary: base radius wobbled by a couple of harmonics.
            let edge = reach
                + wobble * (3.0 * ang + lobe_phase).sin()
                + wobble * 0.7 * (7.0 * ang - lobe_phase).sin();
            let mut a = ((edge - r) / 0.06).clamp(0.0, 1.0);

            // Add droplets.
            for &(cx, cy, dr, long) in &droplets {
                let ddx = fx + 0.5 - cx;
                let ddy = (fy + 0.5 - cy) / long;
                let dd = (ddx * ddx + ddy * ddy).sqrt();
                a = a.max(((dr - dd) / 0.03).clamp(0.0, 1.0));
            }

            // Darker toward the middle (pooled), brighter at the thin edges.
            let dark = 0.35 + 0.25 * (r / 0.4).clamp(0.0, 1.0);
            let idx = (y * n + x) * 4;
            if let Some([r_px, g_px, b_px, a_px]) = data.get_mut(idx..idx + 4) {
                *r_px = (0.45 * dark * 255.0) as u8;
                *g_px = (0.02 * 255.0) as u8;
                *b_px = (0.02 * 255.0) as u8;
                *a_px = (a * 255.0) as u8;
            }
        }
    }

    Image::new(
        Extent3d {
            width: TEX_SIZE,
            height: TEX_SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

/// Build the shared blood assets once, when the game starts.
pub fn setup_blood_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let decal_mesh = meshes.add(Mesh::from(Plane3d::new(Vec3::Y, Vec2::splat(0.5))));
    let mut paint = |stain: Stain, shade: f32| -> Vec<Handle<StandardMaterial>> {
        (0..VARIANTS)
            .map(|i| {
                let seed = i as u32 * 3 + stain as u32;
                materials.add(StandardMaterial {
                    base_color: Color::srgb(shade, shade, shade),
                    base_color_texture: Some(images.add(make_blood_texture(stain, seed))),
                    alpha_mode: AlphaMode::Mask(0.5),
                    unlit: true,
                    // Push decals in front of the floor to avoid z-fighting.
                    depth_bias: 1.0,
                    // Seen from either side on a wall.
                    cull_mode: None,
                    ..default()
                })
            })
            .collect()
    };
    let (splats, streaks, pools) = (
        paint(Stain::Splat, 0.95),
        paint(Stain::Streak, 0.95),
        paint(Stain::Pool, 0.72),
    );

    commands.insert_resource(BloodAssets {
        decal_mesh,
        splats,
        streaks,
        pools,
    });
}

/// A number in `[0, 1)` out of a place: the same stain every time a run is replayed.
fn roll(at: Vec3, salt: f32) -> f32 {
    let x = (at.x * 12.9898 + at.z * 78.233 + at.y * 37.719 + salt * 9.17).sin() * 43_758.547;
    x - x.floor()
}

/// A stain spreading to its full size.
#[derive(Component)]
pub struct Spreading {
    to: f32,
    left: f32,
}

const SPREAD_SECS: f32 = 3.5;

/// Lays stains, within the budget.
#[derive(SystemParam)]
pub struct Stains<'w, 's> {
    commands: Commands<'w, 's>,
    budget: ResMut<'w, GoreBudget>,
    blood: Option<Res<'w, BloodAssets>>,
    tile_defs: Res<'w, TileDefinitions>,
    ground: Res<'w, GroundHeight>,
}

impl Stains<'_, '_> {
    /// The ground's height under `at`.
    pub fn floor(&self, at: Vec3) -> f32 {
        self.tile_defs.floor_level + self.ground.height(at.x, at.z)
    }

    fn lay(&mut self, stain: Stain, transform: Transform, seed: f32) -> Option<Entity> {
        let blood = self.blood.as_ref()?;
        let decal = self
            .commands
            .spawn((
                Name::new("Blood"),
                Mesh3d(blood.decal_mesh.clone()),
                MeshMaterial3d(blood.material(stain, seed)),
                NotShadowCaster,
                transform,
            ))
            .id();
        if let Some(evicted) = self.budget.push_decal(decal) {
            self.commands.entity(evicted).try_despawn();
        }
        Some(decal)
    }

    /// On the ground under `at`, `size` across, pointing along `dir` or any way.
    pub fn on_ground(&mut self, stain: Stain, at: Vec3, size: f32, dir: Option<Vec3>) {
        let turn = dir.map_or_else(
            || roll(at, 1.0) * std::f32::consts::TAU,
            // The streak's drops fly to the texture's top, the quad's -Z.
            |d| (-d.x).atan2(-d.z),
        );
        // Masked stains write depth, so two at the same height z-fight where they
        // overlap; stagger them by a hair.
        let lift = DECAL_LIFT + roll(at, 2.0) * 0.006;
        let to = at.with_y(self.floor(at) + lift);
        let transform = Transform::from_translation(to)
            .with_rotation(self.ground.lie(at.x, at.z) * Quat::from_rotation_y(turn));
        let first = if stain == Stain::Pool { 0.15 } else { 1.0 };
        let decal = self.lay(
            stain,
            transform.with_scale(Vec3::splat(size * first)),
            roll(at, 3.0),
        );
        if let Some(decal) = decal
            && stain == Stain::Pool
        {
            self.commands.entity(decal).insert(Spreading {
                to: size,
                left: SPREAD_SECS,
            });
        }
    }

    /// Splashed on a wall at `at`, facing `normal`.
    pub fn on_wall(&mut self, at: Vec3, normal: Vec3, size: f32) {
        let turn = Quat::from_axis_angle(normal, roll(at, 1.0) * std::f32::consts::TAU);
        let transform = Transform::from_translation(at + normal * (0.01 + roll(at, 2.0) * 0.006))
            .with_rotation(turn * Quat::from_rotation_arc(Vec3::Y, normal))
            .with_scale(Vec3::splat(size));
        self.lay(Stain::Splat, transform, roll(at, 3.0));
    }
}

/// Pools spread quickly at first, then slower.
pub fn spread_pools(
    time: Res<Time>,
    mut commands: Commands,
    mut pools: Query<(Entity, &mut Spreading, &mut Transform)>,
) {
    for (entity, mut pool, mut transform) in &mut pools {
        pool.left -= time.delta_secs();
        let done = (1.0 - pool.left / SPREAD_SECS).clamp(0.0, 1.0);
        transform.scale = Vec3::splat(pool.to * (0.15 + 0.85 * done.sqrt()));
        if pool.left <= 0.0 {
            commands.entity(entity).remove::<Spreading>();
        }
    }
}

/// A severed part (or a gib) leaving blood where it goes: drips along the way, and a pool
/// where it comes to rest. `spurts` more jets come out of the stump first.
#[derive(Component)]
pub struct Bleeding {
    pub left: f32,
    pub spurts: u32,
    pub pool: f32,
    last: Vec3,
    still: f32,
    next_spurt: f32,
}

impl Bleeding {
    pub const fn new(secs: f32, spurts: u32, pool: f32) -> Self {
        Self {
            left: secs,
            spurts,
            pool,
            last: Vec3::INFINITY,
            still: 0.0,
            next_spurt: 0.12,
        }
    }
}

/// Metres between two drips of a trail.
const DRIP_EVERY: f32 = 0.22;

pub fn bleed(
    time: Res<Time>,
    mut commands: Commands,
    mut stains: Stains,
    mut parts: Query<(Entity, &mut Bleeding, &Transform)>,
    mut fx: MessageWriter<SpawnFx>,
) {
    let dt = time.delta_secs();
    for (entity, mut part, transform) in &mut parts {
        let at = transform.translation;
        part.left -= dt;
        part.next_spurt -= dt;
        if part.spurts > 0 && part.next_spurt <= 0.0 {
            part.spurts = part.spurts.saturating_sub(1);
            part.next_spurt = 0.2;
            let along = transform.rotation * Vec3::Y + Vec3::Y * 0.8;
            fx.write(SpawnFx::at(FxKind::BloodHit, at).along(along));
        }
        let moved = at.distance(part.last);
        // Barely moving for a moment, on the ground: it has come to rest.
        if moved < 0.4 * dt.max(0.001) * 4.0 {
            part.still += dt;
        } else if moved.is_finite() {
            part.still = 0.0;
        }
        let low = at.y - stains.floor(at) < 0.7;
        if low && moved >= DRIP_EVERY {
            let way = if moved.is_finite() { at - part.last } else { Vec3::ZERO };
            let size = 0.1 + roll(at, 4.0) * 0.16;
            stains.on_ground(Stain::Splat, at, size, (way != Vec3::ZERO).then_some(way));
            part.last = at;
        }
        if part.left <= 0.0 || (part.still > 0.4 && low) {
            if low && part.pool > 0.0 {
                stains.on_ground(Stain::Pool, at, part.pool, None);
            }
            commands.entity(entity).remove::<Bleeding>();
        }
    }
}

/// How far behind a hit monster a wall still catches the blood.
const WALL_REACH: f32 = 2.2;

/// Spawn blood on every non-fire hit: a particle spray at the impact, a lasting stain on
/// the ground below it, streaks behind it, and a splash on a wall close behind.
pub fn spawn_blood_on_damage(
    mut damage: MessageReader<DamageDealt>,
    mut stains: Stains,
    spatial: SpatialQuery,
    mut fx: MessageWriter<SpawnFx>,
    factions: Query<&Faction>,
) {
    let walls = SpatialQueryFilter::from_mask([CollisionLayer::ImpassableAll]);
    for hit in damage.read() {
        // Fire scorches rather than bleeds — leave that to the fire feature.
        if hit.kind == DamageKind::Fire {
            continue;
        }
        if factions.get(hit.target) == Ok(&Faction::Structure) {
            continue;
        }
        // Bigger hits bleed more; a killing blow really lets go.
        let mut mag = ((hit.amount as f32) / 10.0).clamp(0.5, 3.0);
        if hit.lethal {
            mag *= 1.8;
        }

        // ── Impact spray: the effect emits along its +Y, so turn that to the spray
        //    direction, tipped upwards so the droplets arc before they land. ───────
        let spray = hit.normal.normalize_or(Vec3::Y) + Vec3::Y * 0.6;
        let kind = if hit.lethal {
            FxKind::BloodKill
        } else {
            FxKind::BloodHit
        };
        fx.write(SpawnFx::at(kind, hit.position).along(spray));

        // ── Ground stain, directly under the hit. Tiles are one unit wide: a normal hit
        //    leaves a stain under half a tile, a killing blow about a tile. ──────────
        let jitter = roll(hit.position, 0.0);
        let size = (0.25 + mag * 0.15) * (0.8 + 0.4 * jitter);
        stains.on_ground(Stain::Splat, hit.position, size, None);

        // ── Out of the far side, away from the shooter: streaks, and the wall. ─────
        let Ok(through) = Dir3::new((-hit.normal).with_y(0.0)) else {
            continue;
        };
        let wall = spatial.cast_ray(hit.position, through, WALL_REACH, true, &walls);
        if let Some(wall) = wall {
            let at = hit.position + *through * wall.distance;
            stains.on_wall(at, wall.normal, size * 0.9);
        }
        let room = wall.map_or(WALL_REACH, |w| w.distance);
        let streaks = if hit.lethal { 3 } else { 1 };
        for i in 0..streaks {
            let salt = 5.0 + i as f32;
            let away = Quat::from_rotation_y((roll(hit.position, salt) - 0.5) * 1.1) * *through;
            let far = 0.3 + mag * 0.12 + roll(hit.position, salt + 0.5) * 0.4;
            if far < room {
                let long = (0.3 + mag * 0.13) * (0.7 + 0.6 * roll(hit.position, salt + 0.7));
                stains.on_ground(Stain::Streak, hit.position + away * far, long, Some(away));
            }
        }
    }
}

/// A big kill stops the world for a blink.
#[derive(Resource, Default)]
pub struct HitStop {
    left: f32,
    /// Seconds before the next one may.
    rest: f32,
}

const STOP_SECS: f32 = 0.07;
const STOP_REST: f32 = 1.2;
const STOP_SPEED: f32 = 0.05;
/// A monster with this much health, or this many killed at once, is a big kill.
const BIG_HEALTH: i32 = 300;
const BIG_COUNT: usize = 4;

/// Runs between the damage and the despawn: the dead can still be asked how big they were.
pub fn hit_stop(
    real: Res<Time<Real>>,
    mut time: ResMut<Time<Virtual>>,
    mut stop: ResMut<HitStop>,
    mut damage: MessageReader<DamageDealt>,
    healths: Query<&Health>,
) {
    let dt = real.delta_secs();
    let died: Vec<Entity> = damage
        .read()
        .filter(|hit| hit.lethal)
        .map(|hit| hit.target)
        .collect();
    let big = died.len() >= BIG_COUNT
        || died
            .iter()
            .any(|&e| healths.get(e).is_ok_and(|h| h.max_health >= BIG_HEALTH));
    stop.rest -= dt;
    if big && stop.rest <= 0.0 {
        stop.left = STOP_SECS;
        stop.rest = STOP_REST;
        time.set_relative_speed(STOP_SPEED);
    } else if stop.left > 0.0 {
        stop.left -= dt;
        if stop.left <= 0.0 {
            time.set_relative_speed(1.0);
        }
    }
}

/// Never leave a level in slow motion.
pub fn end_hit_stop(mut time: ResMut<Time<Virtual>>, mut stop: ResMut<HitStop>) {
    time.set_relative_speed(1.0);
    *stop = HitStop::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covered(image: &Image) -> f32 {
        let data = image.data.as_ref().expect("painted");
        let solid = data.chunks(4).filter(|p| p[3] > 127).count();
        solid as f32 / (TEX_SIZE * TEX_SIZE) as f32
    }

    #[test]
    fn stains_differ_and_stay_inside_their_quad() {
        for stain in [Stain::Splat, Stain::Streak, Stain::Pool] {
            let images: Vec<Image> = (0..4).map(|i| make_blood_texture(stain, i)).collect();
            assert!(images.windows(2).all(|w| w[0].data != w[1].data), "{stain:?}");
            for image in &images {
                let c = covered(image);
                assert!((0.03..0.8).contains(&c), "{stain:?} covers {c}");
                let data = image.data.as_ref().expect("painted");
                let row = TEX_SIZE as usize * 4;
                assert!(data[..row].chunks(4).all(|p| p[3] < 128), "{stain:?} is cut off");
            }
        }
    }

    #[test]
    fn rolls_are_in_range_and_repeat() {
        for i in 0..100 {
            let at = Vec3::new(i as f32 * 0.37, 0.2, 5.0);
            assert!((0.0..1.0).contains(&roll(at, 1.0)));
            assert_eq!(roll(at, 1.0), roll(at, 1.0));
        }
    }
}
