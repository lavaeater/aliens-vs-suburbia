use crate::alien::enemy_defs::{
    CreatureGraphs, EnemyDefCache, build_enemy_anim_graphs, preload_enemy_defs, ranged_attacks,
    select_creature_graph,
};
use crate::alien::systems::spawn_aliens::{alien_spawner_system, spawn_aliens};
use crate::alien::traits::{lunge, use_traits};
use crate::alien::wave_manager::{WaveManager, wave_system};
use crate::alien::{encounter, raker};
use crate::game_state::GameState;
use bevy::app::{App, FixedUpdate, Plugin, Update};
use bevy::prelude::{IntoScheduleConfigs, in_state};

pub struct StatefulAlienPlugin;

impl Plugin for StatefulAlienPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(WaveManager::default())
            .init_resource::<EnemyDefCache>()
            // From the start: the player setup screen builds its previews' graphs before
            // any match has begun.
            .init_resource::<CreatureGraphs>()
            // The animation store is recreated on every game entry. Drop the
            // previous session's graph handles as well when the demo loops.
            .add_systems(
                bevy::prelude::OnEnter(GameState::InGame),
                |mut commands: bevy::prelude::Commands| {
                    commands.insert_resource(CreatureGraphs::default());
                },
            )
            .add_systems(
                bevy::app::PostUpdate,
                select_creature_graph
                    .before(bevy::app::AnimationSystems)
                    .run_if(in_state(GameState::InGame)),
            )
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
                    super::mimic::wake
                        .after(crate::infestation::hunters::hunt)
                        .after(spawn_aliens),
                    (
                        raker::sweep.after(crate::infestation::hunters::hunt),
                        raker::grow_arm,
                        raker::show_arm,
                    )
                        .chain()
                        .after(use_traits),
                    encounter::place
                        .run_if(bevy::prelude::resource_exists::<encounter::Encounter>)
                        .run_if(bevy::prelude::not(crate::intro::holding_camera)),
                )
                    .run_if(in_state(GameState::InGame)),
            )
            .add_systems(FixedUpdate, lunge.run_if(in_state(GameState::InGame)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `build_enemy_anim_graphs` also runs on the player setup screen, before a match.
    #[test]
    fn creature_graphs_exist_before_a_match() {
        let mut app = App::new();
        app.add_plugins(StatefulAlienPlugin);
        assert!(app.world().contains_resource::<CreatureGraphs>());
    }
}
