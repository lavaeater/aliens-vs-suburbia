//! Def-driven enemies: the model, stats and animation graph of an alien come from an
//! `Enemy`-typed `assets/defs/*.ron` named by the wave.
//!
//! `spawn_aliens` asks [`EnemyDefCache`] for the def and its asset handles, applies
//! `EnemyProps` to the components the AI already uses, and tags the entity with
//! [`EnemyDef`]. Animation graphs are per def: [`build_enemy_anim_graphs`] builds one into
//! `AnimationStore` under the def path as the group name once the GLTF is loaded, the same
//! way `build_player_anim_graph` does for the player. [`RangedAttack`] is the one new
//! behaviour: shoot the nearest player in range and line of sight while walking.

use std::collections::HashMap;

use crate::physics::prelude::{Position, SpatialQuery, SpatialQueryFilter};
use bevy::gltf::{Gltf, GltfAssetLabel, GltfNode};
use bevy::prelude::*;
use bevy::world_serialization::WorldAsset;

use crate::alien::components::general::Alien;
use crate::animation::animation_plugin::{AnimationKey, AnimationStore, CurrentAnimationKey};
use crate::assets::asset_definition::{
    AssetDefinition, EnemyAttack, EnemyProps, EnemyTrait, ModelType,
};
use crate::general::components::{CollisionLayer, Health};
use crate::general::damage::ApplyDamage;
use crate::general::events::map_events::LoadMap;
use crate::gore::components::{DamageKind, Ephemeral};
use crate::model_settings::plugin::build_graph;
use crate::player::components::{Player, PlayerDead};

/// What a wave without an `enemy:` sends: the built-in alien (`EnemyKind::BUILT_IN`).
pub const DEFAULT_ENEMY_DEF: &str = "defs/clatter_mouth.ron";

/// A loaded enemy def with the handles spawning needs.
pub struct LoadedEnemyDef {
    pub def: AssetDefinition,
    /// The `ModelType::Enemy` payload of `def`, extracted at load time so that holding a
    /// `LoadedEnemyDef` is itself the proof that the def is an enemy def.
    pub props: EnemyProps,
    pub scene: Handle<WorldAsset>,
    pub gltf: Handle<Gltf>,
}

/// A loaded def of any kind that is spawned as an animated creature (the infestation's
/// neighbours, from character defs).
pub struct LoadedCreatureDef {
    pub def: AssetDefinition,
    pub scene: Handle<WorldAsset>,
    pub gltf: Handle<Gltf>,
}

/// Enemy defs by path, loaded on first use; `creatures` holds other defs spawned the
/// same way (animation graph under the def path).
#[derive(Resource, Default)]
pub struct EnemyDefCache(
    pub HashMap<String, LoadedEnemyDef>,
    pub HashMap<String, LoadedCreatureDef>,
);

impl EnemyDefCache {
    pub fn get_or_load(
        &mut self,
        path: &str,
        asset_server: &AssetServer,
    ) -> Option<&LoadedEnemyDef> {
        if !self.0.contains_key(path) {
            let def = AssetDefinition::load_from_def_path(path)?;
            let ModelType::Enemy(props) = &def.model_type else {
                warn!("{path} is not an Enemy def");
                return None;
            };
            let props = props.clone();
            let scene =
                asset_server.load(GltfAssetLabel::Scene(0).from_asset(def.model_path.clone()));
            let gltf = asset_server.load(def.model_path.clone());
            self.0.insert(
                path.to_string(),
                LoadedEnemyDef {
                    def,
                    props,
                    scene,
                    gltf,
                },
            );
        }
        self.0.get(path)
    }

    /// Any def, for a creature that is not an enemy. `None` if it cannot be read.
    pub fn get_or_load_creature(
        &mut self,
        path: &str,
        asset_server: &AssetServer,
    ) -> Option<&LoadedCreatureDef> {
        if !self.1.contains_key(path) {
            let def = AssetDefinition::load_from_def_path(path)?;
            let scene =
                asset_server.load(GltfAssetLabel::Scene(0).from_asset(def.model_path.clone()));
            let gltf = asset_server.load(def.model_path.clone());
            self.1
                .insert(path.to_string(), LoadedCreatureDef { def, scene, gltf });
        }
        self.1.get(path)
    }

    /// Every loaded def with its model: path, def, GLTF.
    fn models(&self) -> impl Iterator<Item = (&String, &AssetDefinition, &Handle<Gltf>)> {
        self.0
            .iter()
            .map(|(path, l)| (path, &l.def, &l.gltf))
            .chain(self.1.iter().map(|(path, l)| (path, &l.def, &l.gltf)))
    }

    fn contains(&self, path: &str) -> bool {
        self.0.contains_key(path) || self.1.contains_key(path)
    }
}

/// Start loading a level's monsters with the level, so the first of each kind doesn't walk
/// in before its model is there.
pub fn preload_enemy_defs(
    mut loads: MessageReader<LoadMap>,
    mut cache: ResMut<EnemyDefCache>,
    asset_server: Res<AssetServer>,
) {
    for load in loads.read() {
        for wave in &load.map.waves {
            let path = if wave.enemy_def.is_empty() {
                DEFAULT_ENEMY_DEF
            } else {
                &wave.enemy_def
            };
            let called: Vec<String> =
                cache
                    .get_or_load(path, &asset_server)
                    .map_or_default(|loaded| {
                        let summoned = |t: &EnemyTrait| match t {
                            EnemyTrait::Summon { def, .. } | EnemyTrait::Split { def } => Some(def.clone()),
                            _ => None,
                        };
                        loaded.props.traits.iter().filter_map(summoned).collect()
                    });
            for path in called {
                cache.get_or_load(&path, &asset_server);
            }
        }
    }
}

/// An alien spawned from a def; its animation group (`CurrentAnimationKey::group`) is the
/// def path.
#[derive(Component, Debug, Clone)]
pub struct EnemyDef;

/// Fires at the nearest player in range while walking.
#[derive(Component, Debug, Clone)]
pub struct RangedAttack {
    pub damage: i32,
    pub range: f32,
    pub shot_interval: f32,
    pub cooldown: f32,
}

impl RangedAttack {
    pub fn from_attack(attack: &EnemyAttack) -> Option<Self> {
        match attack {
            EnemyAttack::Melee => None,
            EnemyAttack::Ranged {
                damage,
                range,
                fire_rate_per_minute,
            } => Some(Self {
                damage: *damage,
                range: *range,
                shot_interval: if *fire_rate_per_minute > 0.0 {
                    60.0 / fire_rate_per_minute
                } else {
                    2.0
                },
                cooldown: 1.0,
            }),
        }
    }
}

/// Build (once) the animation graph for every enemy (and creature) def in play and hand
/// it to whatever is animated from it (its `CurrentAnimationKey` group is the def path).
/// Waits for the GLTF; catches models whose `AnimationPlayer` appeared before the graph
/// existed.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn build_enemy_anim_graphs(
    cache: Res<EnemyDefCache>,
    gltf_assets: Res<Assets<Gltf>>,
    gltf_nodes: Res<Assets<GltfNode>>,
    asset_server: Res<AssetServer>,
    anim_store: Option<ResMut<AnimationStore>>,
    mut animation_graphs: ResMut<Assets<AnimationGraph>>,
    mut variants: ResMut<CreatureGraphs>,
    animated: Query<&CurrentAnimationKey>,
    parents: Query<&ChildOf>,
    mut unbound: Query<(Entity, &mut AnimationPlayer), Without<AnimationGraphHandle>>,
    mut commands: Commands,
) {
    let Some(mut store) = anim_store else { return };

    for (path, def, gltf) in cache.models() {
        if store.graphs.contains_key(path) {
            continue;
        }
        let Some(gltf) = gltf_assets.get(gltf) else {
            continue;
        };
        let mut extra = Vec::new();
        let mut waiting = false;
        for source in &def.animation_sources {
            let handle: Handle<Gltf> = asset_server.load(source.clone());
            if let Some(g) = gltf_assets.get(&handle) {
                extra.push((source, g));
            } else {
                waiting = true;
                break;
            }
        }
        if waiting {
            continue;
        }
        let (graph, anims, strides) = build_graph(Some(def), None, gltf, &gltf_nodes, &extra);
        let mut singles = HashMap::new();
        for key in [AnimationKey::Walk, AnimationKey::Punch, AnimationKey::Idle] {
            if let Some(&[node]) = anims.get(&key).map(Vec::as_slice) {
                let single = single_clip_graph(&graph, node);
                singles.insert(node, animation_graphs.add(single));
            }
        }
        let handle = animation_graphs.add(graph);
        let index = variants.groups.len();
        for graph in singles.values().chain([&handle]) {
            variants.lookup.insert(graph.id(), index);
        }
        variants.groups.push((handle.clone(), singles));
        store.strides.insert(path.clone(), strides);
        store.anims.insert(path.clone(), anims);
        store.graphs.insert(path.clone(), handle);
        info!("animation graph built for {path}");
    }

    // Late binding: models already animated but without a graph (spawned before it existed).
    for (anim_entity, mut player) in &mut unbound {
        let Some(key) = std::iter::once(anim_entity)
            .chain(parents.iter_ancestors(anim_entity))
            .find_map(|e| animated.get(e).ok())
        else {
            continue;
        };
        if !cache.contains(&key.group) {
            continue;
        }
        let Some(graph_handle) = store.graphs.get(&key.group) else {
            continue;
        };
        commands
            .entity(anim_entity)
            .try_insert(AnimationGraphHandle(graph_handle.clone()));
        store.play(&key.group, key.key, &mut player, 0.0);
    }
}

// Bevy walks all connected clip nodes per bone, even when only one is playing.
// Keep the original indices for seeks, masks, events and transitions. Only the
// root edges change, so switching graphs never restarts the AnimationPlayer.
fn single_clip_graph(full: &AnimationGraph, node: AnimationNodeIndex) -> AnimationGraph {
    let mut graph = full.clone();
    graph.graph.clear_edges();
    graph.add_edge(graph.root, node);
    graph
}

type SingleClips = HashMap<AnimationNodeIndex, Handle<AnimationGraph>>;

#[derive(Resource, Default)]
pub struct CreatureGraphs {
    lookup: HashMap<AssetId<AnimationGraph>, usize>,
    groups: Vec<(Handle<AnimationGraph>, SingleClips)>,
}

pub fn select_creature_graph(
    variants: Res<CreatureGraphs>,
    mut players: Query<(&AnimationPlayer, &mut AnimationGraphHandle)>,
) {
    for (player, mut current) in &mut players {
        let Some(&index) = variants.lookup.get(&current.0.id()) else {
            continue;
        };
        let (full, singles) = &variants.groups[index];
        let mut active = player.playing_animations();
        let next = match (active.next(), active.next()) {
            (Some((node, _)), None) => singles.get(node).unwrap_or(full),
            _ => full,
        };
        if current.0 != *next {
            current.0 = next.clone();
        }
    }
}

/// Ranged aliens shoot the nearest living player within range and line of sight.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn ranged_attacks(
    time: Res<Time>,
    spatial: SpatialQuery,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut shooters: Query<(Entity, &Position, &mut RangedAttack), With<Alien>>,
    players: Query<(Entity, &Position), (With<Player>, With<Health>, Without<PlayerDead>)>,
    mut damage_mw: MessageWriter<ApplyDamage>,
) {
    let walls = SpatialQueryFilter::from_mask([CollisionLayer::ImpassableAll]);
    let dt = time.delta_secs();
    for (alien, alien_pos, mut attack) in shooters.iter_mut() {
        attack.cooldown -= dt;
        if attack.cooldown > 0.0 {
            continue;
        }
        let Some((player, player_pos)) = players
            .iter()
            .filter(|(_, p)| p.0.distance(alien_pos.0) <= attack.range)
            .min_by(|(_, a), (_, b)| {
                a.0.distance_squared(alien_pos.0)
                    .total_cmp(&b.0.distance_squared(alien_pos.0))
            })
        else {
            continue;
        };
        let from = alien_pos.0 + Vec3::Y * 0.5;
        let to = player_pos.0 + Vec3::Y * 0.4;
        let delta = to - from;
        let Ok(dir) = Dir3::new(delta) else { continue };
        if spatial
            .cast_ray(from, dir, delta.length(), true, &walls)
            .is_some()
        {
            continue; // wall in the way
        }
        attack.cooldown = attack.shot_interval;
        damage_mw.write(
            ApplyDamage::at(player, attack.damage, DamageKind::Ballistic, to)
                .from(alien)
                .along(delta),
        );

        // A thin green streak so the player can see where it came from.
        let mat = materials.add(StandardMaterial {
            base_color: Color::srgb(0.4, 1.0, 0.4),
            emissive: LinearRgba::new(1.0, 4.0, 1.0, 1.0),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        });
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))),
            MeshMaterial3d(mat),
            Transform::from_translation(from + delta * 0.5)
                .looking_to(delta.normalize(), Vec3::Y)
                .with_scale(Vec3::new(0.03, 0.03, delta.length())),
            Ephemeral::new(0.08),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_clip_preserves_node_and_clock_and_blends_use_full_graph() {
        let mut graph = AnimationGraph::new();
        let other = graph.add_clip(default(), 1., graph.root);
        let walk = graph.add_clip_with_mask(default(), 8, 1., graph.root);
        let single = single_clip_graph(&graph, walk);
        assert_eq!(
            single.graph.neighbors(single.root).collect::<Vec<_>>(),
            [walk]
        );
        assert_eq!(single.get(walk).unwrap().mask, 8);
        assert_eq!(graph.graph.edge_count(), 2);

        let mut assets = Assets::default();
        let full = assets.add(graph);
        let fast = assets.add(single);
        let mut app = App::new();
        app.insert_resource(CreatureGraphs {
            lookup: HashMap::from([(full.id(), 0), (fast.id(), 0)]),
            groups: vec![(full.clone(), HashMap::from([(walk, fast.clone())]))],
        })
        .add_systems(Update, select_creature_graph);
        let mut player = AnimationPlayer::default();
        player.play(walk).set_seek_time(0.75).set_speed(-1.);
        let e = app
            .world_mut()
            .spawn((player, AnimationGraphHandle(full.clone())))
            .id();
        app.update();
        assert_eq!(app.world().get::<AnimationGraphHandle>(e).unwrap().0, fast);
        app.world_mut()
            .get_mut::<AnimationPlayer>(e)
            .unwrap()
            .play(other);
        app.update();
        assert_eq!(app.world().get::<AnimationGraphHandle>(e).unwrap().0, full);
        let active = app
            .world()
            .get::<AnimationPlayer>(e)
            .unwrap()
            .animation(walk)
            .unwrap();
        assert_eq!((active.seek_time(), active.speed()), (0.75, -1.));
    }

    #[test]
    fn the_default_enemy_is_an_enemy_def() {
        let def = AssetDefinition::load_from_def_path(DEFAULT_ENEMY_DEF).expect("the def");
        assert!(matches!(def.model_type, ModelType::Enemy(_)));
    }

    #[test]
    fn melee_enemies_have_no_ranged_component() {
        assert!(RangedAttack::from_attack(&EnemyAttack::Melee).is_none());
    }

    #[test]
    fn ranged_interval_comes_from_fire_rate() {
        let r = RangedAttack::from_attack(&EnemyAttack::Ranged {
            damage: 8,
            range: 9.0,
            fire_rate_per_minute: 30.0,
        })
        .unwrap();
        assert!((r.shot_interval - 2.0).abs() < 1e-6);
        assert_eq!(r.damage, 8);
    }
}
