use crate::game_state::GameState;
use crate::player_setup::cards::{show_picks, spawn_preview_camera, turn_previews};
use crate::player_setup::state::{PlayerRoster, PlayerSetupState};
use crate::player_setup::ui::{handle_setup_input, rebuild_slot_labels, spawn_player_setup_ui};
use crate::ui::spawn_ui::cleanup_state;
use bevy::app::{App, Plugin, Update};
use bevy::prelude::{IntoScheduleConfigs, OnEnter, OnExit, in_state};

pub struct PlayerSetupPlugin;

impl Plugin for PlayerSetupPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayerSetupState>()
            .init_resource::<PlayerRoster>()
            .add_systems(
                OnEnter(GameState::PlayerSetup),
                (
                    spawn_player_setup_ui.after(crate::campaign::restart_campaign),
                    spawn_preview_camera,
                    // Somewhere for the previews' graphs; a match starts its own.
                    crate::animation::animation_plugin::load_animations,
                ),
            )
            .add_systems(OnExit(GameState::PlayerSetup), cleanup_state)
            .add_systems(
                Update,
                (
                    handle_setup_input,
                    rebuild_slot_labels,
                    show_picks,
                    // Hands them their Idle, as it does a level's townsfolk.
                    crate::alien::enemy_defs::build_enemy_anim_graphs,
                    turn_previews,
                )
                    .chain()
                    .run_if(in_state(GameState::PlayerSetup)),
            );
    }
}
