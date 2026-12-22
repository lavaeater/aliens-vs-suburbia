use crate::assets::asset_definition::{AssetDefinition, ModelType};
use crate::assets::assets_plugin::GameAssets;
use crate::camera::components::CameraTarget;
use crate::control::gamepad_input::WantsGamepad;
use crate::game_state::score_keeper::GameTrackingEvent;
use crate::general::components::CollisionLayer;
use crate::general::damage::Faction;
use crate::general::events::map_events::SpawnPlayer;
use crate::model_settings::plugin::PlayerAssetDef;
use crate::model_settings::resources::ModelSettings;
use crate::physics::prelude::Collider;
use crate::physics::prelude::TransformInterpolation;
use crate::player::ammo::AmmoPouch;
use crate::player::bundle::PlayerBundle;
pub use crate::player::components::WeaponsHidden;
use crate::player::components::{Lives, PlayerSlot};
use crate::player::systems::equip::PendingEquip;
use crate::player::systems::leg_ik::PendingLegs;
use crate::player::systems::loadout::Weapons;
use crate::player::systems::torso_twist::PendingTorsoTwist;
use crate::player_setup::state::InputDevice;
use crate::settings::resources::GameSettings;
use bevy::asset::AssetServer;
use bevy::gltf::GltfAssetLabel;
use bevy::math::{Quat, Vec3};
use bevy::prelude::*;
use bevy::world_serialization::{WorldAssetRoot, WorldInstance, WorldInstanceSpawner};

#[derive(Component)]
pub struct FixSceneTransform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl FixSceneTransform {
    pub const fn new(translation: Vec3, rotation: Quat, scale: Vec3) -> Self {
        Self {
            translation,
            rotation,
            scale,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_players(
    mut spawn_player_event_reader: MessageReader<SpawnPlayer>,
    mut commands: Commands,
    mut game_assets: ResMut<GameAssets>,
    mut player_asset_def: ResMut<PlayerAssetDef>,
    model_settings: Res<ModelSettings>,
    asset_server: Res<AssetServer>,
    roster: Option<Res<crate::player_setup::state::PlayerRoster>>,
    existing_players: Query<&PlayerSlot, With<crate::player::components::Player>>,
    mut player_added_mw: MessageWriter<GameTrackingEvent>,
    settings: Res<GameSettings>,
    level_loadout: Option<Res<crate::campaign::LevelLoadout>>,
    editor: Option<Res<crate::character_editor::state::EditorSession>>,
) {
    // Not in the character editor, whose weapon doc follows the one held gun.
    let full_arsenal = settings.full_arsenal && editor.is_none();
    let max_players = roster.as_ref().map_or(1, |r| r.def_paths.len().max(1));
    let occupied: Vec<usize> = existing_players.iter().map(|s| s.0).collect();
    let requests: Vec<SpawnPlayer> = spawn_player_event_reader.read().cloned().collect();
    let assignments = assign_spawns(&requests, &occupied, max_players);

    for (slot, spawn_player) in assignments {
        let pos = Transform::from_xyz(
            spawn_player.position.x,
            spawn_player.position.y,
            spawn_player.position.z,
        );
        let lives = Lives(spawn_player.lives.unwrap_or(settings.lives_per_player));

        // The roster def for this slot drives ability, throw rate, model and weapon.
        let roster_def = roster.as_ref().and_then(|r| {
            r.def_overrides.get(slot).cloned().flatten().or_else(|| {
                r.def_paths
                    .get(slot)
                    .and_then(|def_path| AssetDefinition::load_from_def_path(def_path))
            })
        });
        let player_props = roster_def.as_ref().and_then(|def| match &def.model_type {
            ModelType::Player(props) => Some(props.clone()),
            _ => None,
        });

        let (roster_ability, roster_throw_rate) = player_props.as_ref().map_or_else(
            || (ability_for_slot(slot), 60.0),
            |props| {
                use crate::assets::asset_definition::PlayerAbility::{
                    Bombardment, GoldDigger, Healing, Molotov, Whirlwind,
                };
                use crate::player::systems::abilities::SpecialAbility;
                let ability = match props.ability {
                    Bombardment => SpecialAbility::Bombardment,
                    Healing => SpecialAbility::Healing,
                    Whirlwind => SpecialAbility::Whirlwind,
                    GoldDigger => SpecialAbility::GoldDigger,
                    Molotov => SpecialAbility::Molotov,
                };
                (ability, props.throw_rate_per_minute)
            },
        );

        // Everything this character carries; the first is snapped onto the `grip`
        // hardpoint now, the rest wait in the loadout for a switch. A level can hand
        // everyone the same weapons instead (`MapFile::weapons`).
        let roster_def_path = roster.as_ref().and_then(|r| r.def_paths.get(slot)).cloned();
        let level_weapons = level_loadout.as_ref().map_or(&[][..], |l| l.0.as_slice());
        let mut loadout = match (player_props.as_ref(), roster_def_path.as_ref()) {
            (Some(_), Some(def_path)) if !level_weapons.is_empty() => {
                Weapons::new(def_path.clone(), level_weapons.iter().cloned())
            }
            (Some(props), Some(def_path)) => Weapons::new(
                def_path.clone(),
                props
                    .weapon
                    .iter()
                    .chain(props.extra_weapons.iter())
                    .cloned(),
            ),
            _ => Weapons::default(),
        };
        // Testing: everything on top of what they'd carry anyway, own guns first.
        if full_arsenal && roster_def_path.is_some() {
            for def_path in super::loadout::every_weapon_def() {
                if !loadout
                    .slots
                    .iter()
                    .any(|s| crate::assets::paths::same(&s.def_path, &def_path))
                {
                    loadout.slots.push(super::loadout::WeaponSlot {
                        def_path,
                        rounds_in_mag: None,
                    });
                }
            }
        }
        let pending_equip = loadout
            .active_slot()
            .zip(roster_def.as_ref())
            .and_then(|(weapon_slot, def)| PendingEquip::resolve(def, &weapon_slot.def_path));
        let mut pouch = if full_arsenal {
            AmmoPouch::full()
        } else {
            AmmoPouch::from_loadout(
                player_props
                    .as_ref()
                    .map_or(&[][..], |p| p.starting_ammo.as_slice()),
            )
        };
        for slot in &loadout.slots {
            if let Some(ModelType::Weapon(props)) =
                AssetDefinition::load_from_def_path(&slot.def_path).map(|def| def.model_type)
            {
                pouch.supply(props.ammo);
            }
        }

        let player = {
            // 3D model path — use roster def if available for this slot, else default.
            let s = &*model_settings;
            // Load scene from roster def if available; also sync game_assets and
            // player_asset_def so build_player_anim_graph uses the right GLTF.
            let scene = if let Some(def) = roster_def.clone() {
                let scene =
                    asset_server.load(GltfAssetLabel::Scene(0).from_asset(def.model_path.clone()));
                // Slot 0 drives the shared animation graph — keep game_assets in sync.
                if slot == 0 {
                    game_assets.player_scene = scene.clone();
                    game_assets.player_gltf = asset_server.load(def.model_path.clone());
                    if matches!(def.model_type, ModelType::Player(_)) {
                        player_asset_def.0 = Some(def);
                    }
                }
                scene
            } else {
                game_assets.player_scene.clone()
            };
            commands
                .spawn((
                    FixSceneTransform::new(
                        Vec3::new(s.translation_x, s.translation_y, s.translation_z),
                        Quat::from_rotation_y(s.rotation_y_degrees.to_radians()),
                        Vec3::splat(s.scale),
                    ),
                    WorldAssetRoot(scene),
                    pos,
                    // Round, not a box: the body turns with the walk, and a box's corners
                    // and bottom edges snagged on wall corners and on the seams between
                    // floor slabs, stopping the player dead for a moment. Same 0.5 height.
                    Collider::capsule(0.23, 0.04),
                    // Physics ticks at 20 Hz; without easing the body (and the camera that
                    // follows it) visibly steps between ticks.
                    TransformInterpolation,
                    PlayerBundle::with_throw_rate(
                        "player",
                        [CollisionLayer::Player],
                        [
                            CollisionLayer::Ball,
                            CollisionLayer::ImpassableAll,
                            CollisionLayer::ImpassablePlayer,
                            CollisionLayer::Floor,
                            CollisionLayer::Alien,
                            CollisionLayer::Player,
                            CollisionLayer::AlienSpawnPoint,
                            CollisionLayer::AlienGoal,
                        ],
                        roster_throw_rate,
                    ),
                ))
                .id()
        };

        // Override ability from def / slot default.
        commands.entity(player).insert((
            roster_ability,
            PlayerSlot(slot),
            CameraTarget::default(),
            Faction::Player,
            loadout,
            pouch,
            lives,
        ));
        // Torso twist: resolved to bone entities once the skeleton spawns. Defs that
        // don't list `aim_bones` fall back to the default mixamo spine chain.
        commands.entity(player).insert(PendingTorsoTwist::new(
            roster_def
                .as_ref()
                .map_or_default(|def| def.aim_bones.clone()),
        ));
        // Procedural legs: the chains are found from the skeleton's own bone names once it
        // spawns, so there is nothing per-def to carry here.
        commands.entity(player).insert(PendingLegs::default());
        // Players who joined on a gamepad drop the keyboard component; `assign_gamepads`
        // resolves the pad index to the actual gamepad entity once it sees this.
        if let Some(InputDevice::Gamepad(pad_index)) =
            roster.as_ref().and_then(|r| r.devices.get(slot)).copied()
        {
            commands
                .entity(player)
                .remove::<crate::control::components::InputKeyboard>()
                .insert(WantsGamepad(pad_index));
        }
        // The weapon is spawned later, once the skeleton exists (see `equip`).
        if let Some(equip) = pending_equip {
            commands.entity(player).insert(equip);
        }
        player_added_mw.write(GameTrackingEvent::PlayerAdded(player));
    }
}

/// Pair spawn requests with roster slots. Explicit slots (respawns) are honoured; the
/// rest fill free slots in order. When the map has fewer spawn points than players, the
/// points are reused so everyone still gets on the field.
pub fn assign_spawns(
    requests: &[SpawnPlayer],
    occupied: &[usize],
    max_players: usize,
) -> Vec<(usize, SpawnPlayer)> {
    let mut taken: Vec<usize> = occupied.to_vec();
    let mut out = Vec::new();

    for req in requests.iter().filter(|r| r.slot.is_some()) {
        let Some(slot) = req.slot else { continue };
        if slot < max_players && !taken.contains(&slot) {
            taken.push(slot);
            out.push((slot, req.clone()));
        }
    }

    let anonymous: Vec<&SpawnPlayer> = requests.iter().filter(|r| r.slot.is_none()).collect();
    if anonymous.is_empty() {
        return out;
    }
    let mut i = 0;
    for slot in 0..max_players {
        if taken.contains(&slot) {
            continue;
        }
        let Some(req) = anonymous.get(i % anonymous.len()) else {
            continue;
        };
        out.push((slot, (*req).clone()));
        taken.push(slot);
        i += 1;
    }
    out
}

/// Cycles through abilities by slot so each player starts with a different one.
const fn ability_for_slot(slot: usize) -> crate::player::systems::abilities::SpecialAbility {
    use crate::player::systems::abilities::SpecialAbility::{
        Bombardment, GoldDigger, Healing, Whirlwind,
    };
    match slot % 4 {
        0 => Bombardment,
        1 => Healing,
        2 => Whirlwind,
        _ => GoldDigger,
    }
}

/// Marker placed on the direct scene-root child of a character so we can retarget it later.
#[derive(Component, Default, Reflect)]
#[reflect(Component, Default)]
#[type_path = "avs"]
pub struct PlayerModelRoot;

/// Put each character's model where its [`FixSceneTransform`] says, once its scene is in.
///
/// The component stays on: Bevy respawns a scene whose file loads again (`x.glb` and
/// `x.glb#Scene0` asked for in the same frame are two loads), and the new model needs it too.
/// Only the scene's own entities count, not whatever else hangs on the character.
#[allow(clippy::type_complexity)]
pub fn fix_scene_transform(
    mut commands: Commands,
    scenes: Query<(&FixSceneTransform, &Children, &WorldInstance)>,
    mut new_models: Query<&mut Transform, (With<Visibility>, Without<PlayerModelRoot>)>,
    spawner: Res<WorldInstanceSpawner>,
) {
    for (fix, children, instance) in &scenes {
        for child in children.iter() {
            let Ok(mut transform) = new_models.get_mut(child) else {
                continue;
            };
            if !spawner
                .iter_instance_entities(**instance)
                .any(|e| e == child)
            {
                continue;
            }
            transform.translation = fix.translation;
            transform.rotation = fix.rotation;
            transform.scale = fix.scale;
            // `try_insert`: the character and its scene can be despawned between this queueing
            // and the buffers applying -- the character editor's model swap does exactly that
            // -- and a plain `insert` on a despawned entity is a hard error.
            commands.entity(child).try_insert(PlayerModelRoot);
        }
    }
}

pub fn apply_model_settings_live(
    model_settings: Res<ModelSettings>,
    mut root_query: Query<&mut Transform, With<PlayerModelRoot>>,
    mut last: Local<(f32, f32, f32, f32, f32)>,
) {
    if !model_settings.is_changed() {
        return;
    }
    let s = &*model_settings;
    let sig = (
        s.scale,
        s.translation_x,
        s.translation_y,
        s.translation_z,
        s.rotation_y_degrees,
    );
    if *last == sig {
        return;
    }
    *last = sig;
    for mut transform in root_query.iter_mut() {
        transform.translation = Vec3::new(s.translation_x, s.translation_y, s.translation_z);
        transform.rotation = Quat::from_rotation_y(s.rotation_y_degrees.to_radians());
        transform.scale = Vec3::splat(s.scale);
    }
}

#[cfg(test)]
mod tests {
    use super::assign_spawns;
    use crate::general::events::map_events::SpawnPlayer;
    use bevy::math::Vec3;

    fn at(x: f32) -> SpawnPlayer {
        SpawnPlayer {
            position: Vec3::new(x, 0.0, 0.0),
            slot: None,
            lives: None,
        }
    }

    #[test]
    fn one_spawn_point_still_seats_every_player() {
        let out = assign_spawns(&[at(1.0)], &[], 3);
        assert_eq!(
            out.iter().map(|(s, _)| *s).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
    }

    #[test]
    fn free_slots_are_filled_around_the_living() {
        let out = assign_spawns(&[at(1.0), at(2.0)], &[1], 3);
        assert_eq!(out.iter().map(|(s, _)| *s).collect::<Vec<_>>(), vec![0, 2]);
        assert_eq!(
            out[1].1.position.x, 2.0,
            "second point goes to the second free slot"
        );
    }

    #[test]
    fn explicit_slots_win_and_never_double_seat() {
        let respawn = SpawnPlayer {
            position: Vec3::ZERO,
            slot: Some(2),
            lives: Some(1),
        };
        let out = assign_spawns(&[respawn.clone(), respawn], &[0], 4);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].0, 2);
        assert_eq!(out[0].1.lives, Some(1));
    }

    #[test]
    fn nothing_spawns_past_the_roster() {
        let out = assign_spawns(&[at(1.0)], &[0], 1);
        assert!(out.is_empty());
    }
}

#[cfg(test)]
mod model_tests {
    use super::*;
    use bevy::world_serialization::{WorldAsset, WorldSerializationPlugin};

    /// A model file that loads twice respawns its scene; the new model is fixed up like the
    /// first (monsters came out four times too big, on first use of their model).
    #[test]
    fn a_respawned_model_is_fixed_up_again() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            WorldSerializationPlugin,
        ))
        .register_type::<Transform>()
        .register_type::<Visibility>()
        .add_systems(Update, fix_scene_transform);

        let model = || {
            let mut world = World::new();
            world.spawn((Transform::default(), Visibility::default()));
            WorldAsset::new(world)
        };
        let scene = app
            .world_mut()
            .resource_mut::<Assets<WorldAsset>>()
            .add(model());
        let body = app
            .world_mut()
            .spawn((
                WorldAssetRoot(scene.clone()),
                FixSceneTransform::new(Vec3::ZERO, Quat::IDENTITY, Vec3::splat(0.25)),
            ))
            .id();
        // Something else on the character (a flame, a gun) is left alone.
        let other = app
            .world_mut()
            .spawn((Transform::default(), Visibility::default(), ChildOf(body)))
            .id();

        let settle = |app: &mut App| {
            for _ in 0..8 {
                app.update();
            }
            let children = app.world().get::<Children>(body).expect("children");
            let model = children.iter().find(|&c| c != other).expect("the model");
            (model, app.world().get::<Transform>(model).unwrap().scale.x)
        };
        let (first, scale) = settle(&mut app);
        assert!((scale - 0.25).abs() < 1e-6, "{scale}");

        // The second load: the asset is replaced.
        app.world_mut()
            .resource_mut::<Assets<WorldAsset>>()
            .insert(&scene, model())
            .expect("the scene");
        let (second, scale) = settle(&mut app);
        assert_ne!(first, second, "the scene was respawned");
        assert!((scale - 0.25).abs() < 1e-6, "{scale}");
        let untouched = app.world().get::<Transform>(other).unwrap().scale.x;
        assert!((untouched - 1.0).abs() < 1e-6);
    }
}
