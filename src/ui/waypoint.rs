//! A story's Waypoint text names a composed zone. Each player gets their own
//! directions from the same distance field, even when the party splits up.
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use turbofacts::Facts;

use super::minimap::{Minimap, map_pixel, turn_for};
use crate::ai::{flow_field::Step, player_route::Route};
use crate::general::systems::map_systems::TileDefinitions;
use crate::map::ground::GroundHeight;
use crate::physics::prelude::Position;
use crate::player::components::{Player, PlayerDead};
use crate::settings::resources::GameSettings;

const GOLD: Color = Color::srgb(1.0, 0.79, 0.12);

#[derive(Component)]
pub(super) struct Pin;
#[derive(Component)]
pub(super) struct Direction;

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn guide(
    mut commands: Commands,
    route: Res<Route>,
    facts: Res<Facts>,
    players: Query<&Position, (With<Player>, Without<PlayerDead>)>,
    minimap: Query<(Entity, &Minimap)>,
    settings: Res<GameSettings>,
    mut pin: Query<(Entity, &mut Node, &mut Text, &mut UiTransform), With<Pin>>,
    mut arrows: Query<(Entity, &mut Transform), With<Direction>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    terrain: (Res<GroundHeight>, Res<TileDefinitions>),
) {
    let (Some(goal), Ok((frame, map))) =
        (route.goal.filter(|_| !players.is_empty()), minimap.single())
    else {
        for (id, ..) in &pin {
            commands.entity(id).try_despawn();
        }
        for (id, ..) in &arrows {
            commands.entity(id).try_despawn();
        }
        return;
    };
    let label = facts.try_text("WaypointLabel").unwrap_or("!");
    let spot = map_pixel(
        Vec3::new(goal.0 as f32, 0., goal.1 as f32),
        map.tiles,
        map.pixels,
    ) - 12.;
    let rotation = turn_for(-settings.yaw_degrees);
    if let Ok((_, mut node, mut text, mut ui)) = pin.single_mut() {
        node.left = px(spot.x);
        node.top = px(spot.y);
        ui.rotation = rotation;
        if text.0 != label {
            text.0 = label.to_owned();
        }
    } else {
        commands.spawn((
            Pin,
            ChildOf(frame),
            ZIndex(5),
            Text::new(label),
            TextFont::from_font_size(15.),
            TextColor(Color::BLACK),
            BackgroundColor(GOLD),
            UiTransform {
                rotation,
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                left: px(spot.x),
                top: px(spot.y),
                width: px(24.),
                height: px(24.),
                padding: UiRect::all(px(3.)),
                border_radius: BorderRadius::MAX,
                ..default()
            },
        ));
    }
    let (ground, tiles) = terrain;
    let mut pool = arrows.iter_mut();
    for player in &players {
        let mut tile = crate::infestation::hunters::tile_of(player.0);
        // Keep the first few bends in view, without drawing a line across town.
        for i in 0..8 {
            let Step::Towards(next) = route.field.step_from(tile) else {
                break;
            };
            let (x, z) = (tile.0 as f32, tile.1 as f32);
            tile = next;
            if i % 2 == 0 {
                continue;
            }
            let dir = Vec2::new(next.0 as f32 - x, next.1 as f32 - z);
            let at = Transform::from_xyz(x, tiles.floor_level + ground.height(x, z) + 0.08, z)
                .with_rotation(
                    ground.lie(x, z)
                        * Quat::from_rotation_y((-dir.x).atan2(-dir.y))
                        * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
                );
            if let Some((_, mut transform)) = pool.next() {
                *transform = at;
            } else {
                commands.spawn((
                    Direction,
                    super::spawn_ui::StateMarker,
                    NotShadowCaster,
                    at,
                    Mesh3d(meshes.add(Triangle2d::new(
                        Vec2::new(0., 0.33),
                        Vec2::new(-0.2, -0.2),
                        Vec2::new(0.2, -0.2),
                    ))),
                    MeshMaterial3d(materials.add(StandardMaterial {
                        base_color: GOLD,
                        unlit: true,
                        cull_mode: None,
                        ..default()
                    })),
                ));
            }
        }
    }
    for (id, _) in pool {
        commands.entity(id).despawn();
    }
}

#[cfg(test)]
mod tests {
    use crate::ai::{
        flow_field::{FlowField, Step},
        player_route::walkable,
    };
    #[test]
    fn address_is_reachable_on_the_composed_map() {
        let (map, _) =
            crate::map::text_format::load_level("assets/campaigns/gis/map_01/map_01.map").unwrap();
        let area = &map
            .zones
            .iter()
            .find(|z| z.name == "fjarilstigen_74")
            .unwrap()
            .area;
        assert!(area.contains(74, 5));
        let grid = walkable(&map.tiles);
        let field = FlowField::build(&grid, (75, 6));
        use crate::general::components::map_components::MarkerKind;
        let start = crate::map::compose::markers_in(&map.tiles)
            .into_iter()
            .find(|m| m.kind == MarkerKind::Player)
            .unwrap();
        let mut tile = ((start.x + 1) as usize, (start.y + 1) as usize);
        assert_eq!(field.steps(tile), Some(67));
        while let Step::Towards(next) = field.step_from(tile) {
            assert!(field.steps(next) < field.steps(tile));
            tile = next;
        }
        assert_eq!(field.step_from(tile), Step::Arrived);
        assert!(area.contains(tile.0 as i32 - 1, tile.1 as i32 - 1));
        // Both nests are random. Every allowed site needs a path back to the team.
        let sites = crate::infestation::spawners::open_ground(&map.tiles);
        assert!(!sites.is_empty());
        for site in sites {
            assert!(field.steps(site).is_some(), "unreachable nest at {site:?}");
        }
        for p in &map.placements {
            if !p.id.is_empty() {
                assert!(
                    field
                        .steps(((p.x + 1) as usize, (p.y + 1) as usize))
                        .is_some()
                );
            }
        }
    }
}
