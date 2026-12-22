use crate::assets::asset_definition::{AssetDefinition, ModelType};
use crate::general::components::map_components::{
    HousePlacement, MapFile, MapGenerator, TilePlacement, WaveDef,
};
use crate::map::MapFeatures;
use crate::map::house::{self, HouseDef};
use crate::map::procgen::{HouseResolveResult, HouseSpec, Polygon, apply_house, resolve_house};
use crate::map::text_format;
use crate::map_editor::modal::{History, Mode};
use bevy::prelude::Resource;
use std::collections::BTreeMap;

pub const TILE_SPECIAL_FLOOR: u64 = MapFeatures::Floor as u64;
pub const TILE_ALIEN_SPAWN: u64 = MapFeatures::Floor as u64 | MapFeatures::EnemySpawn as u64;
pub const TILE_ALIEN_GOAL: u64 = MapFeatures::Floor as u64 | MapFeatures::EnemyExit as u64;
pub const TILE_PLAYER_SPAWN: u64 = MapFeatures::Floor as u64 | MapFeatures::PlayerSpawn as u64;
pub const TILE_WALL_ALL: u64 = MapFeatures::Floor as u64
    | MapFeatures::ImpassableForPlayers as u64
    | MapFeatures::ImpassableForEnemies as u64;
pub const TILE_WALL_PLAYER: u64 =
    MapFeatures::Floor as u64 | MapFeatures::ImpassableForPlayers as u64;
pub const TILE_WALL_ALIEN: u64 =
    MapFeatures::Floor as u64 | MapFeatures::ImpassableForEnemies as u64;
pub const TILE_VOID: u64 = 0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaletteTab {
    Terrain,
    Tower,
    Item,
    Enemy,
    House,
    Special,
}

impl PaletteTab {
    pub const fn all() -> &'static [Self] {
        &[
            Self::Terrain,
            Self::Tower,
            Self::Item,
            Self::Enemy,
            Self::House,
            Self::Special,
        ]
    }
    /// Position in [`PaletteTab::all`], which is also the index into
    /// `MapEditorState::catalog`.
    pub const fn index(self) -> usize {
        match self {
            Self::Terrain => 0,
            Self::Tower => 1,
            Self::Item => 2,
            Self::Enemy => 3,
            Self::House => 4,
            Self::Special => 5,
        }
    }

    pub const fn label(&self) -> &'static str {
        match self {
            Self::Terrain => "Terrain",
            Self::Tower => "Tower",
            Self::Item => "Item",
            Self::Enemy => "Enemy",
            Self::House => "House",
            Self::Special => "Special",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteItem {
    /// A model def file.
    Def { path: String, name: String },
    /// A special tile marker (spawn point, goal, player spawn).
    Special {
        label: &'static str,
        tile_value: u64,
    },
    /// A house from `assets/houses`, by name.
    House { name: String },
}

impl PaletteItem {
    pub fn display_name(&self) -> &str {
        match self {
            Self::Def { name, .. } | Self::House { name } => name,
            Self::Special { label, .. } => label,
        }
    }
}

#[derive(Resource)]
pub struct MapEditorState {
    pub map_name: String,
    /// The map's display name (`MapFile::name`), kept through a load and save.
    pub title: String,
    /// The loaded map's building heights (`MapFile::storeys`); kept like `stories`.
    pub storeys: Vec<Vec<u8>>,
    /// The loaded map's ground heights (`MapFile::elevation`); kept like `stories`.
    pub elevation: Vec<Vec<u16>>,
    /// The loaded map's road centrelines (`MapFile::roads`); kept like `stories`.
    pub roads: Vec<crate::general::components::map_components::RoadLine>,
    /// The loaded map's building outlines (`MapFile::buildings`); kept like `roads`.
    pub buildings: Vec<crate::general::components::map_components::BuildingOutline>,
    /// The loaded map's story file (`MapFile::stories`); not editable here, but kept so a
    /// save does not drop it.
    pub stories: String,
    /// The loaded map's random loot (`MapFile::loot`); kept like `stories`.
    pub loot: Option<crate::general::components::map_components::LootSpread>,
    /// The loaded map's level rules (`escape_limit`, `weapons`, `coins`); kept like `stories`.
    pub level_rules: (Option<u32>, Vec<String>, Option<u32>),
    /// The map's infestation rules, kept as they were (no editor for them yet).
    pub infestation: Option<crate::general::components::map_components::InfestationRules>,
    /// The map's ride, kept the same way.
    pub ride: Option<crate::general::components::map_components::RideRules>,
    /// The map's story zones, kept as they were (edited in the `.map` or the campaign editor).
    pub zones: Vec<crate::general::components::map_components::Zone>,
    pub width: usize,
    pub height: usize,
    /// Row-major tile grid; each cell is a `BitFlags<MapFeatures>` stored as u64.
    pub tiles: Vec<Vec<u64>>,
    /// Editor placements.
    pub placements: Vec<TilePlacement>,
    /// Houses standing in the map. Kept whole here; the game stamps them into the tiles.
    pub houses: Vec<HousePlacement>,
    /// Every house in `assets/houses` by name, read once with the catalog.
    pub house_library: BTreeMap<String, HouseDef>,
    /// Wave definitions.
    pub waves: Vec<WaveDef>,
    /// Currently selected palette tab.
    pub active_tab: PaletteTab,
    /// Every brush, per tab (indexed by `PaletteTab::index`). Scanned once, so search and
    /// the eyedropper can reach brushes in other tabs.
    pub catalog: Vec<Vec<PaletteItem>>,
    /// Items in the active tab.
    pub palette_items: Vec<PaletteItem>,
    pub selected_palette: usize,
    /// The selection each tab had when last left, so cycling tabs comes back to it.
    pub tab_selection: [usize; 6],
    /// The brush before the current one, for the swap key.
    pub previous_brush: Option<(PaletteTab, usize)>,
    /// Brush rotation in 45° steps.
    pub rotation_steps: u8,
    /// If true, palette / wave list needs UI rebuild.
    pub palette_dirty: bool,
    pub waves_dirty: bool,
    pub grid_dirty: bool,
    /// Last seed used by "Generate Map".
    pub gen_seed: u64,
    pub seed_label_dirty: bool,
    /// Enemy defs available for wave assignment: (def_path, display_name).
    pub enemy_defs: Vec<(String, String)>,
    pub selected_enemy: usize,
    pub enemy_picker_dirty: bool,
    /// The modal editor's mode (`modal.rs`).
    pub mode: Mode,
    /// The mode to go back to when a search ends.
    pub mode_before_search: Mode,
    /// The keyboard cursor, in tiles. The mouse moves it too, by hovering.
    pub cursor: (i32, i32),
    /// The search query and its hits, `(tab, index)` best first.
    pub search: String,
    pub search_hits: Vec<(PaletteTab, usize)>,
    pub search_selected: usize,
    /// Undo / redo of the tiles and placements.
    pub history: History,
    /// An edit is in progress (a run of pen-down moves, a mouse drag), so further edits
    /// join its undo step instead of making their own.
    pub stroke_open: bool,
    /// One line of feedback for the status bar: saved, nothing to undo, ...
    pub status: String,
    /// Nodes of an in-progress House polygon, in tile coordinates, in click order.
    /// Each new node snaps onto a horizontal or vertical line from the previous node, so
    /// every house drawn this way is rectilinear (arbitrary L/T/U shapes, not just rectangles).
    pub house_points: Vec<(i32, i32)>,
    /// Def path used for plain wall segments generated by the House tool.
    pub house_wall_def: String,
}

impl Default for MapEditorState {
    fn default() -> Self {
        let width = 20;
        let height = 24;
        let house_library = house::house_library();
        let mut state = Self {
            map_name: "new_map".to_string(),
            title: String::new(),
            storeys: Vec::new(),
            elevation: Vec::new(),
            roads: Vec::new(),
            buildings: Vec::new(),
            stories: String::new(),
            loot: None,
            level_rules: (None, Vec::new(), None),
            infestation: None,
            ride: None,
            zones: Vec::new(),
            width,
            height,
            tiles: vec![vec![TILE_SPECIAL_FLOOR; width]; height],
            placements: Vec::new(),
            houses: Vec::new(),
            catalog: scan_catalog(&house_library),
            house_library,
            waves: Vec::new(),
            active_tab: PaletteTab::Special,
            palette_items: Vec::new(),
            selected_palette: 0,
            tab_selection: [0; 6],
            previous_brush: None,
            rotation_steps: 0,
            palette_dirty: true,
            waves_dirty: true,
            grid_dirty: true,
            gen_seed: 0,
            seed_label_dirty: false,
            enemy_defs: scan_enemy_defs(),
            selected_enemy: 0,
            enemy_picker_dirty: true,
            mode: Mode::Normal,
            mode_before_search: Mode::Normal,
            cursor: (0, 0),
            search: String::new(),
            search_hits: Vec::new(),
            search_selected: 0,
            history: History::default(),
            stroke_open: false,
            status: String::new(),
            house_points: Vec::new(),
            house_wall_def: house::default_wall_def().unwrap_or_default(),
        };
        state.refresh_palette();
        state
    }
}

impl MapEditorState {
    /// Load the active tab's brushes from the catalog, selecting the one it had last.
    pub fn refresh_palette(&mut self) {
        self.palette_items = self
            .catalog
            .get(self.active_tab.index())
            .cloned()
            .unwrap_or_default();
        let remembered = self.remembered(self.active_tab);
        self.selected_palette = remembered.min(self.palette_items.len().saturating_sub(1));
        self.palette_dirty = true;
    }

    /// Read `assets/houses` again and rebuild the House tab from it.
    pub fn reload_houses(&mut self) {
        self.house_library = house::house_library();
        if let Some(tab) = self.catalog.get_mut(PaletteTab::House.index()) {
            *tab = house_items(&self.house_library);
        }
        self.refresh_palette();
        self.grid_dirty = true;
    }

    pub fn set_tab(&mut self, tab: PaletteTab) {
        self.remember(self.active_tab, self.selected_palette);
        self.active_tab = tab;
        self.refresh_palette();
    }

    /// Make `(tab, index)` the brush, remembering the old one for the swap key.
    pub fn select_brush(&mut self, tab: PaletteTab, index: usize) {
        let current = (self.active_tab, self.selected_palette);
        if current == (tab, index) {
            return;
        }
        self.previous_brush = Some(current);
        if tab != self.active_tab {
            self.set_tab(tab);
        }
        self.selected_palette = index.min(self.palette_items.len().saturating_sub(1));
        self.remember(tab, self.selected_palette);
        self.palette_dirty = true;
    }

    pub fn selected_item(&self) -> Option<&PaletteItem> {
        self.palette_items.get(self.selected_palette)
    }

    /// The brush at `(tab, index)` in the catalog.
    pub fn catalog_item(&self, tab: PaletteTab, index: usize) -> Option<&PaletteItem> {
        self.tab_items(tab).get(index)
    }

    /// Every brush in `tab`.
    pub fn tab_items(&self, tab: PaletteTab) -> &[PaletteItem] {
        self.catalog.get(tab.index()).map_or(&[], Vec::as_slice)
    }

    /// The selection `tab` had when last left.
    pub fn remembered(&self, tab: PaletteTab) -> usize {
        self.tab_selection.get(tab.index()).copied().unwrap_or(0)
    }

    fn remember(&mut self, tab: PaletteTab, index: usize) {
        if let Some(slot) = self.tab_selection.get_mut(tab.index()) {
            *slot = index;
        }
    }

    pub const fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.width as i32 && y < self.height as i32
    }

    // ── Undo ─────────────────────────────────────────────────────────────────

    /// Start an undo step of its own for a one-off edit (a house, a generated map).
    pub fn checkpoint(&mut self) {
        self.stroke_open = false;
        self.history
            .checkpoint(&self.tiles, &self.placements, &self.houses);
    }

    /// Start an undo step unless one is already open for this stroke.
    pub fn begin_stroke(&mut self) {
        if !self.stroke_open {
            self.history
                .checkpoint(&self.tiles, &self.placements, &self.houses);
            self.stroke_open = true;
        }
    }

    /// Undo can restore a map of another size (a generated one replaced it).
    fn after_restore(&mut self) {
        self.height = self.tiles.len();
        self.width = self.tiles.first().map_or(0, Vec::len);
        self.cursor = (
            self.cursor.0.clamp(0, (self.width as i32 - 1).max(0)),
            self.cursor.1.clamp(0, (self.height as i32 - 1).max(0)),
        );
        self.grid_dirty = true;
    }

    pub fn undo(&mut self) {
        self.stroke_open = false;
        if self
            .history
            .undo(&mut self.tiles, &mut self.placements, &mut self.houses)
        {
            self.after_restore();
            self.status = "undo".into();
        } else {
            self.status = "nothing to undo".into();
        }
    }

    pub fn redo(&mut self) {
        self.stroke_open = false;
        if self
            .history
            .redo(&mut self.tiles, &mut self.placements, &mut self.houses)
        {
            self.after_restore();
            self.status = "redo".into();
        } else {
            self.status = "nothing to redo".into();
        }
    }
}

/// Every tab's brushes, in `PaletteTab::all` order.
fn scan_catalog(houses: &BTreeMap<String, HouseDef>) -> Vec<Vec<PaletteItem>> {
    PaletteTab::all()
        .iter()
        .map(|tab| match tab {
            PaletteTab::Special => special_items(),
            PaletteTab::House => house_items(houses),
            _ => scan_defs_for_tab(tab),
        })
        .collect()
}

fn house_items(houses: &BTreeMap<String, HouseDef>) -> Vec<PaletteItem> {
    houses
        .keys()
        .map(|name| PaletteItem::House { name: name.clone() })
        .collect()
}

fn special_items() -> Vec<PaletteItem> {
    vec![
        PaletteItem::Special {
            label: "Floor",
            tile_value: TILE_SPECIAL_FLOOR,
        },
        PaletteItem::Special {
            label: "Wall (all)",
            tile_value: TILE_WALL_ALL,
        },
        PaletteItem::Special {
            label: "Wall (player)",
            tile_value: TILE_WALL_PLAYER,
        },
        PaletteItem::Special {
            label: "Wall (alien)",
            tile_value: TILE_WALL_ALIEN,
        },
        PaletteItem::Special {
            label: "Void",
            tile_value: TILE_VOID,
        },
        PaletteItem::Special {
            label: "Alien Spawn",
            tile_value: TILE_ALIEN_SPAWN,
        },
        PaletteItem::Special {
            label: "Alien Goal",
            tile_value: TILE_ALIEN_GOAL,
        },
        PaletteItem::Special {
            label: "Player Spawn",
            tile_value: TILE_PLAYER_SPAWN,
        },
    ]
}

impl MapEditorState {
    pub fn place_at(&mut self, x: i32, y: i32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let (ux, uy) = (x as usize, y as usize);

        // Resolve what to place before taking mutable borrows.
        let action = match self.palette_items.get(self.selected_palette) {
            Some(PaletteItem::Special { tile_value, .. }) => Some((*tile_value, None::<String>)),
            Some(PaletteItem::Def { path, .. }) => Some((TILE_SPECIAL_FLOOR, Some(path.clone()))),
            Some(PaletteItem::House { name }) => {
                let name = name.clone();
                self.place_house(name, x, y);
                return;
            }
            None => None,
        };

        if let Some((tile_v, maybe_path)) = action {
            let Some(row) = self.tiles.get_mut(uy) else {
                return;
            };
            let Some(cell) = row.get_mut(ux) else { return };
            *cell = tile_v;
            if let Some(path) = maybe_path {
                let rot = self.rotation_steps;
                self.placements.retain(|p| !(p.x == x && p.y == y));
                self.placements.push(TilePlacement {
                    x,
                    y,
                    def_path: path,
                    rotation_steps: rot,
                    id: String::new(),
                });
            }
            self.grid_dirty = true;
        }
    }

    /// Erase both tile value and any placement at (x, y).
    pub fn erase_at(&mut self, x: i32, y: i32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        if let Some(cell) = self
            .tiles
            .get_mut(y as usize)
            .and_then(|row| row.get_mut(x as usize))
        {
            *cell = 0;
        }
        self.placements.retain(|p| !(p.x == x && p.y == y));
        self.remove_houses_where(|cells| cells.contains(&(x, y)));
        self.grid_dirty = true;
    }

    /// The house brush's quarter turns: the brush rotation, in 90 degree steps.
    pub const fn house_turns(&self) -> u8 {
        self.rotation_steps / 2
    }

    /// The house `placement` as it stands in the map: walls, doors, windows and floor.
    /// `None` when the house is not in `assets/houses`.
    pub fn resolve_placed(&self, placement: &HousePlacement) -> Option<HouseResolveResult> {
        self.house_library
            .get(&placement.house)
            .map(|def| def.resolve_placed(placement, &self.house_wall_def))
    }

    /// Every tile `placement` covers.
    pub fn house_cells(&self, placement: &HousePlacement) -> Vec<(i32, i32)> {
        self.resolve_placed(placement).map_or_else(Vec::new, |r| {
            r.floor_cells
                .into_iter()
                .chain(r.wall_cells.iter().map(|c| (c.x, c.y)))
                .collect()
        })
    }

    /// The house the brush would place with its top-left tile at `(x, y)`.
    pub fn house_brush_at(&self, x: i32, y: i32) -> Option<HousePlacement> {
        match self.selected_item()? {
            PaletteItem::House { name } => Some(HousePlacement {
                house: name.clone(),
                x,
                y,
                turns: self.house_turns(),
            }),
            _ => None,
        }
    }

    /// Put a house with its top-left tile at `(x, y)`, replacing any it overlaps (so a
    /// drag with the house brush moves it along).
    fn place_house(&mut self, name: String, x: i32, y: i32) {
        let placement = HousePlacement {
            house: name,
            x,
            y,
            turns: self.house_turns(),
        };
        if self.houses.contains(&placement) {
            return;
        }
        let cells = self.house_cells(&placement);
        self.remove_houses_where(|other| other.iter().any(|c| cells.contains(c)));
        self.status = format!("placed house {}", placement.house);
        self.houses.push(placement);
        self.grid_dirty = true;
    }

    /// Drop every house whose tiles match `pred`.
    fn remove_houses_where(&mut self, pred: impl Fn(&[(i32, i32)]) -> bool) {
        let keep: Vec<bool> = self
            .houses
            .iter()
            .map(|h| !pred(&self.house_cells(h)))
            .collect();
        let mut keep = keep.into_iter();
        self.houses.retain(|_| keep.next().unwrap_or(true));
    }

    /// The house covering `(x, y)`, the latest placed first.
    pub fn house_at(&self, x: i32, y: i32) -> Option<&HousePlacement> {
        self.houses
            .iter()
            .rev()
            .find(|h| self.house_cells(h).contains(&(x, y)))
    }

    pub fn add_wave(&mut self) {
        let enemy_def = self
            .enemy_defs
            .get(self.selected_enemy)
            .map_or_default(|(path, _)| path.clone());
        self.waves.push(WaveDef {
            enemy_def,
            ..WaveDef::default()
        });
        self.waves_dirty = true;
    }

    pub fn remove_wave(&mut self, index: usize) {
        if index < self.waves.len() {
            self.waves.remove(index);
            self.waves_dirty = true;
        }
    }

    /// Adds a click as the next node of the in-progress House polygon. A click landing on
    /// the first node (with at least 3 nodes already placed) closes and resolves the
    /// polygon instead of adding a degenerate node. Every node after the first is snapped
    /// onto a horizontal or vertical line from the previous node, so the resulting polygon
    /// is always rectilinear (an L-shape, T-shape, etc. — not just a rectangle) and every
    /// wall segment lands on one of `procgen`'s four cardinal facings.
    pub fn house_add_point(&mut self, x: i32, y: i32) {
        if let Some(&first) = self.house_points.first()
            && self.house_points.len() >= 3
            && (x, y) == first
        {
            self.finish_house_polygon();
            return;
        }
        let point = match self.house_points.last() {
            Some(&(lx, ly)) => {
                if (x - lx).abs() >= (y - ly).abs() {
                    (x, ly)
                } else {
                    (lx, y)
                }
            }
            None => (x, y),
        };
        // Snapping can produce a no-op point (click landed back on the last node); skip it.
        if self.house_points.last() != Some(&point) {
            self.house_points.push(point);
        }
    }

    /// Resolves the in-progress polygon into a house via `crate::map::procgen` and stamps
    /// it into the grid. No-ops (and clears) if fewer than 3 nodes were placed.
    pub fn finish_house_polygon(&mut self) {
        if self.house_points.len() >= 3 {
            self.checkpoint();
            let polygon = Polygon {
                points: self.house_points.clone(),
            };
            let spec = HouseSpec::new(self.house_wall_def.clone());
            let result = resolve_house(&polygon, &spec);
            apply_house(
                &result,
                &spec,
                self.width,
                self.height,
                &mut self.tiles,
                &mut self.placements,
            );
            self.grid_dirty = true;
        }
        self.house_points.clear();
    }

    /// Discards the in-progress House polygon without stamping anything.
    pub fn cancel_house_polygon(&mut self) {
        self.house_points.clear();
    }

    /// Rotate the brush by one 45 degree step (90 for a house), backwards with `back`.
    pub fn rotate_brush(&mut self, back: bool) {
        let step = if matches!(self.selected_item(), Some(PaletteItem::House { .. })) {
            2
        } else {
            1
        };
        self.rotation_steps = if back {
            (self.rotation_steps + 8 - step) % 8
        } else {
            (self.rotation_steps + step) % 8
        };
        self.palette_dirty = true; // refresh label with new rotation angle
    }

    pub fn to_map_file(&self) -> MapFile {
        MapFile {
            name: self.title.clone(),
            generated: false,
            seed: 0,
            map_width: self.width,
            map_height: self.height,
            tiles: self.tiles.clone(),
            storeys: self.storeys.clone(),
            elevation: self.elevation.clone(),
            roads: self.roads.clone(),
            buildings: self.buildings.clone(),
            decorations: Vec::new(),
            placements: self.placements.clone(),
            houses: self.houses.clone(),
            waves: self.waves.clone(),
            stories: self.stories.clone(),
            loot: self.loot.clone(),
            escape_limit: self.level_rules.0,
            weapons: self.level_rules.1.clone(),
            coins: self.level_rules.2,
            generator: MapGenerator::default(),
            infestation: self.infestation.clone(),
            ride: self.ride.clone(),
            zones: self.zones.clone(),
            townsfolk: None,
            // The map editor edits whole maps, not levels on a base map.
            base: String::new(),
            region: None,
            markers: Vec::new(),
        }
    }

    /// Write the map as `.map` text, the format the levels are kept in, and say how it
    /// went in the status line. (`text_format` still reads and writes `.ron`; it is just
    /// not what the editor saves.)
    pub fn save(&mut self) {
        let map = self.to_map_file();
        let path = format!("assets/maps/{}.{}", self.map_name, text_format::EXTENSION);
        let written = std::fs::create_dir_all("assets/maps")
            .map_err(|e| e.to_string())
            .and_then(|()| text_format::write_map_file(&path, &map));
        self.status = match written {
            Ok(()) => {
                bevy::log::info!("Map saved to {path}");
                format!("saved {path}")
            }
            Err(e) => format!("save failed: {e}"),
        };
    }

    pub fn load_from_map_file(&mut self, map: MapFile) {
        self.checkpoint();
        self.title = map.name;
        self.width = map.map_width;
        self.height = map.map_height;
        self.tiles = map.tiles;
        self.placements = map.placements;
        self.houses = map.houses;
        self.waves = map.waves;
        self.storeys = map.storeys;
        self.elevation = map.elevation;
        self.roads = map.roads;
        self.buildings = map.buildings;
        self.stories = map.stories;
        self.loot = map.loot;
        self.level_rules = (map.escape_limit, map.weapons, map.coins);
        self.infestation = map.infestation;
        self.ride = map.ride;
        self.zones = map.zones;
        self.cursor = (
            self.cursor.0.clamp(0, self.width as i32 - 1),
            self.cursor.1.clamp(0, self.height as i32 - 1),
        );
        self.grid_dirty = true;
        self.waves_dirty = true;
    }
}

pub fn scan_enemy_defs() -> Vec<(String, String)> {
    let dir = std::path::Path::new("assets/defs");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut items: Vec<(String, String)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()?.to_str()? != "ron" {
                return None;
            }
            let text = std::fs::read_to_string(&p).ok()?;
            let def: AssetDefinition = ron::from_str(&text).ok()?;
            if !matches!(def.model_type, ModelType::Enemy(_)) {
                return None;
            }
            let name = p.file_stem()?.to_str()?.to_string();
            let path = p.to_string_lossy().replace('\\', "/");
            Some((path, name))
        })
        .collect();
    items.sort_by(|a, b| a.1.cmp(&b.1));
    items
}

fn scan_defs_for_tab(tab: &PaletteTab) -> Vec<PaletteItem> {
    let dir = std::path::Path::new("assets/defs");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut items: Vec<PaletteItem> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()?.to_str()? != "ron" {
                return None;
            }
            let text = std::fs::read_to_string(&p).ok()?;
            let def: AssetDefinition = ron::from_str(&text).ok()?;
            let matches = match tab {
                PaletteTab::Terrain => matches!(def.model_type, ModelType::Terrain(_)),
                PaletteTab::Tower => matches!(def.model_type, ModelType::Tower(_)),
                PaletteTab::Item => matches!(def.model_type, ModelType::Item(_)),
                PaletteTab::Enemy => matches!(def.model_type, ModelType::Enemy(_)),
                PaletteTab::House | PaletteTab::Special => false,
            };
            if !matches {
                return None;
            }
            let mut name = p.file_stem()?.to_str()?.to_string();
            // Say what a pickup does, so "Medkit" vs "Medkit [+25 HP]" is visible at a glance.
            if let ModelType::Item(props) = &def.model_type
                && props.kind.is_pickup()
            {
                name = format!("{name} [{}]", props.kind.label());
            }
            Some(PaletteItem::Def {
                path: p.to_string_lossy().replace('\\', "/"),
                name,
            })
        })
        .collect();
    items.sort_by(|a, b| a.display_name().cmp(b.display_name()));
    items
}
