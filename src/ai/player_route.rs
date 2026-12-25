//! Player-walkable grid shared by the waypoint HUD and the demo driver.
use super::flow_field::{FlowField, Tile};
use crate::facts::world::LevelZones;
use crate::general::events::map_events::LoadMap;
use crate::map::{BitFlags, MapFeatures};
use crate::player::events::building_events::{AddTile, RemoveTile};
use bevy::prelude::*;
use pathfinding::grid::Grid;
use turbofacts::Facts;

#[derive(Resource)]
pub struct Route {
    pub grid: Grid,
    pub goal: Option<Tile>,
    pub field: FlowField,
}

impl Default for Route {
    fn default() -> Self {
        Self {
            grid: Grid::new(0, 0),
            goal: None,
            field: FlowField::default(),
        }
    }
}

pub fn walkable(tiles: &[Vec<u64>]) -> Grid {
    let mut grid = Grid::new(tiles.first().map_or(0, Vec::len) + 2, tiles.len() + 2);
    for (row, line) in tiles.iter().enumerate() {
        for (col, &raw) in line.iter().enumerate() {
            if raw != 0
                && !BitFlags::<MapFeatures>::from_bits_truncate(raw)
                    .contains(MapFeatures::ImpassableForPlayers)
            {
                grid.add_vertex((col + 1, row + 1));
            }
        }
    }
    grid
}

pub fn update(
    mut loads: MessageReader<LoadMap>,
    mut opened: MessageReader<AddTile>,
    mut closed: MessageReader<RemoveTile>,
    mut route: ResMut<Route>,
    facts: Res<Facts>,
    zones: Res<LevelZones>,
) {
    if let Some(load) = loads.read().last() {
        route.grid = walkable(&load.map.tiles);
        route.goal = None;
    }
    for event in opened.read() {
        if route.grid.add_vertex(event.0) {
            route.goal = None;
        }
    }
    for event in closed.read() {
        if route.grid.remove_vertex(event.0) {
            route.goal = None;
        }
    }
    let zone = facts.try_text("Waypoint").and_then(|name| zones.get(name));
    let Some(zone) = zone else {
        route.goal = None;
        return;
    };
    let area = &zone.area;
    let goal = (
        (area.x + area.width / 2 + 1) as usize,
        (area.y + area.height / 2 + 1) as usize,
    );
    if route.goal != Some(goal) {
        route.field = FlowField::build(&route.grid, goal);
        route.goal = Some(goal);
    }
}
