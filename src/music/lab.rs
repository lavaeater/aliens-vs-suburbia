//! A small in-game audition room for the generated soundtrack.
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use lava_ui_builder::{LavaTheme, TextStyle, UIBuilder};
use rusty_music::situation::{Dim, MusicState};

use crate::game_state::GameState;
use crate::ui::spawn_ui::StateMarker;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Soundscape {
    #[default]
    SuburbanCalm,
    AlienApproach,
    FullSiege,
    Dread,
}

#[derive(Resource, Default)]
pub struct MusicLabState(pub Soundscape);

fn choose(mut lab: ResMut<MusicLabState>, scene: Soundscape) {
    lab.0 = scene;
}

pub fn reset_music_lab(mut lab: ResMut<MusicLabState>) {
    lab.0 = Soundscape::SuburbanCalm;
}

fn adjust(mut state: ResMut<MusicState>, dim: Dim, amount: f32) {
    let value = state.target.get(dim) + amount;
    state.target.set(dim, value);
}

pub fn spawn_music_lab(mut commands: Commands, theme: Res<LavaTheme>) {
    let mut ui = UIBuilder::new(commands, Some(theme.clone()));
    ui.component::<StateMarker>()
        .size_percent(100.0, 100.0)
        .display_flex()
        .flex_column()
        .align_items_center()
        .justify_center()
        .gap_px(12.0);
    ui.themed_header("Music Lab");
    ui.with_text(
        "Audition the game band. Presets set its mood; controls nudge the arrangement.",
        Some(TextStyle::size(16.0)),
    );

    ui.add_button_observe(
        "1  Suburban calm",
        |b| {
            b.size_px(280.0, 42.0).font_size(17.0);
        },
        |_: On<Activate>, mut lab: ResMut<MusicLabState>| choose(lab, Soundscape::SuburbanCalm),
    );
    ui.add_button_observe(
        "2  Alien approach",
        |b| {
            b.size_px(280.0, 42.0).font_size(17.0);
        },
        |_: On<Activate>, mut lab: ResMut<MusicLabState>| choose(lab, Soundscape::AlienApproach),
    );
    ui.add_button_observe(
        "3  Full siege",
        |b| {
            b.size_px(280.0, 42.0).font_size(17.0);
        },
        |_: On<Activate>, mut lab: ResMut<MusicLabState>| choose(lab, Soundscape::FullSiege),
    );
    ui.add_button_observe(
        "4  Dread",
        |b| {
            b.size_px(280.0, 42.0).font_size(17.0);
        },
        |_: On<Activate>, mut lab: ResMut<MusicLabState>| choose(lab, Soundscape::Dread),
    );

    for (name, dim) in [
        ("Intensity", Dim::Intensity),
        ("Tension", Dim::Tension),
        ("Brightness", Dim::Valence),
        ("Energy", Dim::Energy),
    ] {
        ui.with_text(
            format!("{name}   [ - ]     [ + ]"),
            Some(TextStyle::size(15.0)),
        );
        ui.add_button_observe(
            format!("Lower {name}"),
            |b| {
                b.size_px(135.0, 34.0).font_size(14.0);
            },
            move |_: On<Activate>, state: ResMut<MusicState>| adjust(state, dim, -0.1),
        );
        ui.add_button_observe(
            format!("Raise {name}"),
            |b| {
                b.size_px(135.0, 34.0).font_size(14.0);
            },
            move |_: On<Activate>, state: ResMut<MusicState>| adjust(state, dim, 0.1),
        );
    }
    ui.add_button_observe(
        "Back to Menu",
        |b| {
            b.size_px(180.0, 42.0).font_size(16.0);
        },
        |_: On<Activate>, mut next: ResMut<NextState<GameState>>| next.set(GameState::Menu),
    );
    ui.build();
}

pub fn apply_soundscape(lab: Res<MusicLabState>, mut state: ResMut<MusicState>) {
    if !lab.is_changed() {
        return;
    }
    let (intensity, tension, valence, energy) = match lab.0 {
        Soundscape::SuburbanCalm => (0.12, 0.05, 0.88, 0.08),
        Soundscape::AlienApproach => (0.38, 0.62, 0.38, 0.30),
        Soundscape::FullSiege => (0.86, 0.72, 0.48, 0.88),
        Soundscape::Dread => (0.46, 0.94, 0.08, 0.18),
    };
    state.target.intensity = intensity;
    state.target.tension = tension;
    state.target.valence = valence;
    state.target.energy = energy;
}
