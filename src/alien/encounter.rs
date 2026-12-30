//! Opt-in close encounter for testing an enemy without waiting for a wave.
use crate::ai::player_route::Route;
use crate::game_state::score_keeper::LevelTracker;
use crate::general::events::map_events::SpawnAlien;
use crate::infestation::hunters::tile_of;
use crate::physics::prelude::Position;
use crate::player::components::PlayerSlot;
use bevy::prelude::*;

#[derive(Resource)]
pub struct Encounter(pub String);

pub fn place(
    mut commands: Commands,
    encounter: Res<Encounter>,
    players: Query<(&Position, &PlayerSlot)>,
    route: Res<Route>,
    mut spawn: MessageWriter<SpawnAlien>,
    mut tracker: ResMut<LevelTracker>,
) {
    let Some((pos, _)) = players.iter().min_by_key(|(_, slot)| slot.0) else {
        return;
    };
    for i in 0..12 {
        let d = Quat::from_rotation_y(i as f32 * std::f32::consts::TAU / 12.) * Vec3::X;
        if (1..=8).all(|n| route.grid.has_vertex(tile_of(pos.0 + d * n as f32 * 0.2))) {
            spawn.write(SpawnAlien {
                enemy_def: Some(format!("defs/{}.ron", encounter.0)),
                position: pos.0 + d * 1.6,
                hunts: true,
                for_wave: false,
            });
            tracker.story_aliens += 1;
            tracker.aliens_to_spawn += 1;
            info!("Encounter: {}", encounter.0);
            commands.remove_resource::<Encounter>();
            break;
        }
    }
}
