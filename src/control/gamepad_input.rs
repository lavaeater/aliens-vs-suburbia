//! Gamepad players: which pad drives which player.
//!
//! Reading the pad is leafwing's job (`control::player_input`); a pad player carries an
//! `InputMap` tied to its pad, built by `ControlBindings::gamepad_map`. This module binds
//! pads to players (`assign_gamepads`) and holds the stick-to-world maths both schemes
//! share.

use std::f32::consts::{PI, TAU};

use bevy::app::{App, Plugin, PreUpdate};
use bevy::input::gamepad::Gamepad;
use bevy::prelude::*;

use crate::control::components::InputKeyboard;
use crate::game_state::GameState;
use crate::player::components::Player;

/// Marker component for entities controlled by a gamepad.
#[derive(Component, Reflect, Default)]
#[reflect(Component, Default)]
#[type_path = "avs"]
pub struct InputGamepad {
    pub gamepad: Option<Entity>,
    /// True while the right stick is deflected, i.e. the player is aiming manually.
    /// `auto_aim` skips these players so the stick wins over target snapping.
    pub aim_active: bool,
}

impl InputGamepad {
    const fn new(gamepad: Entity) -> Self {
        Self {
            gamepad: Some(gamepad),
            aim_active: false,
        }
    }
}

pub struct GamepadPlugin;

impl Plugin for GamepadPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<InputGamepad>()
            .register_type::<WantsGamepad>()
            .add_systems(
                PreUpdate,
                assign_gamepads
                    .after(bevy::input::InputSystems)
                    .before(crate::control::player_input::sync_input_maps)
                    .run_if(in_state(GameState::InGame)),
            );
        if std::env::args().any(|a| a == "--gamepad-debug") {
            eprintln!("Gamepad diagnostics on. Press Cross / A or move either stick.");
            app.add_systems(Update, report_gamepads);
        }
    }
}

fn report_gamepads(
    pads: Query<(Entity, Ref<Gamepad>, Option<&Name>)>,
    mut removed: RemovedComponents<Gamepad>,
    assignments: Query<(Entity, &InputGamepad), Changed<InputGamepad>>,
    mut assigned: Local<std::collections::HashMap<Entity, Entity>>,
    mut unassigned: RemovedComponents<InputGamepad>,
    mut last: Local<std::collections::HashMap<Entity, (bool, bool)>>,
) {
    for id in removed.read() {
        last.remove(&id);
        eprintln!("Gamepad {id} disconnected");
    }
    for (id, pad, name) in &pads {
        if pad.is_added() {
            eprintln!(
                "Gamepad {id} connected: {} vendor={:?} product={:?}",
                name.map_or("unknown", Name::as_str),
                pad.vendor_id(),
                pad.product_id()
            );
        }
        for button in pad.get_just_pressed() {
            eprintln!("Gamepad {id} pressed {button:?}");
        }
        let sticks = (
            pad.left_stick().length() > 0.4,
            pad.right_stick().length() > 0.4,
        );
        if last.insert(id, sticks) != Some(sticks) {
            eprintln!(
                "Gamepad {id} sticks active: left={} right={}",
                sticks.0, sticks.1
            );
        }
    }
    for player in unassigned.read() {
        assigned.remove(&player);
    }
    for (player, pad) in &assignments {
        if let Some(id) = pad.gamepad
            && assigned.insert(player, id) != Some(id)
        {
            eprintln!("Player {player} assigned gamepad {id}");
        }
    }
}

/// Placed on a player that joined on a gamepad in the setup screen, holding the index of
/// the pad it joined with. Resolved to the actual gamepad entity by `assign_gamepads` —
/// players spawn before the pad list is necessarily readable, hence the two steps.
#[derive(Component, Reflect, Default)]
#[reflect(Component, Default)]
#[type_path = "avs"]
pub struct WantsGamepad(pub usize);

/// Keep the requested index for reconnects. In solo play a button press
/// chooses the active device even if Windows enumerated another pad first.
#[allow(clippy::type_complexity)]
fn assign_gamepads(
    pads: Query<(Entity, &Gamepad)>,
    players: Query<
        (
            Entity,
            Option<&WantsGamepad>,
            Option<&InputGamepad>,
            Has<InputKeyboard>,
        ),
        With<Player>,
    >,
    mut commands: Commands,
) {
    let solo = players.single().is_ok();
    let mut claimed: Vec<_> = players
        .iter()
        .filter_map(|(_, _, pad, _)| pad?.gamepad)
        .filter(|&id| pads.contains(id))
        .collect();
    for (player, wants, current, keyboard) in &players {
        let old = current.and_then(|p| p.gamepad);
        let connected = old.filter(|&id| pads.contains(id));
        let next = if solo {
            pads.iter()
                .find(|(_, pad)| pad.get_just_pressed().next().is_some())
                .map(|(id, _)| id)
                .or(connected)
                .or_else(|| wants.and_then(|w| pads.iter().nth(w.0)).map(|(id, _)| id))
        } else if let Some(wants) = wants {
            connected.or_else(|| {
                pads.iter()
                    .nth(wants.0)
                    .map(|(id, _)| id)
                    .filter(|id| !claimed.contains(id))
                    .or_else(|| {
                        pads.iter()
                            .find(|(id, pad)| {
                                !claimed.contains(id) && pad.get_just_pressed().next().is_some()
                            })
                            .map(|(id, _)| id)
                    })
            })
        } else {
            // A co-op keyboard slot must never claim another player's pad.
            connected
        };
        if let Some(id) = next {
            if old != Some(id) {
                claimed.push(id);
                commands
                    .entity(player)
                    .remove::<InputKeyboard>()
                    .insert(InputGamepad::new(id));
            }
        } else if old.is_some() {
            commands.entity(player).remove::<InputGamepad>();
            if solo && !keyboard {
                commands.entity(player).insert(InputKeyboard);
            }
        }
    }
}

/// Map a left/right stick deflection into world space, using the camera yaw so that
/// "stick up" is always "up the screen".
pub fn stick_to_world(stick: Vec2, camera_yaw_degrees: f32) -> Vec3 {
    Quat::from_rotation_y(camera_yaw_degrees.to_radians()) * Vec3::new(stick.x, 0.0, -stick.y)
}

/// Turns the aim `current` toward `target` (both on the ground plane) by the shorter way,
/// covering `1 - e^(-rate * dt)` of the angle: an exponential ease that is frame-rate
/// independent and soaks up a jittery stick. `rate <= 0` (or no aim yet) snaps.
pub fn steer_aim(current: Vec3, target: Vec3, rate: f32, dt: f32) -> Vec3 {
    if rate <= 0.0 || current.xz().length_squared() < 1e-6 {
        return target;
    }
    let yaw = |v: Vec3| v.x.atan2(v.z);
    let from = yaw(current);
    let delta = (yaw(target) - from + PI).rem_euclid(TAU) - PI;
    let turned = from + delta * (1.0 - (-rate * dt).exp());
    Vec3::new(turned.sin(), 0.0, turned.cos())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_can_choose_a_second_pad_and_reconnect() {
        let mut app = App::new();
        app.add_systems(Update, assign_gamepads);
        let player = app.world_mut().spawn((Player, InputKeyboard)).id();
        let first = app.world_mut().spawn(Gamepad::default()).id();
        let second = app.world_mut().spawn(Gamepad::default()).id();
        app.update();
        let assigned = |app: &App| {
            app.world()
                .get::<InputGamepad>(player)
                .and_then(|p| p.gamepad)
        };
        assert_eq!(assigned(&app), None);
        app.world_mut()
            .get_mut::<Gamepad>(second)
            .unwrap()
            .digital_mut()
            .press(GamepadButton::South);
        app.update();
        assert_eq!(assigned(&app), Some(second));
        app.world_mut().despawn(first);
        app.world_mut().despawn(second);
        app.update();
        assert_eq!(assigned(&app), None);
        assert!(app.world().get::<InputKeyboard>(player).is_some());
        let replacement = app.world_mut().spawn(Gamepad::default()).id();
        app.world_mut()
            .get_mut::<Gamepad>(replacement)
            .unwrap()
            .digital_mut()
            .press(GamepadButton::South);
        app.update();
        assert_eq!(assigned(&app), Some(replacement));
        assert!(app.world().get::<InputKeyboard>(player).is_none());
    }

    #[test]
    fn coop_keeps_keyboard_and_connected_pad_when_another_reconnects() {
        let mut app = App::new();
        app.add_systems(Update, assign_gamepads);
        let keyboard = app.world_mut().spawn((Player, InputKeyboard)).id();
        let one = app.world_mut().spawn((Player, WantsGamepad(0))).id();
        let two = app.world_mut().spawn((Player, WantsGamepad(1))).id();
        let first = app.world_mut().spawn(Gamepad::default()).id();
        let second = app.world_mut().spawn(Gamepad::default()).id();
        app.update();
        app.world_mut().despawn(first);
        app.update();
        assert!(app.world().get::<InputGamepad>(one).is_none());
        let mut pad = Gamepad::default();
        pad.digital_mut().press(GamepadButton::South);
        let replacement = app.world_mut().spawn(pad).id();
        app.update();
        assert_eq!(
            app.world().get::<InputGamepad>(one).unwrap().gamepad,
            Some(replacement)
        );
        assert_eq!(
            app.world().get::<InputGamepad>(two).unwrap().gamepad,
            Some(second)
        );
        assert!(app.world().get::<InputKeyboard>(keyboard).is_some());
    }

    #[test]
    fn the_aim_eases_toward_the_stick_the_short_way_round() {
        let east = Vec3::X;
        // 170 degrees clockwise from +Z vs 170 counter-clockwise: 20 degrees apart via -Z.
        let a = Vec3::new(10f32.to_radians().sin(), 0.0, -10f32.to_radians().cos());
        let b = Vec3::new(-10f32.to_radians().sin(), 0.0, -10f32.to_radians().cos());
        let step = steer_aim(a, b, 10.0, 1.0 / 60.0);
        assert!(
            step.x < a.x && step.x > b.x,
            "turned through -Z, not +Z: {step}"
        );
        assert!(step.z < -0.9);
        // Unit length, on the ground, and it gets there.
        assert!((step.length() - 1.0).abs() < 1e-5 && step.y == 0.0);
        let mut aim = east;
        for _ in 0..60 {
            aim = steer_aim(aim, Vec3::Z, 18.0, 1.0 / 60.0);
        }
        assert!(aim.distance(Vec3::Z) < 1e-3, "settled in a second: {aim}");
    }

    #[test]
    fn no_smoothing_or_no_previous_aim_snaps() {
        assert_eq!(steer_aim(Vec3::X, Vec3::Z, 0.0, 0.016), Vec3::Z);
        assert_eq!(steer_aim(Vec3::ZERO, Vec3::Z, 18.0, 0.016), Vec3::Z);
    }

    #[test]
    fn stick_up_walks_away_from_the_camera() {
        // Default yaw 0: the camera sits on +Z looking toward -Z, so up the screen is -Z.
        let dir = stick_to_world(Vec2::new(0.0, 1.0), 0.0);
        assert!(
            (dir - Vec3::NEG_Z).length() < 1e-5,
            "expected -Z, got {dir:?}"
        );
    }

    #[test]
    fn stick_right_walks_right_on_screen() {
        let dir = stick_to_world(Vec2::new(1.0, 0.0), 0.0);
        assert!((dir - Vec3::X).length() < 1e-5, "expected +X, got {dir:?}");
    }

    #[test]
    fn yaw_rotates_the_movement_basis_with_the_camera() {
        // Camera swung 90 deg around: screen-up now points down -X.
        let dir = stick_to_world(Vec2::new(0.0, 1.0), 90.0);
        assert!(
            (dir - Vec3::NEG_X).length() < 1e-4,
            "expected -X, got {dir:?}"
        );
    }

    #[test]
    fn stick_magnitude_is_preserved_for_analog_speed() {
        let dir = stick_to_world(Vec2::new(0.0, 0.5), 0.0);
        assert!(
            (dir.length() - 0.5).abs() < 1e-5,
            "half deflection stays half speed"
        );
    }
}
