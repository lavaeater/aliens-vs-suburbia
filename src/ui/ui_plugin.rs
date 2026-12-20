use crate::game_state::GameState;
use crate::ui::gait_panel::{toggle_gait_panel, update_gait_panel};
use crate::ui::minimap::MinimapPlugin;
use crate::ui::player_hud::{
    PickupToasts, spawn_player_bar, track_pickup_toasts, update_player_bar,
};
use crate::ui::spawn_ui::{
    GotoState, StateMarker, cleanup_state, game_theme, goto_state_system, spawn_menu,
    spawn_showcase_ui, spawn_ui, toggle_model_panel, toggle_settings_panel, update_alien_meter,
    update_anim_mapping_labels, update_build_cost_hud, update_camera_panel, update_coin_hud,
    update_hud, update_model_labels, update_wave_hud,
};
use bevy::app::{App, Plugin, Update};
use bevy::feathers::{FeathersPlugins, dark_theme::create_dark_theme, theme::UiTheme};
use bevy::prelude::{
    Camera2d, Commands, IntoScheduleConfigs, IsDefaultUiCamera, OnEnter, OnExit, in_state,
};
use lava_ui_builder::LavaUiPlugin;

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        // Without feathers' `TabNavigationPlugin`: lava's own Tab handling then takes over
        // (`lava_ui_builder::focus`), which leaves Tab alone when nothing is focused. Bevy's
        // warned on every Tab in a match ("No tab groups found"), where Tab switches guns.
        app.add_plugins((
            LavaUiPlugin,
            bevy::app::PluginGroup::build(FeathersPlugins)
                .disable::<bevy::input_focus::tab_navigation::TabNavigationPlugin>(),
            MinimapPlugin,
        ))
        .insert_resource(UiTheme(create_dark_theme()))
        .insert_resource(game_theme())
        .init_resource::<PickupToasts>()
        .add_message::<GotoState>()
        .add_systems(OnEnter(GameState::InGame), spawn_ui_camera)
        .add_systems(
            OnEnter(GameState::InGame),
            (spawn_ui, spawn_player_bar).run_if(crate::character_editor::state::in_normal_game),
        )
        .add_systems(OnEnter(GameState::Menu), (spawn_ui_camera, spawn_menu))
        .add_systems(
            OnEnter(GameState::MusicLab),
            (spawn_ui_camera, crate::music::lab::spawn_music_lab),
        )
        .add_systems(
            OnEnter(GameState::ModelShowcase),
            (spawn_ui_camera, spawn_showcase_ui),
        )
        .add_systems(OnExit(GameState::Menu), cleanup_state)
        .add_systems(OnExit(GameState::MusicLab), cleanup_state)
        .add_systems(OnExit(GameState::InGame), cleanup_state)
        .add_systems(OnExit(GameState::ModelShowcase), cleanup_state)
        .add_systems(
            Update,
            (
                goto_state_system,
                update_hud,
                update_alien_meter,
                update_wave_hud,
                update_coin_hud,
                track_pickup_toasts,
                update_player_bar,
                update_build_cost_hud,
                toggle_settings_panel,
                toggle_gait_panel,
                update_gait_panel,
                toggle_model_panel,
                update_camera_panel,
                update_model_labels,
                update_anim_mapping_labels,
            )
                .run_if(in_state(GameState::InGame)),
        );
    }
}

pub fn spawn_ui_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        IsDefaultUiCamera,
        bevy::prelude::Camera {
            order: 1,
            ..Default::default()
        },
        StateMarker,
    ));
}
