//! The characters on the player setup screen: each slot's pick, in the flesh and turning
//! round, over its card (`ui.rs`, the words from the def's `CharacterCard`).

use std::f32::consts::TAU;

use bevy::camera::ScalingMode;
use bevy::prelude::*;

use super::state::{MAX_PLAYERS, PlayerSetupState, def_stem};
use crate::alien::enemy_defs::EnemyDefCache;
use crate::animation::animation_plugin::{AnimationKey, CurrentAnimationKey};
use crate::assets::asset_definition::{AssetDefinition, ModelType, PlayerAbility, PlayerProps};
use crate::assets::gltf_info::mesh_points;
use crate::ui::spawn_ui::StateMarker;

/// Which of a card's lines a label is.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardText {
    Status,
    Name,
    Tagline,
    Bio,
    Kit,
}

/// A card's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardWords {
    pub name: String,
    pub tagline: String,
    pub bio: String,
    pub kit: String,
}

impl CardWords {
    /// Those of the character def at `path`.
    pub fn of(path: &str) -> Option<Self> {
        let def = AssetDefinition::load_from_def_path(path)?;
        let ModelType::Player(props) = &def.model_type else {
            return None;
        };
        let card = &props.card;
        Some(Self {
            name: if card.name.is_empty() {
                def_stem(path).to_string()
            } else {
                card.name.clone()
            },
            tagline: card.tagline.clone(),
            bio: card.bio.clone(),
            kit: format!("{}\n{}", guns(props), ability(&props.ability)),
        })
    }
}

/// The guns carried from the start, by the names of their defs.
fn guns(props: &PlayerProps) -> String {
    let guns: Vec<&str> = props
        .weapon
        .iter()
        .chain(&props.extra_weapons)
        .map(|path| def_stem(path))
        .collect();
    if guns.is_empty() {
        "Bare hands".to_string()
    } else {
        guns.join(" + ")
    }
}

const fn ability(ability: &PlayerAbility) -> &'static str {
    match ability {
        PlayerAbility::Bombardment => "Bombardment: explosives all round",
        PlayerAbility::Healing => "Healing: patches up the team",
        PlayerAbility::Whirlwind => "Whirlwind: shreds whoever is near",
        PlayerAbility::GoldDigger => "Gold digger: pulls in the coins",
        PlayerAbility::Molotov => "Molotov: sets the place on fire",
    }
}

/// Width of a slot's column, in world units; the camera shows exactly four.
const COLUMN: f32 = 2.0;
/// How tall every character is shown, and where their feet are.
const HEIGHT: f32 = 1.75;
const FEET: f32 = -0.4;
/// Seconds a turn takes.
const TURN_SECS: f32 = 9.0;

/// A slot's character on show.
#[derive(Component)]
pub struct Preview {
    slot: usize,
    path: String,
}

/// The screen's camera: the models, and the UI over them.
pub fn spawn_preview_camera(mut commands: Commands) {
    commands.spawn((
        Name::new("Player setup camera"),
        StateMarker,
        Camera3d::default(),
        IsDefaultUiCamera,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::Custom(Color::srgb(0.03, 0.06, 0.05)),
            ..default()
        },
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedHorizontal {
                viewport_width: COLUMN * MAX_PLAYERS as f32,
            },
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_xyz(0.0, 0.0, 10.0),
        AmbientLight {
            color: Color::srgb(0.7, 0.8, 1.0),
            brightness: 250.0,
            ..default()
        },
    ));
    for (from, color, illuminance) in [
        (Vec3::new(3.0, 4.0, 6.0), Color::srgb(1.0, 0.93, 0.82), 6_000.0),
        (Vec3::new(-5.0, 2.0, -3.0), Color::srgb(0.45, 0.7, 1.0), 5_000.0),
    ] {
        commands.spawn((
            StateMarker,
            DirectionalLight {
                color,
                illuminance,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(from).looking_at(Vec3::ZERO, Vec3::Y),
        ));
    }
}

/// The middle of a slot's column.
fn column(slot: usize) -> f32 {
    (slot as f32 + 0.5 - MAX_PLAYERS as f32 / 2.0) * COLUMN
}

/// Put the characters picked on show, and take the others away.
pub fn show_picks(
    mut commands: Commands,
    state: Res<PlayerSetupState>,
    previews: Query<(Entity, &Preview)>,
    mut cache: ResMut<EnemyDefCache>,
    assets: Res<AssetServer>,
) {
    let wanted = |slot: usize| state.shown(slot).map(|(path, _)| path);
    let mut standing = [false; MAX_PLAYERS];
    for (entity, preview) in &previews {
        if wanted(preview.slot) == Some(preview.path.as_str()) {
            if let Some(slot) = standing.get_mut(preview.slot) {
                *slot = true;
            }
        } else {
            commands.entity(entity).despawn();
        }
    }
    for (slot, stands) in standing.into_iter().enumerate() {
        let Some(path) = wanted(slot).filter(|_| !stands) else {
            continue;
        };
        let Some(loaded) = cache.get_or_load_creature(path, &assets) else {
            continue;
        };
        let heights = mesh_points(&loaded.def.model_path).unwrap_or_default();
        let (low, high) = heights
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
        let (low, tall) = if high > low { (low, high - low) } else { (0.0, HEIGHT) };
        let scale = HEIGHT / tall;
        commands.spawn((
            Name::new(format!("Player {} preview", slot + 1)),
            StateMarker,
            Preview {
                slot,
                path: path.to_string(),
            },
            WorldAssetRoot(loaded.scene.clone()),
            CurrentAnimationKey::new(path.to_string(), AnimationKey::Idle),
            Transform::from_xyz(column(slot), FEET - low * scale, 0.0)
                .with_scale(Vec3::splat(scale)),
        ));
    }
}

/// Round and round, and facing the front once settled on.
pub fn turn_previews(
    time: Res<Time>,
    state: Res<PlayerSetupState>,
    mut previews: Query<(&Preview, &mut Transform)>,
) {
    for (preview, mut transform) in &mut previews {
        let settled = state.shown(preview.slot).is_some_and(|(_, settled)| settled);
        transform.rotation = if settled {
            let ease = (time.delta_secs() * 6.0).min(1.0);
            transform.rotation.slerp(Quat::IDENTITY, ease)
        } else {
            transform.rotation * Quat::from_rotation_y(time.delta_secs() * TAU / TURN_SECS)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player_setup::state::scan_player_defs;

    #[test]
    fn the_columns_fill_the_screen_evenly() {
        let at: Vec<f32> = (0..MAX_PLAYERS).map(column).collect();
        assert_eq!(at, [-3.0, -1.0, 1.0, 3.0]);
    }

    #[test]
    fn every_character_offered_has_a_card() {
        let paths = scan_player_defs();
        assert!(paths.len() >= MAX_PLAYERS);
        for path in paths {
            let words = CardWords::of(&path).expect("a character def");
            assert!(!words.bio.is_empty() && !words.tagline.is_empty(), "{path}");
            assert!(words.kit.contains("Pistol"), "{path}: {}", words.kit);
        }
    }
}
