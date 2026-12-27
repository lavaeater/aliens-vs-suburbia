use crate::game_state::GameState;
use crate::general::components::map_components::Floor;
use crate::map::streaming::Foliage;
use crate::model_settings::plugin::PlayerAssetDef;
use crate::player::components::{WEAPON_NODES, WeaponsHidden};
use crate::player::systems::abilities::{
    AbilityInput, activate_ability, tick_ability_flash, tick_cooldowns, tick_whirlwind,
};
use crate::player::systems::arm_ik::{
    HandAlignEnabled, align_sights, solve_weapon_arms, toggle_hand_align,
};
use crate::player::systems::auto_aim::{auto_aim, debug_gizmos};
use crate::player::systems::death_revive::{
    RespawnQueue, check_team_wipe, choose_respawn_anchor, detect_player_death,
    player_revive_system, reset_respawn_queue, tick_bleed_out, tick_respawns,
};
use crate::player::systems::equip::{equip_pending_weapons, keep_weapons_snapped};
use crate::player::systems::leg_ik::{
    GaitReadout, GaitSettings, LegIkEnabled, apply_leg_ik, resolve_legs, toggle_leg_ik,
};
use crate::player::systems::loadout::{SwitchWeapon, switch_weapons};
use crate::player::systems::shoot::{ReloadRequest, aim_animation, shoot_weapons, tick_reloads};
use crate::player::systems::spawn_players::{fix_scene_transform, spawn_players};
use crate::player::systems::torso_twist::{
    TorsoTwistEnabled, apply_torso_twist, resolve_twist_bones, toggle_torso_twist,
};
use crate::player::systems::weapon_aim::aim_weapons;
use crate::retro::LookMode;
use crate::retro::mode::{OccludesOutlines, OutlineLook};
use crate::retro::wash::WashLook;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use bevy::world_serialization::{WorldAssetRoot, WorldInstance};
use bevy_mod_outline::{
    AsyncWorldInheritOutline, AutoGenerateOutlineNormalsPlugin, InheritOutline, OutlineMode,
    OutlinePlugin, OutlineStencil, OutlineStencilEnabled, OutlineVolume,
};

#[derive(Default)]
pub struct PlayerPlugin {
    pub with_debug: bool,
}

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        if self.with_debug {
            app.add_systems(Update, debug_gizmos.run_if(in_state(GameState::InGame)));
        }
        app.init_resource::<RespawnQueue>()
            .add_systems(OnEnter(GameState::InGame), reset_respawn_queue)
            .add_message::<ReloadRequest>()
            .add_message::<SwitchWeapon>()
            .init_resource::<AbilityInput>()
            .init_resource::<TorsoTwistEnabled>()
            .init_resource::<HandAlignEnabled>()
            .init_resource::<LegIkEnabled>()
            .insert_resource(GaitSettings::load())
            .init_resource::<GaitReadout>()
            // The twist must land after the animation has posed the skeleton and before
            // the pose is propagated -- see torso_twist.rs.
            .add_systems(
                PostUpdate,
                // Strictly ordered: the twist poses the shoulders, `aim_weapons` places the
                // gun from one of them, and the arms are then solved onto the placed gun.
                // The legs are last and independent: they read the character's world
                // position, which none of the upper-body work touches.
                (
                    apply_torso_twist,
                    aim_weapons,
                    solve_weapon_arms,
                    align_sights,
                    apply_leg_ik,
                )
                    .chain()
                    .after(bevy::app::AnimationSystems)
                    .before(TransformSystems::Propagate)
                    .run_if(in_state(GameState::InGame)),
            )
            .add_plugins((
                crate::player::systems::muzzle_flash::MuzzleFlashPlugin,
                crate::player::systems::flamethrower::FlamethrowerPlugin,
                OutlinePlugin::EXTRUDE_VERTEX,
                AutoGenerateOutlineNormalsPlugin::default(),
            ))
            .add_systems(
                Update,
                (
                    auto_outline_scenes
                        .run_if(not(resource_exists::<crate::plain_look::PlainLook>)),
                    outline_enemy_meshes.after(auto_outline_scenes),
                    sync_outline_with_visibility.after(outline_enemy_meshes),
                    retune_outlines.run_if(
                        resource_changed::<OutlineLook>
                            .or_else(resource_changed::<LookMode>)
                            .or_else(resource_changed::<WashLook>),
                    ),
                    restencil_walls.run_if(resource_changed::<OutlineLook>),
                ),
            )
            .add_observer(stencil_wall)
            // The aim's height, after this frame's aim and before the shots that use it.
            .add_systems(
                Update,
                crate::player::systems::aim_level::level_aims
                    .after(auto_aim)
                    .before(shoot_weapons)
                    .run_if(in_state(GameState::InGame)),
            )
            .add_systems(
                Update,
                (
                    // The campaign intro keeps the players back until they are down the ropes.
                    spawn_players.run_if(not(crate::intro::holding_players)),
                    switch_weapons,
                    equip_pending_weapons,
                    keep_weapons_snapped,
                    aim_animation,
                    shoot_weapons,
                    tick_reloads,
                    fix_scene_transform,
                    auto_aim,
                    hide_player_weapon_nodes,
                    detect_player_death,
                    player_revive_system,
                    tick_bleed_out,
                    choose_respawn_anchor,
                    tick_respawns,
                    check_team_wipe.run_if(crate::character_editor::state::in_normal_game),
                    crate::player::systems::flashlight::give_flashlights,
                )
                    .run_if(in_state(GameState::InGame)),
            )
            // After propagation, from where the player really is this frame; the light sets
            // its own `GlobalTransform` (flashlight.rs). Before Bevy's light bounds, which read
            // that transform and would otherwise race the despawn of a flashlight whose player
            // is gone (an editor model swap panicked inserting bounds on the despawned light).
            .add_systems(
                PostUpdate,
                (
                    crate::player::systems::flashlight::update_flashlights,
                    crate::player::systems::player_ring::update_rings,
                )
                    .after(TransformSystems::Propagate)
                    .before(bevy::light::SimulationLightSystems::UpdateBounds)
                    .run_if(in_state(GameState::InGame)),
            )
            // Not in the character editor, where it would sit in the way of the model.
            .add_systems(
                Update,
                crate::player::systems::player_ring::give_rings
                    .run_if(in_state(GameState::InGame))
                    .run_if(crate::character_editor::state::in_normal_game),
            )
            .add_systems(
                Update,
                (
                    tick_cooldowns,
                    activate_ability,
                    tick_whirlwind,
                    tick_ability_flash,
                    reset_ability_input,
                    resolve_twist_bones,
                    toggle_torso_twist,
                    toggle_hand_align,
                    resolve_legs,
                    toggle_leg_ik,
                )
                    .run_if(in_state(GameState::InGame)),
            );
    }
}

fn reset_ability_input(mut input: ResMut<AbilityInput>) {
    input.pressed = false;
}

#[allow(clippy::type_complexity)]
fn auto_outline_scenes(
    enemies: Query<(), With<crate::alien::enemy_defs::EnemyDef>>,
    mut commands: Commands,
    look: Option<Res<OutlineLook>>,
    mode: Option<Res<LookMode>>,
    wash: Option<Res<WashLook>>,
    query: Query<
        Entity,
        (
            With<WorldAssetRoot>,
            Without<AsyncWorldInheritOutline>,
            Without<EnemyOutline>,
            Without<Floor>,
            Without<Foliage>,
        ),
    >,
) {
    let (width, colour) = outline_style(look.as_deref(), mode.as_deref(), wash.as_deref());
    for entity in query.iter() {
        // `try_insert`, not `insert`: a scene root can be despawned between this system
        // queueing the command and the buffers being applied — the character editor's model swap
        // does exactly that on the frame it changes character — and a plain `insert` on a
        // despawned entity is a hard error that takes the app down.
        commands.entity(entity).try_insert(OutlineVolume {
            visible: width > 0.0,
            width,
            colour,
        });
        if enemies.contains(entity) {
            commands.entity(entity).try_insert(EnemyOutline);
        } else {
            commands
                .entity(entity)
                .try_insert(AsyncWorldInheritOutline::default());
        }
    }
}

#[derive(Component)]
struct EnemyOutline;

#[derive(Component)]
struct EnemyOutlineReady;

// Enemy rigs are immutable world instances. Only the paths from their meshes
// to the outline source need inherited state. Leave player equipment and other
// scenes on the plugin's dynamic path.
fn outline_enemy_meshes(
    mut commands: Commands,
    instances: Query<(Entity, &WorldInstance), (With<EnemyOutline>, Without<EnemyOutlineReady>)>,
    spawner: Res<WorldInstanceSpawner>,
    meshes: Query<(), With<Mesh3d>>,
    parents: Query<&ChildOf>,
) {
    for (root, instance) in &instances {
        if !spawner.instance_is_ready(**instance) {
            continue;
        }
        let mut paths = std::collections::HashSet::new();
        for mesh in spawner
            .iter_instance_entities(**instance)
            .filter(|e| meshes.contains(*e))
        {
            inherit_mesh_path(root, mesh, &parents, &mut paths, &mut commands);
        }
        commands.entity(root).try_insert(EnemyOutlineReady);
    }
}

fn inherit_mesh_path(
    root: Entity,
    mesh: Entity,
    parents: &Query<&ChildOf>,
    paths: &mut std::collections::HashSet<Entity>,
    commands: &mut Commands,
) {
    for e in std::iter::once(mesh).chain(parents.iter_ancestors(mesh)) {
        if e == root || !paths.insert(e) {
            break;
        }
        commands.entity(e).try_insert(InheritOutline);
    }
}

#[test]
fn outline_paths_include_mesh_ancestors_but_skip_unattached_bones() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    let root = world.spawn_empty().id();
    let joint = world.spawn(ChildOf(root)).id();
    let bone = world.spawn(ChildOf(joint)).id();
    let body = world.spawn(ChildOf(joint)).id();
    let eyes = world.spawn(ChildOf(joint)).id();
    world
        .run_system_once(move |parents: Query<&ChildOf>, mut commands: Commands| {
            let mut paths = std::collections::HashSet::new();
            for mesh in [body, eyes] {
                inherit_mesh_path(root, mesh, &parents, &mut paths, &mut commands);
            }
            assert_eq!(paths.len(), 3);
        })
        .unwrap();
    for e in [body, eyes, joint] {
        assert!(world.get::<InheritOutline>(e).is_some());
    }
    for e in [bone, root] {
        assert!(world.get::<InheritOutline>(e).is_none());
    }
}

/// The outline's width and colour in the current look (`OutlineLook::style`).
fn outline_style(
    look: Option<&OutlineLook>,
    mode: Option<&LookMode>,
    wash: Option<&WashLook>,
) -> (f32, Color) {
    let look = look.copied().unwrap_or_default();
    let mode = mode.copied().unwrap_or_default();
    let wash = wash.copied().unwrap_or_default();
    look.style(mode, &wash)
}

/// The F12 panel's outline width and the look's ink on every outline; 0 hides them.
fn retune_outlines(
    look: Res<OutlineLook>,
    mode: Res<LookMode>,
    wash: Res<WashLook>,
    noir: Option<Res<crate::retro::noir::Active>>,
    mut outlines: Query<(&mut OutlineVolume, Option<&Visibility>)>,
) {
    let (width, colour) = look.style(*mode, &wash);
    let width = noir
        .as_deref()
        .and_then(|a| a.0.as_ref())
        .map_or(width, |n| n.outline);
    for (mut outline, vis) in &mut outlines {
        let visible = width > 0.0 && !matches!(vis, Some(Visibility::Hidden));
        if (outline.width - width).abs() > f32::EPSILON
            || outline.visible != visible
            || outline.colour != colour
        {
            outline.width = width;
            outline.visible = visible;
            outline.colour = colour;
        }
    }
}

fn wall_stencil(look: Option<&OutlineLook>) -> OutlineStencil {
    let hide = look.copied().unwrap_or_default().hidden_by_walls;
    OutlineStencil {
        enabled: if hide {
            OutlineStencilEnabled::Always
        } else {
            OutlineStencilEnabled::Never
        },
        offset: 0.0,
    }
}

/// A wall or a house: a stencil in the outline pass, at its real depth (not flattened
/// like a model's), so outlines behind it are hidden. Outlines are drawn in a pass of
/// their own with its own depth, so without this a player's outline shows through.
fn stencil_wall(
    add: On<Add<OccludesOutlines>>,
    look: Option<Res<OutlineLook>>,
    mut commands: Commands,
) {
    commands
        .entity(add.event_target())
        .try_insert((wall_stencil(look.as_deref()), OutlineMode::ExtrudeReal));
}

fn restencil_walls(
    look: Res<OutlineLook>,
    mut walls: Query<&mut OutlineStencil, With<OccludesOutlines>>,
) {
    let want = wall_stencil(Some(&look));
    for mut stencil in &mut walls {
        if stencil.enabled != want.enabled {
            stencil.enabled = want.enabled;
        }
    }
}

/// Keeps outline rendering in sync with Visibility.
///
/// Two races to handle:
/// 1. Visibility::Hidden set first, InheritOutline added later by AsyncWorldInheritOutline.
/// 2. InheritOutline already present, Visibility::Hidden set later.
///
/// When a weapon is later made visible again, re-insert InheritOutline alongside Visibility::Visible.
#[allow(clippy::type_complexity)]
fn sync_outline_with_visibility(
    mut commands: Commands,
    mut volume_query: Query<
        (&Visibility, &mut OutlineVolume),
        Or<(Changed<Visibility>, Added<OutlineVolume>)>,
    >,
    // Race 1: InheritOutline just added to an already-hidden entity.
    added_query: Query<(Entity, &Visibility), Added<InheritOutline>>,
    // Race 2: Visibility changed on an entity that already has InheritOutline.
    changed_query: Query<(Entity, &Visibility), (With<InheritOutline>, Changed<Visibility>)>,
) {
    for (vis, mut outline) in volume_query.iter_mut() {
        let should_be_visible = !matches!(vis, Visibility::Hidden) && outline.width > 0.0;
        if outline.visible != should_be_visible {
            outline.visible = should_be_visible;
        }
    }
    for (entity, vis) in added_query.iter().chain(changed_query.iter()) {
        if matches!(vis, Visibility::Hidden) {
            commands.entity(entity).remove::<InheritOutline>();
        }
    }
}

/// After the player scene loads, hide all nodes listed in the AssetDefinition
/// for this model (falling back to the hardcoded WEAPON_NODES if no def exists).
#[allow(clippy::type_complexity)]
fn hide_player_weapon_nodes(
    mut commands: Commands,
    player_query: Query<
        (Entity, &WorldInstance),
        (
            With<crate::player::components::Player>,
            Without<WeaponsHidden>,
        ),
    >,
    scene_spawner: Res<WorldInstanceSpawner>,
    named_query: Query<(Entity, &Name)>,
    player_asset_def: Option<Res<PlayerAssetDef>>,
) {
    // Build the effective hide list: prefer AssetDefinition, fall back to WEAPON_NODES.
    let def_nodes: Vec<&str>;
    let hidden: &[&str] = if let Some(def_res) = &player_asset_def
        && let Some(def) = &def_res.0
        && !def.hidden_nodes.is_empty()
    {
        def_nodes = def
            .hidden_nodes
            .iter()
            .map(std::string::String::as_str)
            .collect();
        &def_nodes
    } else {
        WEAPON_NODES
    };

    for (player_entity, scene_instance) in player_query.iter() {
        if !scene_spawner.instance_is_ready(**scene_instance) {
            continue;
        }
        // `try_insert`: the player can be despawned between this queueing and the
        // buffers applying -- a model swap or a death does exactly that -- and a plain
        // `insert` on a despawned entity takes the whole app down.
        commands.entity(player_entity).try_insert(WeaponsHidden);
        for entity in scene_spawner.iter_instance_entities(**scene_instance) {
            if let Ok((_, name)) = named_query.get(entity)
                && hidden.contains(&name.as_str())
            {
                commands.entity(entity).try_insert(Visibility::Hidden);
            }
        }
    }
}
