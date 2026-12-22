// Grid/procgen math: coordinates and offsets here are structurally bounded by
// loop ranges and chunk/tile dimensions checked elsewhere, so the blanket
// arithmetic/indexing lints mostly flag noise in this module. Scoped allow;
// genuinely risky spots are fixed individually.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use crate::alien::components::general::AlienCounter;
use crate::assets::assets_plugin::GameAssets;
use crate::building::systems::ToWorldCoordinates;
use crate::general::components::CollisionLayer;
use crate::general::components::map_components::{
    AlienGoal, AlienSpawnPoint, CurrentTile, Floor, MapModelDefinitions,
};
use crate::general::events::map_events::{LoadMap, SpawnPlayer};
use crate::general::resources::map_resources::MapGraph;
use crate::map::ground::{GroundHeight, Hills};
use crate::map::{BitFlags, MapFeatures};
use crate::physics::prelude::{Collider, CollisionLayers, Position, RigidBody, Rotation};
use bevy::asset::AssetServer;
use bevy::math::{Quat, Vec3};
use bevy::pbr::StandardMaterial;
use bevy::prelude::{
    Assets, Color, Commands, Has, Mesh, Mesh3d, MeshMaterial3d, MessageReader, MessageWriter, Name,
    Query, Res, ResMut, Resource, Transform,
};
use bevy::world_serialization::WorldAssetRoot;
use bevy_wind_waker_shader::WindWakerShaderBuilder;
use pathfinding::grid::Grid;
use std::collections::HashSet;

use crate::ai::flow_field::FlowField;
use crate::assets::asset_definition::{AssetDefinition, ModelType};
use crate::general::components::{Health, Indestructible};
use crate::general::damage::{DamageResistances, Faction};
use crate::general::explosion::ExplodesOnDeath;
use crate::items::{Item, Pickup};
use crate::loot::LootDrop;
use crate::player::components::{IsBuildIndicator, IsObstacle};
use crate::player::events::building_events::{AddTile, RemoveTile};
use crate::towers::systems::spawn_tower_sensor;

/// `--level <path>`: the map a match plays instead of the campaign's current level
/// (`campaign::start_level`).
#[derive(Resource)]
pub struct StartLevel(pub String);

pub fn load_map_showcase(mut send_event: MessageWriter<LoadMap>) {
    let map = crate::map::map_generator::generate_showcase_map(42);
    send_event.write(LoadMap { map });
}

/// The plane under the map that hides the void round it (the campaign intro stretches it
/// under its whole flight).
#[derive(bevy::prelude::Component)]
pub struct BackgroundFloor;

#[derive(Resource)]
pub struct TileDefinitions {
    pub tile_size: f32,
    #[allow(dead_code)]
    pub tile_basis: f32,
    pub tile_unit: f32,
    pub tile_width: f32,
    pub wall_height: f32,
    pub tile_depth: f32,
    pub floor_level: f32,
}

#[allow(dead_code)]
impl TileDefinitions {
    pub fn new(tile_size: f32, tile_basis: f32, wall_basis: f32, tile_depth_basis: f32) -> Self {
        let tile_unit = tile_size / tile_basis;
        let tile_width = tile_basis * tile_unit;
        let wall_height = wall_basis * tile_unit;
        let tile_depth = tile_depth_basis * tile_unit;
        Self {
            tile_size,
            tile_basis,
            tile_unit,
            tile_width,
            wall_height,
            tile_depth,
            floor_level: -wall_height * 2.0,
        }
    }

    pub fn create_collider(&self, width: f32, height: f32, depth: f32) -> Collider {
        Collider::cuboid(
            width * self.tile_unit * 2.0,
            height * self.tile_unit * 2.0,
            depth * self.tile_unit * 2.0,
        )
    }

    pub fn get_floor_position(&self, x: i32, y: i32) -> Vec3 {
        Vec3::new(
            self.tile_width * x as f32,
            self.floor_level,
            self.tile_width * y as f32,
        )
    }
}

/// Where a spawn point or the goal lies: its tile, on the ground.
pub(crate) fn lying_at(tile: (usize, usize), tiles: &TileDefinitions, ground: &GroundHeight) -> Vec3 {
    let at = tile.to_world_coords(tiles) + Vec3::new(0.0, -tiles.wall_height, 0.0);
    at + Vec3::Y * ground.height(at.x, at.z)
}

#[allow(clippy::too_many_arguments)]
pub fn map_loader(
    mut load_map_event_reader: MessageReader<LoadMap>,
    mut spawn_player_event_writer: MessageWriter<SpawnPlayer>,
    mut commands: Commands,
    mut alien_counter: ResMut<AlienCounter>,
    mut map_graph: ResMut<MapGraph>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    asset_server: Res<AssetServer>,
    game_assets: Res<GameAssets>,
    tile_defs: Res<TileDefinitions>,
    model_defs: Res<MapModelDefinitions>,
    mut wave_manager: Option<ResMut<crate::alien::wave_manager::WaveManager>>,
    mut neighbours_mw: MessageWriter<crate::infestation::SpawnNeighbour>,
    hills: Option<Res<Hills>>,
) {
    for load_map in load_map_event_reader.read() {
        let map_file = &load_map.map;
        let ground = GroundHeight::for_level(map_file, hills.is_some(), tile_defs.tile_width);
        let raw = &map_file.tiles;
        let rows = raw.len() + 2;
        let cols = raw[0].len() + 2;
        let mut padded = vec![vec![0u64; cols]; rows];
        for (r, row_data) in raw.iter().enumerate() {
            for (c, &v) in row_data.iter().enumerate() {
                padded[r + 1][c + 1] = v;
            }
        }
        let m = &padded;
        map_graph.path_finding_grid = Grid::new(cols, rows);
        map_graph.flow = FlowField::default();

        // Single pass: build tile sets and handle functional markers.
        let mut floor_set: HashSet<(i32, i32)> = HashSet::new();
        let mut imp_all_set: HashSet<(i32, i32)> = HashSet::new();
        let mut imp_player_set: HashSet<(i32, i32)> = HashSet::new();
        let mut imp_alien_set: HashSet<(i32, i32)> = HashSet::new();

        for (row, cols_data) in m.iter().enumerate() {
            for (col, &raw) in cols_data.iter().enumerate() {
                if raw == 0 {
                    imp_all_set.insert((col as i32, row as i32));
                    continue;
                }
                let mf = BitFlags::<MapFeatures>::from_bits_truncate(raw);
                let for_players = mf.contains(MapFeatures::ImpassableForPlayers);
                let for_enemies = mf.contains(MapFeatures::ImpassableForEnemies);

                floor_set.insert((col as i32, row as i32));
                if !for_enemies {
                    map_graph.path_finding_grid.add_vertex((col, row));
                }

                if for_players && for_enemies {
                    imp_all_set.insert((col as i32, row as i32));
                } else if for_players {
                    imp_player_set.insert((col as i32, row as i32));
                } else if for_enemies {
                    imp_alien_set.insert((col as i32, row as i32));
                }

                if mf.contains(MapFeatures::EnemySpawn) {
                    alien_counter.max_count = 100;
                    commands.spawn((
                        Name::from(format!("Alien Spawn Point {col}:{row}")),
                        AlienSpawnPoint::new(2.0),
                        WorldAssetRoot(game_assets.alien_construct.clone()),
                        RigidBody::Static,
                        WindWakerShaderBuilder::default().build(),
                        Collider::cuboid(0.5, 0.5, 0.45),
                        Position::from(lying_at((col, row), &tile_defs, &ground)),
                        CollisionLayers::new(
                            [CollisionLayer::AlienSpawnPoint],
                            [CollisionLayer::Player],
                        ),
                    ));
                }
                if mf.contains(MapFeatures::EnemyExit) {
                    map_graph.goal = (col, row);
                    commands.spawn((
                        Name::from(format!("Alien Goal {col}:{row}")),
                        AlienGoal,
                        WorldAssetRoot(game_assets.alien_construct.clone()),
                        RigidBody::Static,
                        WindWakerShaderBuilder::default().build(),
                        Collider::cuboid(0.5, 0.5, 0.45),
                        Position::from(lying_at((col, row), &tile_defs, &ground)),
                        CollisionLayers::new(
                            [CollisionLayer::AlienGoal],
                            [
                                CollisionLayer::Ball,
                                CollisionLayer::Alien,
                                CollisionLayer::Player,
                            ],
                        ),
                    ));
                }
                if mf.contains(MapFeatures::PlayerSpawn) {
                    spawn_player_event_writer.write(SpawnPlayer {
                        position: (col, row).to_world_coords(&tile_defs) + Vec3::new(0.0, 1.0, 0.0),
                        slot: None,
                        lives: None,
                    });
                }
            }
        }

        // ── Floor colliders (greedy rectangle merge) ──────────────────────────
        if let Some((terrain, at)) = ground.terrain() {
            if let Some(floor_def) = model_defs.definitions.get("floor") {
                commands.spawn((
                    Name::from("Terrain Collider"),
                    Floor {},
                    RigidBody::Static,
                    terrain,
                    Position::from(at + Vec3::Y * tile_defs.floor_level),
                    floor_def.create_collision_layers(),
                ));
            }
        } else if let Some(floor_model_def) = model_defs.definitions.get("floor") {
            let mut covered = vec![vec![false; cols]; rows];
            for row in 0..rows {
                for col in 0..cols {
                    if covered[row][col] || !floor_set.contains(&(col as i32, row as i32)) {
                        continue;
                    }
                    let mut max_col = col;
                    while max_col + 1 < cols
                        && floor_set.contains(&((max_col + 1) as i32, row as i32))
                        && !covered[row][max_col + 1]
                    {
                        max_col += 1;
                    }
                    let mut max_row = row;
                    'extend_floor: loop {
                        if max_row + 1 >= rows {
                            break;
                        }
                        #[allow(clippy::needless_range_loop)]
                        for c in col..=max_col {
                            if !floor_set.contains(&(c as i32, (max_row + 1) as i32))
                                || covered[max_row + 1][c]
                            {
                                break 'extend_floor;
                            }
                        }
                        max_row += 1;
                    }

                    #[allow(clippy::needless_range_loop)]
                    for r in row..=max_row {
                        for c in col..=max_col {
                            covered[r][c] = true;
                        }
                    }
                    let w = (max_col - col + 1) as f32;
                    let h = (max_row - row + 1) as f32;
                    // Sunk by its own half-height so the slab's *top* is the visual floor
                    // plane, which is drawn flat at `floor_level`. Centred on that plane
                    // instead, the collider's surface sat half a slab above the floor you
                    // can see, and everything that walks on it stood that far in the air.
                    let center = Vec3::new(
                        tile_defs.tile_width * (col + max_col) as f32 / 2.0,
                        tile_defs.floor_level - floor_model_def.height * tile_defs.tile_unit,
                        tile_defs.tile_width * (row + max_row) as f32 / 2.0,
                    );
                    commands.spawn((
                        Name::from(format!(
                            "Floor Collider {}:{} {}x{}",
                            col, row, w as i32, h as i32
                        )),
                        Floor {},
                        floor_model_def.rigid_body,
                        tile_defs.create_collider(
                            floor_model_def.width * w,
                            floor_model_def.height,
                            floor_model_def.depth * h,
                        ),
                        Position::from(center),
                        floor_model_def.create_collision_layers(),
                        WindWakerShaderBuilder::default().build(),
                    ));
                }
            }
        } else {
            bevy::log::error!("No \"floor\" model def found; skipping floor colliders");
        }

        // ── Impassable cube colliders (greedy merge per category) ─────────────
        // Each tile category gets a solid cube: tilewidth × 3.0 tall × tilewidth.
        // Void tiles, tiles marked impassable for both → ImpassableAll (blocks everyone).
        // ImpassableForPlayers only → ImpassablePlayer.  ImpassableForEnemies only → ImpassableAlien.
        let block_half_h = 4.0_f32 / 3.0;
        let block_y = tile_defs.floor_level;
        let tw = tile_defs.tile_width;

        // Houses drawn from their outlines (`map::radhus`) collide along them, at their
        // own angle, not by tile; their tiles stay walls for the pathfinding.
        let covered = crate::map::radhus::covered_tiles(&map_file.buildings);
        imp_all_set.retain(|t| !covered.contains(t));
        for print in crate::map::radhus::footprints(&map_file.buildings, tw)
            .into_iter()
            .flatten()
        {
            let highest = [
                (-1.0, -1.0),
                (1.0, -1.0),
                (1.0, 1.0),
                (-1.0, 1.0),
                (0.0, 0.0),
            ]
            .map(|(x, y): (f32, f32)| {
                let p = print.centre
                    + print.a * x * print.size.x / 2.0
                    + print.b * y * print.size.y / 2.0;
                ground.height(p.x, p.y)
            })
            .into_iter()
            .fold(0.0_f32, f32::max);
            let tall = 2.0 * crate::map::radhus::STOREY;
            let centre = Vec3::new(
                print.centre.x,
                block_y + f32::midpoint(highest, tall),
                print.centre.y,
            );
            let rotation = Quat::from_rotation_y(print.yaw());
            commands.spawn((
                Name::from("House collider"),
                RigidBody::Static,
                Collider::cuboid(print.size.x, block_half_h + highest + tall, print.size.y),
                CollisionLayers::new(
                    [CollisionLayer::ImpassableAll],
                    [
                        CollisionLayer::Ball,
                        CollisionLayer::Alien,
                        CollisionLayer::Player,
                    ],
                ),
                Transform::from_translation(centre).with_rotation(rotation),
                Position::from(centre),
                Rotation::from(rotation),
            ));
        }

        let imp_configs: [(&HashSet<(i32, i32)>, CollisionLayers); 3] = [
            (
                &imp_all_set,
                CollisionLayers::new(
                    [CollisionLayer::ImpassableAll],
                    [
                        CollisionLayer::Ball,
                        CollisionLayer::Alien,
                        CollisionLayer::Player,
                    ],
                ),
            ),
            (
                &imp_player_set,
                CollisionLayers::new([CollisionLayer::ImpassablePlayer], [CollisionLayer::Player]),
            ),
            (
                &imp_alien_set,
                CollisionLayers::new([CollisionLayer::ImpassableAlien], [CollisionLayer::Alien]),
            ),
        ];

        for (set, layers) in &imp_configs {
            let mut covered = vec![vec![false; cols]; rows];
            for row in 0..rows {
                for col in 0..cols {
                    if covered[row][col] || !set.contains(&(col as i32, row as i32)) {
                        continue;
                    }
                    let mut max_col = col;
                    while max_col + 1 < cols
                        && set.contains(&((max_col + 1) as i32, row as i32))
                        && !covered[row][max_col + 1]
                    {
                        max_col += 1;
                    }
                    let mut max_row = row;
                    'extend_imp: loop {
                        if max_row + 1 >= rows {
                            break;
                        }
                        #[allow(clippy::needless_range_loop)]
                        for c in col..=max_col {
                            if !set.contains(&(c as i32, (max_row + 1) as i32))
                                || covered[max_row + 1][c]
                            {
                                break 'extend_imp;
                            }
                        }
                        max_row += 1;
                    }
                    #[allow(clippy::needless_range_loop)]
                    for r in row..=max_row {
                        for c in col..=max_col {
                            covered[r][c] = true;
                        }
                    }
                    let w = (max_col - col + 1) as f32;
                    let h = (max_row - row + 1) as f32;
                    // Up over the highest ground under it, so anything walking into it meets
                    // it. Flat ground adds nothing.
                    let mut highest = 0.0_f32;
                    for r in row..=max_row {
                        for c in col..=max_col {
                            let (_, high) = ground.span(tw * c as f32, tw * r as f32);
                            highest = highest.max(high);
                        }
                    }
                    let center = Vec3::new(
                        tw * (col + max_col) as f32 / 2.0,
                        block_y + highest / 2.0,
                        tw * (row + max_row) as f32 / 2.0,
                    );
                    commands.spawn((
                        RigidBody::Static,
                        Collider::cuboid(tw * w, block_half_h + highest, tw * h),
                        *layers,
                        Transform::from_translation(center),
                        Position::from(center),
                    ));
                }
            }
        }

        // Background plane so the void never shows around the map.
        let map_center_x = cols as f32 * tile_defs.tile_width * 0.5;
        let map_center_z = rows as f32 * tile_defs.tile_width * 0.5;
        let bg_size = (cols.max(rows) as f32 * tile_defs.tile_width * 4.0).max(200.0);
        let bg_y = tile_defs.floor_level - 0.05;
        let bg_mesh = meshes.add(bevy::shape::Rectangle::new(bg_size, bg_size));
        let bg_mat = materials.add(StandardMaterial {
            base_color: Color::srgb(0.18, 0.22, 0.18),
            perceptual_roughness: 0.95,
            metallic: 0.0,
            ..Default::default()
        });
        commands.spawn((
            Name::from("BackgroundFloor"),
            BackgroundFloor,
            Mesh3d(bg_mesh),
            MeshMaterial3d(bg_mat),
            Transform::from_xyz(map_center_x, bg_y, map_center_z)
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
        ));

        // Spawn editor-placed model defs.
        for placement in &map_file.placements {
            let Some(def) = AssetDefinition::load_from_def_path(&placement.def_path) else {
                bevy::log::warn!("placement: cannot read def '{}'", placement.def_path);
                continue;
            };

            // Placements are in the map's own coordinates; the grid above is padded by
            // one tile of void on every side, so they sit one tile in from it.
            let (px, py) = (placement.x + 1, placement.y + 1);
            // Raised by the def's lift, for a model whose origin is not at its base.
            let (x, z) = (
                tile_defs.tile_width * px as f32,
                tile_defs.tile_width * py as f32,
            );
            let floor = tile_defs.floor_level + tile_defs.tile_depth + ground.height(x, z);
            let pos = Vec3::new(x, floor + def.lift_world(), z);
            let rot = Quat::from_rotation_y(
                f32::from(placement.rotation_steps) * std::f32::consts::FRAC_PI_4,
            );
            let scale = Vec3::splat(def.scale);

            let scene_handle = asset_server
                .load(bevy::gltf::GltfAssetLabel::Scene(0).from_asset(def.model_path.clone()));

            let tile_coord = (px as usize, py as usize);

            // What was spawned for it, to name for the stories (`TilePlacement::id`).
            let spawned: Option<bevy::prelude::Entity> = match &def.model_type {
                ModelType::Terrain(props) => {
                    let mut ec = commands.spawn((
                        Name::from(format!("Placement {}:{}", placement.x, placement.y)),
                        WorldAssetRoot(scene_handle),
                        Transform::from_translation(pos)
                            .with_rotation(rot)
                            .with_scale(scale),
                        CurrentTile { tile: tile_coord },
                        RigidBody::Static,
                    ));
                    if props.blocks_enemies {
                        ec.insert((
                            IsObstacle,
                            Faction::Structure,
                            tile_defs.create_collider(16.0, 8.0, 16.0),
                            CollisionLayers::new(
                                [CollisionLayer::ImpassableAll],
                                [
                                    CollisionLayer::Ball,
                                    CollisionLayer::Alien,
                                    CollisionLayer::Player,
                                ],
                            ),
                        ));
                        map_graph.path_finding_grid.remove_vertex(tile_coord);
                    }
                    match props.health {
                        Some(hp) => {
                            let hp_i = hp as i32;
                            ec.insert(Health::full(hp_i));
                            if !props.resistances.is_empty() {
                                ec.insert(DamageResistances(props.resistances.clone()));
                            }
                            if let Some(table) = &props.loot_table {
                                ec.insert(LootDrop(table.clone()));
                            }
                            if let Some(blast) = &props.explodes_on_death {
                                ec.insert(ExplodesOnDeath(blast.clone()));
                            }
                        }
                        None => {
                            ec.insert(Indestructible);
                        }
                    }
                    Some(ec.id())
                }
                ModelType::Tower(props) => {
                    let hp = props.health as i32;
                    let mut ec = commands.spawn((
                        Name::from(format!("Tower {}:{}", placement.x, placement.y)),
                        IsObstacle,
                        Faction::Structure,
                        WorldAssetRoot(scene_handle),
                        Transform::from_translation(pos)
                            .with_rotation(rot)
                            .with_scale(scale),
                        tile_defs.create_collider(16.0, 8.0, 16.0),
                        CollisionLayers::new(
                            [CollisionLayer::ImpassableAll],
                            [
                                CollisionLayer::Ball,
                                CollisionLayer::Alien,
                                CollisionLayer::Player,
                            ],
                        ),
                        RigidBody::Static,
                        CurrentTile { tile: tile_coord },
                        Health::full(hp),
                    ));
                    if !props.resistances.is_empty() {
                        ec.insert(DamageResistances(props.resistances.clone()));
                    }
                    spawn_tower_sensor(&mut ec, props, pos);
                    map_graph.path_finding_grid.remove_vertex(tile_coord);
                    Some(ec.id())
                }
                ModelType::Item(props) => {
                    let mut ec = commands.spawn((
                        Name::from(format!("Item {}:{}", placement.x, placement.y)),
                        WorldAssetRoot(scene_handle),
                        Transform::from_translation(pos)
                            .with_rotation(rot)
                            .with_scale(scale),
                    ));
                    // Anything but set dressing is collectable where it was placed.
                    if props.kind.is_pickup() {
                        ec.insert((Item(props.kind.clone()), Pickup::default()));
                    }
                    Some(ec.id())
                }
                ModelType::Player(_) => {
                    // A character placed on the map lives there: a neighbour.
                    neighbours_mw.write(crate::infestation::SpawnNeighbour {
                        def: placement.def_path.clone(),
                        position: Vec3::new(pos.x, 1.0, pos.z),
                        yaw: f32::from(placement.rotation_steps) * std::f32::consts::FRAC_PI_4,
                        home: None,
                        story_id: (!placement.id.is_empty()).then(|| placement.id.clone()),
                    });
                    None
                }
                ModelType::Enemy(_) | ModelType::Weapon(_) => {
                    // Weapons and decorative enemies just spawn as scenes.
                    let id = commands
                        .spawn((
                            Name::from(format!("Item {}:{}", placement.x, placement.y)),
                            WorldAssetRoot(scene_handle),
                            Transform::from_translation(pos)
                                .with_rotation(rot)
                                .with_scale(scale),
                        ))
                        .id();
                    Some(id)
                }
            };
            if let Some(entity) = spawned
                && !placement.id.is_empty()
            {
                commands
                    .entity(entity)
                    .insert(crate::facts::StoryId(placement.id.clone()));
            }
        }

        // Override WaveManager with map-defined waves if any are present.
        if !map_file.waves.is_empty()
            && let Some(ref mut wm) = wave_manager
        {
            **wm = crate::alien::wave_manager::WaveManager::from_map(&map_file.waves);
        }
    }
}

pub fn update_current_tile_system(
    mut current_tile_query: Query<(&Position, &mut CurrentTile, Has<IsBuildIndicator>)>,
    tile_definitions: Res<TileDefinitions>,
    mut map_graph: ResMut<MapGraph>,
) {
    map_graph.occupied_tiles.clear();
    for (position, mut current_tile, is_build_indicator) in current_tile_query.iter_mut() {
        current_tile.tile = (
            (((position.0.x + tile_definitions.tile_width / 2.0) / tile_definitions.tile_size)
                as usize),
            (((position.0.z + tile_definitions.tile_width / 2.0) / tile_definitions.tile_size)
                as usize),
        );
        if !is_build_indicator {
            map_graph.occupied_tiles.insert(current_tile.tile);
        }
    }
}

pub fn remove_tile_from_map(
    mut remove_tile_evr: MessageReader<RemoveTile>,
    mut map_graph: ResMut<MapGraph>,
) {
    for remove_tile_event in remove_tile_evr.read() {
        map_graph.close(remove_tile_event.0);
    }
}

pub fn add_tile_to_map(mut add_tile_evr: MessageReader<AddTile>, mut map_graph: ResMut<MapGraph>) {
    for add_tile_event in add_tile_evr.read() {
        map_graph.open(add_tile_event.0);
        map_graph.path_reopened = true;
    }
}
