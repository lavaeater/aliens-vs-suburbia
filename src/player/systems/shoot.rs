//! Firing equipped guns. Hitscan: on the fire input, cast a ray from the weapon's
//! `muzzle` hardpoint along the player's auto-aim and request [`ApplyDamage`] on whatever
//! it hits — the damage pipeline decides whether it lands and tells the gore layer.
//! Tracers are cheap [`Ephemeral`] visuals; the muzzle flash is reported as a
//! [`MuzzleFlash`] message and drawn by `muzzle_flash.rs`.
//!
//! Guns replace throwing while equipped — `throwing` is gated `Without<EquippedWeapon>`
//! and this system requires it, so the same fire button does one or the other.

use crate::physics::prelude::{Position, SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

use crate::alien::components::general::Alien;
use crate::alien::traits::Lunging;
use crate::animation::animation_plugin::{AnimationEvent, AnimationEventType, AnimationKey};
use crate::assets::asset_definition::{AmmoKind, Hardpoint, WeaponProps};
use crate::control::components::{CharacterControl, ControlCommand};
use crate::fx::{FxKind, SpawnFx};
use crate::game_state::score_keeper::GameTrackingEvent;
use crate::general::components::{CollisionLayer, Health};
use crate::general::damage::{ApplyDamage, Faction};
use crate::general::projectiles::{self, ProjectileProps};
use crate::gore::components::{DamageKind, Ephemeral};
use crate::gore::sfx::GunSound;
use crate::map::ground::GroundHeight;
use crate::player::ammo::AmmoPouch;
use crate::player::components::{AutoAim, Player, PlayerDead};
use crate::player::systems::aim_level::AimLevel;
use crate::player::systems::equip::EquippedWeapon;
use crate::player::systems::flamethrower::{FlameBurst, FlameProps};
use crate::player::systems::muzzle_flash::MuzzleFlash;
use crate::status::Afflict;

/// Runtime combat state of an equipped weapon, resolved from its `WeaponProps` at
/// equip time and carried on the weapon entity.
#[derive(Component)]
pub struct Weapon {
    /// Where bullets leave from (weapon-local frame). `None` falls back to the player.
    pub muzzle: Option<Hardpoint>,
    pub damage: i32,
    /// Seconds between shots (derived from fire rate).
    pub shot_interval: f32,
    /// Counts down to the next allowed shot.
    pub cooldown: f32,
    pub range: f32,
    pub spread_deg: f32,
    pub pellets: u32,
    pub auto: bool,
    /// Current recoil kick in radians; applied and decayed by `keep_weapons_snapped`.
    pub recoil: f32,
    /// Whether the fire input was held last frame (for semi-auto edge detection).
    pub was_firing: bool,
    /// Pool this gun draws from. `Infinite` skips all magazine bookkeeping.
    pub ammo: AmmoKind,
    pub magazine: u32,
    pub rounds_in_mag: u32,
    pub reload_secs: f32,
    /// Counting down while a reload is in progress.
    pub reloading: Option<Timer>,
    /// Set for launcher-type guns; `None` = hitscan.
    pub projectile: Option<ProjectileProps>,
    /// Set for flamethrowers: shots are `FlameBurst`s.
    pub flame: Option<FlameProps>,
    /// What a hit does besides its damage.
    pub on_hit: OnHit,
    /// `WeaponProps::sound`.
    pub sound: Option<String>,
}

/// The extras of a hitscan gun's shots (see the same fields of `WeaponProps`).
#[derive(Clone, Copy, Debug, Default)]
pub struct OnHit {
    pub knockback: f32,
    pub pierce: u32,
    pub chain: u32,
    pub ignite: Option<(f32, f32)>,
    pub tracer: Option<(f32, f32, f32)>,
}

/// How far lightning jumps from one monster to the next, in metres.
const CHAIN_REACH: f32 = 4.0;
/// What each jump leaves of the damage.
const CHAIN_KEEPS: f32 = 0.7;

/// The monsters lightning jumps to from the one hit at `from`: each time the nearest one
/// not yet struck.
fn chain(from: Vec3, others: &[(Entity, Vec3)], jumps: u32) -> Vec<(Entity, Vec3)> {
    let mut left = others.to_vec();
    let mut at = from;
    let mut struck = Vec::new();
    for _ in 0..jumps {
        let next = left
            .iter()
            .enumerate()
            .map(|(i, (_, p))| (i, p.distance(at)))
            .filter(|&(_, away)| away <= CHAIN_REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((i, _)) = next else { break };
        let target = left.swap_remove(i);
        at = target.1;
        struck.push(target);
    }
    struck
}

/// The speed a shot throws a monster back at: bigger ones barely budge.
fn knock_speed(knockback: f32, max_health: i32) -> f32 {
    knockback * (100.0 / max_health.max(1) as f32).clamp(0.15, 1.5)
}

impl Weapon {
    pub fn from_props(props: &WeaponProps, muzzle: Option<Hardpoint>) -> Self {
        let shot_interval = if props.fire_rate_per_minute > 0.0 {
            60.0 / props.fire_rate_per_minute
        } else {
            0.5
        };
        let magazine = if props.ammo == AmmoKind::Infinite {
            0
        } else {
            props.magazine.max(1)
        };
        Self {
            muzzle,
            damage: props.damage,
            shot_interval,
            cooldown: 0.0,
            range: props.range,
            spread_deg: props.spread_deg,
            pellets: props.pellets.max(1),
            auto: props.auto,
            recoil: 0.0,
            was_firing: false,
            ammo: props.ammo,
            magazine,
            rounds_in_mag: magazine,
            reload_secs: props.reload_secs.max(0.05),
            reloading: None,
            projectile: props.projectile.clone(),
            flame: props.flame,
            on_hit: OnHit {
                knockback: props.knockback,
                pierce: props.pierce,
                chain: props.chain,
                ignite: props.ignite,
                tracer: props.tracer,
            },
            sound: props.sound.clone(),
        }
    }

    pub fn uses_ammo(&self) -> bool {
        self.ammo != AmmoKind::Infinite
    }

    /// Whether the trigger can be pulled right now (loaded and not mid-reload).
    pub fn can_fire(&self) -> bool {
        self.reloading.is_none() && (!self.uses_ammo() || self.rounds_in_mag > 0)
    }

    /// Begin a reload if there is something to reload with. Returns whether one started.
    pub fn start_reload(&mut self, pouch_rounds: u32) -> bool {
        if !self.uses_ammo()
            || self.reloading.is_some()
            || self.rounds_in_mag >= self.magazine
            || pouch_rounds == 0
        {
            return false;
        }
        self.reloading = Some(Timer::from_seconds(self.reload_secs, TimerMode::Once));
        true
    }

    /// Rounds needed to top the magazine up.
    pub const fn missing(&self) -> u32 {
        self.magazine.saturating_sub(self.rounds_in_mag)
    }
}

/// Asks a player's held weapon to reload. Written by the R key / gamepad binding and by
/// `shoot_weapons` on a dry trigger pull.
#[derive(Message, Clone, Copy, Debug)]
pub struct ReloadRequest(pub Entity);

/// Starts reloads on request and finishes the ones in progress, moving rounds from the
/// player's [`AmmoPouch`] into the magazine.
#[allow(clippy::type_complexity)]
pub fn tick_reloads(
    time: Res<Time>,
    mut requests: MessageReader<ReloadRequest>,
    mut players: Query<
        (Entity, &EquippedWeapon, &mut AmmoPouch),
        (With<Player>, Without<PlayerDead>),
    >,
    mut weapons: Query<&mut Weapon>,
    mut anim_ew: MessageWriter<AnimationEvent>,
) {
    for ReloadRequest(player) in requests.read() {
        let Ok((_, equipped, pouch)) = players.get_mut(*player) else {
            continue;
        };
        let Ok(mut weapon) = weapons.get_mut(equipped.0) else {
            continue;
        };
        let available = pouch.rounds(weapon.ammo);
        if weapon.start_reload(available) {
            anim_ew.write(AnimationEvent(
                AnimationEventType::GotoAnimState,
                *player,
                AnimationKey::Reload,
            ));
        }
    }

    for (player, equipped, mut pouch) in players.iter_mut() {
        let Ok(mut weapon) = weapons.get_mut(equipped.0) else {
            continue;
        };
        let Some(timer) = weapon.reloading.as_mut() else {
            continue;
        };
        timer.tick(time.delta());
        if !timer.is_finished() {
            continue;
        }
        weapon.reloading = None;
        let wanted = weapon.missing();
        let got = pouch.take(weapon.ammo, wanted);
        weapon.rounds_in_mag += got;
        anim_ew.write(AnimationEvent(
            AnimationEventType::LeaveAnimState,
            player,
            AnimationKey::Reload,
        ));
    }
}

/// Tiny xorshift RNG for shot spread — deterministic per call, no dep.
struct Rng(u32);
impl Rng {
    fn next(&mut self) -> u32 {
        let mut x = self.0.max(1);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    /// In [-1, 1].
    fn signed(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    }
}

/// Raise the gun while firing it: holding fire with a gun equipped holds the
/// `IdleShoot` intent, which `CharacterState` turns into `IdleShoot` or `WalkShoot`.
///
/// Tracked per player here rather than off `Weapon::was_firing`, which a weapon
/// switch resets mid-burst and which no system sees while the new gun is pending.
#[allow(clippy::type_complexity)]
pub fn aim_animation(
    players: Query<
        (Entity, &CharacterControl, Has<EquippedWeapon>),
        (With<Player>, Without<PlayerDead>),
    >,
    mut aiming: Local<bevy::platform::collections::HashSet<Entity>>,
    mut anim_mw: MessageWriter<AnimationEvent>,
) {
    for (player, control, armed) in &players {
        let firing = armed && control.triggers.contains(&ControlCommand::Throw);
        let event = match (firing, aiming.contains(&player)) {
            (true, false) => {
                aiming.insert(player);
                AnimationEventType::GotoAnimState
            }
            (false, true) => {
                aiming.remove(&player);
                AnimationEventType::LeaveAnimState
            }
            _ => continue,
        };
        anim_mw.write(AnimationEvent(event, player, AnimationKey::IdleShoot));
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn shoot_weapons(
    time: Res<Time>,
    spatial: SpatialQuery,
    mut commands: Commands,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    players: Query<
        (
            Entity,
            &AutoAim,
            &AimLevel,
            &CharacterControl,
            &EquippedWeapon,
            &Position,
        ),
        (With<Player>, Without<PlayerDead>),
    >,
    mut weapons: Query<(&mut Weapon, &GlobalTransform)>,
    mut game_mw: MessageWriter<GameTrackingEvent>,
    mut damage_mw: MessageWriter<ApplyDamage>,
    mut reload_mw: MessageWriter<ReloadRequest>,
    mut flash_mw: MessageWriter<MuzzleFlash>,
    mut fx_mw: MessageWriter<SpawnFx>,
    (mut flame_mw, mut afflict_mw, mut sound_mw): (
        MessageWriter<FlameBurst>,
        MessageWriter<Afflict>,
        MessageWriter<GunSound>,
    ),
    factions: Query<(Entity, &Faction, &GlobalTransform, Option<&Health>)>,
    movers: Query<(), (With<Alien>, With<crate::control::components::CharacterControl>)>,
    mut rng_seed: Local<u32>,
    ground: Res<GroundHeight>,
) {
    let dt = time.delta_secs();

    // Only aliens and world geometry stop bullets — never the shooter.
    let everything =
        SpatialQueryFilter::from_mask([CollisionLayer::Alien, CollisionLayer::ImpassableAll]);

    for (player, aim, level, control, equipped, player_pos) in players.iter() {
        let Ok((mut weapon, weapon_gt)) = weapons.get_mut(equipped.0) else {
            continue;
        };

        if weapon.cooldown > 0.0 {
            weapon.cooldown -= dt;
        }

        let firing = control.triggers.contains(&ControlCommand::Throw);
        // Semi-auto needs a fresh press; full-auto fires while held.
        let trigger = firing && (weapon.auto || !weapon.was_firing);
        weapon.was_firing = firing;

        if !trigger || weapon.cooldown > 0.0 {
            continue;
        }
        if !weapon.can_fire() {
            // Dry trigger pull on an empty magazine starts the reload for you.
            if weapon.reloading.is_none() {
                reload_mw.write(ReloadRequest(player));
            }
            continue;
        }
        weapon.cooldown = weapon.shot_interval;
        weapon.recoil = 0.28;
        if weapon.uses_ammo() {
            weapon.rounds_in_mag -= 1;
        }
        sound_mw.write(GunSound(weapon.sound.clone()));

        let origin = muzzle_origin(weapon.muzzle.as_ref(), Some(weapon_gt), player_pos.0, aim.0);
        let aim_dir = aim.0.normalize_or(Vec3::X);
        // Where the barrel points: over the ground ahead, or at a monster's centre.
        let barrel_dir = level.dir_from(origin, aim_dir);

        // A flamethrower burns rather than shoots: no flash, no ray, a gentle shove.
        if let Some(flame) = weapon.flame {
            weapon.recoil = 0.04;
            flame_mw.write(FlameBurst {
                source: player,
                weapon: equipped.0,
                muzzle: weapon.muzzle.as_ref().map(|m| Vec3::from(m.translation)),
                origin,
                dir: barrel_dir,
                damage: weapon.damage,
                props: flame,
            });
            game_mw.write(GameTrackingEvent::ShotFired(player));
            continue;
        }
        flash_mw.write(MuzzleFlash {
            weapon: weapon
                .muzzle
                .as_ref()
                .map(|m| (equipped.0, Vec3::from(m.translation))),
            at: origin,
            dir: barrel_dir,
        });

        game_mw.write(GameTrackingEvent::ShotFired(player));

        // Launcher-type guns fire a physics projectile instead of a ray.
        if let Some(props) = &weapon.projectile {
            projectiles::launch(
                &mut commands,
                &mut meshes,
                &mut materials,
                player,
                origin,
                barrel_dir * props.speed,
                props,
            );
            continue;
        }

        *rng_seed = rng_seed.wrapping_add(0x9E37_79B9);
        let mut rng = Rng(*rng_seed ^ player.to_bits() as u32);

        for _ in 0..weapon.pellets {
            // Perturb the aim inside the spread cone.
            let spread = weapon.spread_deg.to_radians();
            let jitter = Vec3::new(rng.signed(), rng.signed() * 0.4, rng.signed()) * spread;
            let dir = (aim_dir + jitter).normalize_or(aim_dir);
            let Ok(dir3) = Dir3::new(dir) else { continue };

            // The hit test is a level ray; tall colliders make it meet across slopes. It goes
            // on through `pierce` monsters, each struck once.
            let on_hit = weapon.on_hit;
            let mut filter = everything.clone();
            let mut end = ground.carried(origin, origin + dir * weapon.range);
            for through in 0..=on_hit.pierce {
                let Some(hit) = spatial.cast_ray(origin, dir3, weapon.range, true, &filter) else {
                    break;
                };
                let target = factions.get(hit.entity).ok();
                let mut point = ground.carried(origin, origin + dir * hit.distance);
                let monster = match target {
                    Some((entity, Faction::Alien, transform, health)) => {
                        // A monster is hit where it is, at its centre's height, not at the
                        // level ray's: the barrel was aimed there.
                        point.y = transform.translation().y;
                        Some((entity, health.map_or(100, |h| h.max_health)))
                    }
                    _ => None,
                };
                // Whatever it is — alien, wall, tower — `apply_damage` decides if it hurts.
                damage_mw.write(
                    ApplyDamage::at(hit.entity, weapon.damage, DamageKind::Ballistic, point)
                        .from(player)
                        .along(-dir),
                );
                // Flesh bleeds (`gore::blood`); anything else throws sparks, kicked
                // out halfway between the surface normal and the ricochet.
                let flesh = matches!(target, Some((_, Faction::Alien | Faction::Player, ..)));
                if !flesh {
                    fx_mw.write(
                        SpawnFx::at(FxKind::ImpactSparks, point)
                            .along(ricochet(dir, hit.normal) + hit.normal),
                    );
                }
                let Some((struck, max_health)) = monster else {
                    end = point;
                    break;
                };
                if let Some((dps, secs)) = on_hit.ignite {
                    afflict_mw.write(Afflict::burning(struck, dps, secs).from(Some(player)));
                }
                if on_hit.knockback > 0.0 {
                    // Not a spawner: it stands.
                    if movers.contains(struck) {
                        let away = dir.xz().normalize_or_zero();
                        commands.entity(struck).try_insert(Lunging::knocked(
                            away * knock_speed(on_hit.knockback, max_health),
                        ));
                    }
                }
                if on_hit.chain > 0 {
                    let others: Vec<(Entity, Vec3)> = factions
                        .iter()
                        .filter(|(e, faction, ..)| **faction == Faction::Alien && *e != struck)
                        .map(|(e, _, at, _)| (e, at.translation()))
                        .collect();
                    let mut from = point;
                    let mut damage = weapon.damage as f32;
                    for (next, at) in chain(point, &others, on_hit.chain) {
                        damage *= CHAIN_KEEPS;
                        damage_mw.write(
                            ApplyDamage::at(next, damage as i32, DamageKind::Ballistic, at)
                                .from(player)
                                .along(from - at),
                        );
                        spawn_tracer(
                            &mut commands,
                            &mut meshes,
                            &mut materials,
                            on_hit.tracer,
                            from,
                            at,
                        );
                        from = at;
                    }
                }
                if through == on_hit.pierce {
                    end = point;
                }
                filter.excluded_entities.insert(struck);
            }

            spawn_tracer(
                &mut commands,
                &mut meshes,
                &mut materials,
                on_hit.tracer,
                origin,
                end,
            );
        }
    }
}

/// Where a gun's shots leave from: its `muzzle` hardpoint, or just in front of the player
/// along `aim` without one.
pub fn muzzle_origin(
    muzzle: Option<&Hardpoint>,
    weapon: Option<&GlobalTransform>,
    player: Vec3,
    aim: Vec3,
) -> Vec3 {
    match (muzzle, weapon) {
        (Some(m), Some(weapon)) => weapon.transform_point(Vec3::from(m.translation)),
        _ => player + Vec3::Y * 0.35 + aim * 0.3,
    }
}

/// `dir` bounced off a surface with normal `normal`.
fn ricochet(dir: Vec3, normal: Vec3) -> Vec3 {
    dir - 2.0 * dir.dot(normal) * normal
}

/// A brief thin bright streak from muzzle to impact.
fn spawn_tracer(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    colour: Option<(f32, f32, f32)>,
    from: Vec3,
    to: Vec3,
) {
    let delta = to - from;
    let len = delta.length();
    if len < 0.01 {
        return;
    }
    let mid = from + delta * 0.5;
    let mat = materials.add(StandardMaterial {
        base_color: colour.map_or(Color::srgb(1.0, 0.9, 0.5), |(r, g, b)| {
            Color::linear_rgb(r, g, b)
        }),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Mesh::from(Cuboid::new(1.0, 1.0, 1.0)))),
        MeshMaterial3d(mat),
        Transform::from_translation(mid)
            .looking_to(delta / len, Vec3::Y)
            .with_scale(Vec3::new(0.02, 0.02, len)),
        Ephemeral::new(0.05),
    ));
}

#[cfg(test)]
mod tests {
    use super::{Weapon, chain, knock_speed, ricochet};
    use bevy::prelude::{Entity, Vec3};

    #[test]
    fn lightning_jumps_to_the_nearest_each_time_and_not_across_a_gap() {
        let at = |i: u32, x: f32| (Entity::from_raw_u32(i).unwrap(), Vec3::X * x);
        let others = [at(1, 6.0), at(2, 3.0), at(3, 20.0), at(4, -3.5)];
        let order: Vec<f32> = chain(Vec3::ZERO, &others, 5).iter().map(|s| s.1.x).collect();
        assert_eq!(order, [3.0, 6.0], "then nothing within reach");
        assert_eq!(chain(Vec3::ZERO, &others, 1).len(), 1);
    }

    #[test]
    fn a_big_monster_is_knocked_back_less() {
        assert!(knock_speed(6.0, 60) > knock_speed(6.0, 400) * 3.0);
        assert_eq!(knock_speed(0.0, 60), 0.0);
    }

    #[test]
    fn a_ricochet_mirrors_off_the_surface() {
        let bounced = ricochet(Vec3::new(1.0, 0.0, -1.0), Vec3::Z);
        assert!(bounced.distance(Vec3::new(1.0, 0.0, 1.0)) < 1e-6);
    }
    use crate::assets::asset_definition::WeaponProps;

    #[test]
    fn shot_interval_is_derived_from_fire_rate() {
        let props = WeaponProps {
            fire_rate_per_minute: 300.0,
            ..Default::default()
        }; // 5 shots/sec
        let w = Weapon::from_props(&props, None);
        assert!(
            (w.shot_interval - 0.2).abs() < 1e-6,
            "300 rpm -> 0.2s between shots"
        );
    }

    #[test]
    fn zero_fire_rate_falls_back_to_a_sane_interval() {
        let props = WeaponProps {
            fire_rate_per_minute: 0.0,
            ..Default::default()
        };
        let w = Weapon::from_props(&props, None);
        assert!(
            w.shot_interval > 0.0,
            "must not divide by zero into an infinite fire rate"
        );
    }

    #[test]
    fn pellets_are_clamped_to_at_least_one() {
        let props = WeaponProps {
            pellets: 0,
            ..Default::default()
        };
        let w = Weapon::from_props(&props, None);
        assert_eq!(
            w.pellets, 1,
            "a weapon with 0 pellets would never hit anything"
        );
    }
}
