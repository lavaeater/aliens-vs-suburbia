use crate::camera::components::{CameraFocus, CameraShake};
use crate::camera::systems::{apply_camera_settings, camera_follow, spawn_camera};
use crate::game_state::GameState;
use crate::settings::resources::GameSettings;
use bevy::app::{App, Plugin, PostUpdate, Update};
use bevy::ecs::schedule::SystemCondition;
use bevy::prelude::{IntoScheduleConfigs, OnEnter, ResMut, in_state, not, resource_changed};
use bevy::transform::TransformSystems;

pub struct StatefulCameraPlugin;

impl Plugin for StatefulCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraFocus>()
            .init_resource::<crate::camera::fog::FogLevel>()
            .init_resource::<crate::camera::fog::SceneFog>()
            .init_resource::<CameraShake>()
            .add_systems(
                OnEnter(GameState::InGame),
                (reset_focus, spawn_camera, apply_camera_settings).chain(),
            )
            .add_systems(
                OnEnter(GameState::ModelShowcase),
                (spawn_camera, apply_camera_settings).chain(),
            )
            .add_systems(
                PostUpdate,
                // Physics runs in `FixedPostUpdate`, so the only ordering that matters here
                // is landing before propagation; later and the camera renders a frame stale.
                // The character editor's orbit camera takes the camera over while it is on.
                camera_follow
                    .before(TransformSystems::Propagate)
                    .before(bevy::camera::CameraUpdateSystems)
                    .run_if(in_state(GameState::InGame))
                    .run_if(not(crate::character_editor::inspect::orbit_camera_active))
                    // The campaign intro flies the camera itself until it hands over.
                    .run_if(not(crate::intro::holding_camera)),
            )
            .add_systems(
                Update,
                crate::camera::fog::apply_fog
                    .run_if(in_state(GameState::InGame))
                    .run_if(crate::character_editor::state::in_normal_game),
            )
            .add_systems(
                Update,
                apply_camera_settings
                    .run_if(resource_changed::<GameSettings>)
                    .run_if(not(crate::intro::holding_camera))
                    .run_if(
                        in_state(GameState::InGame).or_else(in_state(GameState::ModelShowcase)),
                    ),
            );
    }
}

/// A new level starts with an unprimed focus so the camera snaps to the players instead
/// of lerping over from wherever the last one ended.
fn reset_focus(mut focus: ResMut<CameraFocus>) {
    *focus = CameraFocus::default();
}
