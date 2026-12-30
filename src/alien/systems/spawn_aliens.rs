use crate::alien::components::general::{Alien, AlienCounter};
use crate::facts::EnemyKind;
use crate::game_state::score_keeper::GameTrackingEvent;
use crate::general::components::map_components::{AlienSpawnPoint, CoolDown};
use crate::general::damage::Faction;
use crate::general::events::map_events::SpawnAlien;
use crate::loot::LootDrop;

use crate::alien::enemy_defs::{DEFAULT_ENEMY_DEF, EnemyDef, EnemyDefCache, LoadedEnemyDef, RangedAttack};
use crate::alien::wave_manager::WaveManager;
use crate::animation::animation_plugin::{AnimationKey, CurrentAnimationKey};
use crate::control::components::CharacterControl;
use crate::general::components::{Health, TouchDamage};
use crate::general::damage::DamageResistances;
use crate::general::explosion::ExplodesOnDeath;
use crate::physics::prelude::Collider;
use crate::physics::prelude::Position;
use crate::player::systems::spawn_players::FixSceneTransform;
use bevy::math::{Quat, Vec3};
use bevy::prelude::{
    AssetServer, Commands, Entity, MessageReader, MessageWriter, Name, Query, Res, ResMut, Time,
    Transform, error,
};
use bevy::world_serialization::WorldAssetRoot;

pub fn alien_spawner_system(
    time_res: Res<Time>,
    mut spawn_alien_mw: MessageWriter<SpawnAlien>,
    mut alien_spawn_point_query: Query<(&Position, &mut AlienSpawnPoint)>,
    wave_manager: Option<Res<crate::alien::wave_manager::WaveManager>>,
) {
    // Don't spawn between waves or before the first wave starts.
    let mut enemy_def = None;
    if let Some(wm) = wave_manager {
        if !wm.spawning {
            return;
        }
        let wave = wm.waves.get(wm.current_wave);
        let wave_limit = wave.map_or(0, |w| w.alien_count);
        if wm.spawned_this_wave >= wave_limit {
            return;
        }
        enemy_def = wave.and_then(super::super::wave_manager::WaveDef::enemy_def);
    }

    for (position, mut alien_spawn_point) in alien_spawn_point_query.iter_mut() {
        if alien_spawn_point.cool_down(time_res.delta_secs()) {
            spawn_alien_mw.write(SpawnAlien {
                enemy_def: enemy_def.clone(),
                position: position.0,
                hunts: false,
                for_wave: true,
            });
        }
    }
}

/// Build an alien from an Enemy def. The `Alien` required-components bundle supplies the
/// AI, physics and collision layers; the def overrides model, scale, health, speed,
/// touch damage, loot, resistances, attack and death behaviour.
fn spawn_from_def(
    commands: &mut Commands,
    path: &str,
    loaded: &LoadedEnemyDef,
    position: Vec3,
) -> Entity {
    let props = &loaded.props;
    let mut ec = commands.spawn((
        Alien,
        Faction::Alien,
        EnemyDef,
        Name::new(format!(
            "Enemy {}",
            std::path::Path::new(path)
                .file_stem()
                .map_or_default(|s| s.to_string_lossy())
        )),
        EnemyKind::of_def(path),
        Transform::from_translation(position),
        WorldAssetRoot(loaded.scene.clone()),
        // Unit root, the model scaled by its def: feet on the bottom of the collider (0.25
        // down), and turned round, as the models face +Z and bodies walk along -Z.
        FixSceneTransform::new(
            Vec3::new(0.0, -0.25, 0.0),
            Quat::from_rotation_y(std::f32::consts::PI),
            Vec3::splat(loaded.def.scale),
        ),
        Collider::cuboid(0.5, 0.5, 0.45),
        CharacterControl::new(props.speed, 3.0, 1.0),
        Health::full(props.health as i32),
        TouchDamage {
            dps: props.touch_dps,
        },
        CurrentAnimationKey::new(path.to_string(), AnimationKey::Walk),
    ));
    if let Some(table) = &props.loot_table {
        ec.insert(LootDrop(table.clone()));
    }
    if !props.resistances.is_empty() {
        ec.insert(DamageResistances(props.resistances.clone()));
    }
    if !props.reactions.is_empty() {
        ec.insert(crate::status::Reactions(props.reactions.clone()));
    }
    if let Some(blast) = &props.explodes_on_death {
        ec.insert(ExplodesOnDeath(blast.clone()));
    }
    if !props.traits.is_empty() {
        let seed = ec.id().index_u32().wrapping_add(1);
        ec.insert(crate::alien::traits::Traits::new(&props.traits, seed));
    }
    if let Some(ranged) = RangedAttack::from_attack(&props.attack) {
        ec.insert(ranged);
    }
    ec.id()
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_aliens(
    mut alien_counter: ResMut<AlienCounter>,
    mut spawn_alien_mr: MessageReader<SpawnAlien>,
    mut commands: Commands,
    mut game_tracking_mw: MessageWriter<GameTrackingEvent>,
    mut wave_manager: Option<ResMut<WaveManager>>,
    mut def_cache: ResMut<EnemyDefCache>,
    asset_server: Res<AssetServer>,
) {
    if alien_counter.count >= alien_counter.max_count {
        return;
    }
    for spawn_alien in spawn_alien_mr.read() {
        // The wave's def; the default one for a wave that names none (or a broken one).
        let named = spawn_alien
            .enemy_def
            .as_deref()
            .filter(|path| def_cache.get_or_load(path, &asset_server).is_some());
        let path = named.unwrap_or(DEFAULT_ENEMY_DEF);
        let Some(loaded) = def_cache.get_or_load(path, &asset_server) else {
            error!("no enemy to spawn: {path} cannot be read");
            continue;
        };
        alien_counter.count = alien_counter.count.saturating_add(1);

        let id = spawn_from_def(&mut commands, path, loaded, spawn_alien.position);
        if named.is_none() {
            // Stories count these as `Killed.Alien`, whatever the default def is.
            commands
                .entity(id)
                .insert(EnemyKind(EnemyKind::BUILT_IN.to_string()));
        }
        if spawn_alien.hunts {
            crate::infestation::make_hunter(&mut commands.entity(id), loaded);
        }

        if loaded.props.traits.contains(&crate::assets::asset_definition::EnemyTrait::Mimic) {
            crate::alien::mimic::disguise(&mut commands, id, &asset_server, loaded.props.touch_dps);
        }
        game_tracking_mw.write(GameTrackingEvent::AlienSpawned);

        if let Some(ref mut wm) = wave_manager
            && spawn_alien.for_wave
        {
            wm.spawned_this_wave = wm.spawned_this_wave.saturating_add(1);
        }
    }
}
