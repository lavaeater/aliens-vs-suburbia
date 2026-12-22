use crate::alien::enemy_defs::{
    EnemyDefCache, build_enemy_anim_graphs, preload_enemy_defs, ranged_attacks,
};
use crate::alien::systems::spawn_aliens::{alien_spawner_system, spawn_aliens};
use crate::alien::wave_manager::{WaveManager, wave_system};
use crate::game_state::GameState;
use crate::alien::traits::{lunge, use_traits};
use bevy::app::{App, FixedUpdate, Plugin, Update};
use bevy::prelude::{IntoScheduleConfigs, in_state};

pub struct StatefulAlienPlugin;

impl Plugin for StatefulAlienPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(WaveManager::default())
            .init_resource::<EnemyDefCache>()
            .add_systems(
                Update,
                (
                    preload_enemy_defs,
                    wave_system,
                    alien_spawner_system,
                    spawn_aliens,
                    build_enemy_anim_graphs,
                    ranged_attacks,
                    use_traits,
                )
                    .run_if(in_state(GameState::InGame)),
            )
            .add_systems(FixedUpdate, lunge.run_if(in_state(GameState::InGame)));
    }
}
