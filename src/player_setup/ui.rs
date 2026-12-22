use crate::game_state::GameState;
use crate::campaign::{Campaign, CampaignChoice, campaign_names};
use crate::player_setup::cards::{CardText, CardWords};
use crate::player_setup::state::{
    JoinedAtStart, LevelPick, MAX_PLAYERS, PlayerRoster, PlayerSetupState, SetupRow, SlotState,
};
use crate::ui::spawn_ui::StateMarker;
use bevy::input::ButtonState;
use bevy::input::gamepad::Gamepad;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use lava_ui_builder::{LavaTheme, TextTheme, UIBuilder};

#[derive(Component)]
pub struct SlotLabel(pub usize);

/// The campaign or level line, by the row it shows.
#[derive(Component)]
pub struct PickLabel(pub SetupRow);

/// A campaign's level titles.
fn level_titles(name: &str) -> Vec<String> {
    Campaign::load(name)
        .file
        .levels
        .iter()
        .map(|l| l.title.clone())
        .collect()
}

/// Runs after `campaign::restart_campaign`, so the pick starts where the campaign does
/// (level 1, or the saved level on Continue).
pub fn spawn_player_setup_ui(
    commands: Commands,
    theme: Res<LavaTheme>,
    mut state: ResMut<PlayerSetupState>,
    choice: Res<CampaignChoice>,
    campaign: Res<Campaign>,
    joined: Option<Res<JoinedAtStart>>,
) {
    // Reset state on each entry.
    *state = PlayerSetupState::default();
    state.pick = LevelPick::new(
        campaign_names(),
        &choice.0,
        campaign.current,
        campaign.file.levels.iter().map(|l| l.title.clone()).collect(),
    );
    for slot in 0..joined.map_or(0, |j| j.0) {
        state.join(slot);
    }
    state.dirty = true;

    let mut ui = UIBuilder::new(commands, Some(theme.clone()));
    let t = theme.text.clone();
    let dim = TextTheme {
        label_size: 14.0,
        label_color: Color::srgba(0.5, 0.7, 0.5, 0.7),
        ..t.clone()
    };

    ui.component::<StateMarker>()
        .size_percent(100.0, 100.0)
        .display_flex()
        .flex_column()
        .align_items_center()
        .padding_all_px(10.0)
        .gap_px(2.0);

    ui.with_child(|h| {
        h.insert_bundle(lava_ui_builder::header("Select Players", &t));
    });
    ui.with_child(|c| {
        c.insert_bundle(lava_ui_builder::label(
            "Up/Down: campaign, level or player row  |  Left/Right: change it  |  Enter: join, confirm, start  |  Pad L1/R1: level",
            &dim,
        ));
    });

    for row in [SetupRow::Campaign, SetupRow::Level] {
        ui.with_child(|line| {
            line.modify_node(|mut n| {
                n.width = Val::Percent(60.0);
                n.padding = UiRect::axes(Val::Px(12.0), Val::Px(6.0));
            });
            line.with_child(|c| {
                c.insert_bundle(lava_ui_builder::label(
                    "",
                    &TextTheme {
                        label_size: 16.0,
                        label_color: Color::srgb(0.95, 0.9, 0.6),
                        ..t.clone()
                    },
                ))
                .insert(PickLabel(row));
            });
        });
    }

    // Four columns, as wide as the ones `cards::PreviewCamera` shows the models in, with the
    // models above and the words on a panel under their feet.
    ui.with_child(|row| {
        row.absolute_position().modify_node(|mut n| {
            n.width = Val::Percent(100.0);
            n.top = Val::Percent(60.0);
            n.bottom = Val::Px(34.0);
            n.left = Val::Px(0.0);
            n.flex_direction = FlexDirection::Row;
        });
        for slot in 0..MAX_PLAYERS {
            row.with_child(|card| {
                card.modify_node(|mut n| {
                    n.width = Val::Percent(100.0 / MAX_PLAYERS as f32);
                    n.margin = UiRect::horizontal(Val::Px(8.0));
                    n.padding = UiRect::all(Val::Px(12.0));
                    n.flex_direction = FlexDirection::Column;
                    n.row_gap = Val::Px(6.0);
                    n.border_radius = BorderRadius::all(Val::Px(6.0));
                    n.overflow = Overflow::clip();
                })
                .bg_color(Color::srgba(0.08, 0.14, 0.10, 0.85));
                let mut line = |size: f32, color: Color, what: CardText| {
                    card.with_child(|c| {
                        c.insert_bundle(lava_ui_builder::label(
                            "",
                            &TextTheme {
                                label_size: size,
                                label_color: color,
                                ..t.clone()
                            },
                        ))
                        .insert(SlotLabel(slot))
                        .insert(what);
                    });
                };
                line(16.0, Color::srgb(0.95, 0.9, 0.6), CardText::Status);
                line(24.0, Color::srgb(0.75, 1.0, 0.80), CardText::Name);
                line(16.0, Color::srgb(0.95, 0.75, 0.55), CardText::Tagline);
                line(16.0, Color::srgb(0.8, 0.85, 0.8), CardText::Bio);
                line(16.0, Color::srgb(0.6, 0.85, 1.0), CardText::Kit);
            });
        }
    });

    ui.build();
}

pub fn rebuild_slot_labels(
    mut state: ResMut<PlayerSetupState>,
    mut labels: Query<(&SlotLabel, &CardText, &mut Text), Without<PickLabel>>,
    mut picks: Query<(&PickLabel, &mut Text), Without<SlotLabel>>,
) {
    if !state.dirty {
        return;
    }
    state.dirty = false;

    let marker = |row: SetupRow| if state.row == row { ">" } else { " " };
    let cards: Vec<Option<CardWords>> = (0..MAX_PLAYERS)
        .map(|slot| CardWords::of(state.shown(slot)?.0))
        .collect();
    for (SlotLabel(slot), what, mut text) in &mut labels {
        let words = cards.get(*slot).and_then(Option::as_ref);
        let line = match what {
            CardText::Status if *slot == 0 => {
                format!("{} {}", marker(SetupRow::Players), state.display_name(0))
            }
            CardText::Status => state.display_name(*slot),
            CardText::Name => words.map_or_default(|w| w.name.clone()),
            CardText::Tagline => words.map_or_default(|w| w.tagline.clone()),
            CardText::Bio => words.map_or_default(|w| w.bio.clone()),
            CardText::Kit => words.map_or_default(|w| w.kit.clone()),
        };
        if text.0 != line {
            text.0 = line;
        }
    }
    for (PickLabel(row), mut text) in &mut picks {
        let line = match row {
            SetupRow::Campaign => format!("Campaign  <  {}  >", state.pick.campaign_line()),
            SetupRow::Level => format!("Level  <  {}  >", state.pick.level_line()),
            SetupRow::Players => String::new(),
        };
        **text = format!("{} {line}", marker(*row));
    }
}

/// The picked campaign and level become the ones played: another campaign is loaded
/// fresh, the same one keeps what `restart_campaign` set up (a continued run's memory).
fn start_at_pick(
    pick: &LevelPick,
    choice: &mut CampaignChoice,
    campaign: &mut Campaign,
    wallet: &mut crate::general::systems::coin_system::TeamWallet,
) {
    let name = pick.campaign_name();
    if !name.is_empty() && choice.0 != name {
        name.clone_into(&mut choice.0);
        *campaign = Campaign::load(name);
        wallet.coins = 0;
    }
    campaign.go_to(pick.level.saturating_add(1));
}

/// Left / right on the keyboard: the row the cursor is on.
fn step_row(state: &mut PlayerSetupState, by: i32) {
    match state.row {
        SetupRow::Campaign => state.pick.cycle_campaign(by, level_titles),
        SetupRow::Level => state.pick.cycle_level(by),
        SetupRow::Players => {
            if by < 0 {
                state.cycle_prev(0);
            } else {
                state.cycle_next(0);
            }
        }
    }
    state.dirty = true;
}

#[allow(clippy::too_many_arguments)]
pub fn handle_setup_input(
    mut state: ResMut<PlayerSetupState>,
    mut roster: ResMut<PlayerRoster>,
    mut next_state: ResMut<NextState<GameState>>,
    mut keyboard: MessageReader<KeyboardInput>,
    gamepads: Query<(Entity, &Gamepad)>,
    mut prev_gamepad_south: Local<[bool; MAX_PLAYERS]>,
    mut prev_gamepad_left: Local<[bool; MAX_PLAYERS]>,
    mut prev_gamepad_right: Local<[bool; MAX_PLAYERS]>,
    mut choice: ResMut<CampaignChoice>,
    mut campaign: ResMut<Campaign>,
    mut wallet: ResMut<crate::general::systems::coin_system::TeamWallet>,
) {
    let mut start = false;
    // ── Keyboard: slot 0 ────────────────────────────────────────────────────
    for event in keyboard.read() {
        if event.state != ButtonState::Pressed {
            continue;
        }
        match &event.logical_key {
            Key::Enter => match state.slots[0] {
                SlotState::Empty => state.join(0),
                SlotState::Selecting { .. } => state.confirm(0),
                SlotState::Confirmed { .. } => start |= state.any_confirmed(),
            },
            Key::ArrowRight => step_row(&mut state, 1),
            Key::ArrowLeft => step_row(&mut state, -1),
            Key::ArrowUp => {
                state.row = state.row.step(-1);
                state.dirty = true;
            }
            Key::ArrowDown => {
                state.row = state.row.step(1);
                state.dirty = true;
            }
            Key::Escape => next_state.set(GameState::Menu),
            _ => {}
        }
    }

    // ── Gamepads: slots 1..MAX_PLAYERS ──────────────────────────────────────
    for (gp_idx, (_, gamepad)) in gamepads.iter().enumerate() {
        let slot = gp_idx + 1;
        if slot >= MAX_PLAYERS {
            break;
        }

        let south = gamepad.pressed(GamepadButton::South);
        let left = gamepad.left_stick().x < -0.5 || gamepad.pressed(GamepadButton::DPadLeft);
        let right = gamepad.left_stick().x > 0.5 || gamepad.pressed(GamepadButton::DPadRight);

        let was_south = prev_gamepad_south.get(slot).copied().unwrap_or(false);
        let was_left = prev_gamepad_left.get(slot).copied().unwrap_or(false);
        let was_right = prev_gamepad_right.get(slot).copied().unwrap_or(false);

        // South: join / confirm / start (rising edge only)
        if south && !was_south {
            match state.slots.get(slot) {
                Some(SlotState::Empty) => state.join(slot),
                Some(SlotState::Selecting { .. }) => state.confirm(slot),
                Some(SlotState::Confirmed { .. }) if state.any_confirmed() => start = true,
                _ => {}
            }
        }
        // L1 / R1: the level, for any pad.
        if gamepad.just_pressed(GamepadButton::LeftTrigger) {
            state.pick.cycle_level(-1);
            state.dirty = true;
        }
        if gamepad.just_pressed(GamepadButton::RightTrigger) {
            state.pick.cycle_level(1);
            state.dirty = true;
        }
        if left && !was_left {
            state.cycle_prev(slot);
        }
        if right && !was_right {
            state.cycle_next(slot);
        }

        if let Some(v) = prev_gamepad_south.get_mut(slot) {
            *v = south;
        }
        if let Some(v) = prev_gamepad_left.get_mut(slot) {
            *v = left;
        }
        if let Some(v) = prev_gamepad_right.get_mut(slot) {
            *v = right;
        }
    }

    if start {
        roster.def_paths = state.confirmed_paths();
        roster.devices = state.confirmed_devices();
        start_at_pick(&state.pick, &mut choice, &mut campaign, &mut wallet);
        next_state.set(GameState::InGame);
    }
}
