//! Every row of the F12 panel ([`Row`]) over everything it edits ([`LookParams`]). The
//! panel's buttons and the Ctrl hotkeys both step a row and write [`LookChanged`], which
//! flashes the row's new value on screen.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::Palettes;
use super::crt::{self, CrtLook, CrtSetting};
use super::look::{LightSetting, RetroLook, Setting};
use super::mode::{
    Canvas, LookMode, OutlineLook, PsxLook, PsxSetting, Shading, ToonLook, ToonSetting,
};
use super::quality::Quality;
use super::wash::{WashLook, WashSetting};
use crate::camera::fog::FogLevel;
use crate::general::systems::lights_systems::{LightingPreset, SkyLightSettings};
use crate::gore::despair::DespairSettings;
use crate::map::grass::GrassOn;
use crate::map::map_lights::LampStyle;

/// Settings of the scene that show in every look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneSetting {
    Outline,
    /// Whether walls hide the outlines behind them.
    OutlineWalls,
    Fog,
    Dread,
    Grass,
    Lamps,
    /// High or Low (`quality.rs`).
    Quality,
}

impl SceneSetting {
    pub const ALL: [SceneSetting; 7] = [
        SceneSetting::Quality,
        SceneSetting::Outline,
        SceneSetting::OutlineWalls,
        SceneSetting::Fog,
        SceneSetting::Dread,
        SceneSetting::Grass,
        SceneSetting::Lamps,
    ];

    fn name(self) -> &'static str {
        match self {
            SceneSetting::Outline => "Outline",
            SceneSetting::OutlineWalls => "Behind walls",
            SceneSetting::Lamps => "Lamps",
            SceneSetting::Fog => "Fog",
            SceneSetting::Dread => "Dread",
            SceneSetting::Grass => "Grass",
            SceneSetting::Quality => "Graphics",
        }
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Noir(super::noir::Knob),
    Mode,
    Retro(Setting),
    Toon(ToonSetting),
    Psx(PsxSetting),
    Wash(WashSetting),
    Crt(CrtSetting),
    Scene(SceneSetting),
    Light(LightSetting),
}

/// A row stepped from the panel or a hotkey.
#[derive(Message, Clone, Copy, Debug)]
pub struct LookChanged(pub Row);

#[derive(SystemParam)]
pub struct LookParams<'w> {
    pub noir: ResMut<'w, super::noir::Active>,
    pub mode: ResMut<'w, LookMode>,
    pub retro: ResMut<'w, RetroLook>,
    pub toon: ResMut<'w, ToonLook>,
    pub psx: ResMut<'w, PsxLook>,
    pub wash: ResMut<'w, WashLook>,
    pub crt: ResMut<'w, CrtLook>,
    pub lamps: ResMut<'w, LampStyle>,
    pub outline: ResMut<'w, OutlineLook>,
    pub fog: Option<ResMut<'w, FogLevel>>,
    pub despair: Option<ResMut<'w, DespairSettings>>,
    pub grass: Option<ResMut<'w, GrassOn>>,
    pub quality: ResMut<'w, Quality>,
    pub preset: ResMut<'w, LightingPreset>,
    pub sky: ResMut<'w, SkyLightSettings>,
    pub palettes: Res<'w, Palettes>,
}

impl Row {
    pub fn name(self) -> &'static str {
        match self {
            Row::Noir(s) => s.name(),
            Row::Mode => "Look",
            Row::Retro(s) => s.name(),
            Row::Toon(s) => s.name(),
            Row::Psx(s) => s.name(),
            Row::Wash(s) => s.name(),
            Row::Crt(s) => s.name(),
            Row::Scene(s) => s.name(),
            Row::Light(s) => s.name(),
        }
    }

    /// Whether the row applies to `mode` (the panel hides the others).
    pub fn shown_in(self, mode: LookMode) -> bool {
        match self {
            Row::Noir(_) => matches!(mode, LookMode::NordicNoir | LookMode::PixelNoir),
            Row::Retro(_) => mode.canvas() == Canvas::Retro,
            Row::Toon(_) => mode.shading() == Shading::Toon,
            Row::Psx(_) => mode == LookMode::Psx,
            Row::Wash(_) => mode.shading() == Shading::Wash,
            Row::Crt(_) => crt::shows_in(mode),
            Row::Mode | Row::Scene(_) | Row::Light(_) => true,
        }
    }

    pub fn step(self, p: &mut LookParams, dir: i32) {
        match self {
            Row::Noir(s) => {
                if let Some(n) = &mut p.noir.0 {
                    s.step(n, dir)
                }
            }
            Row::Mode => *p.mode = p.mode.step(dir),
            Row::Retro(s) => s.step(&mut p.retro, &p.palettes, dir),
            Row::Toon(s) => s.step(&mut p.toon, dir),
            Row::Psx(s) => s.step(&mut p.psx, &p.palettes, dir),
            Row::Wash(s) => s.step(&mut p.wash, dir),
            Row::Crt(s) => s.step(&mut p.crt, dir),
            Row::Light(s) => s.step(&mut p.preset, &mut p.sky, dir),
            Row::Scene(SceneSetting::Outline) => {
                if let Some(n) = &mut p.noir.0 {
                    n.outline = super::mode::nudge(n.outline, 0.5, dir, 0., 10.);
                } else {
                    p.outline.step(dir)
                }
            }
            Row::Scene(SceneSetting::OutlineWalls) => {
                p.outline.hidden_by_walls = !p.outline.hidden_by_walls;
            }
            Row::Scene(SceneSetting::Lamps) => *p.lamps = p.lamps.step(),
            Row::Scene(SceneSetting::Quality) => *p.quality = p.quality.step(),
            Row::Scene(SceneSetting::Fog) => {
                if let Some(fog) = p.fog.as_mut() {
                    **fog = if dir > 0 {
                        fog.next()
                    } else {
                        fog.next().next()
                    };
                }
            }
            Row::Scene(SceneSetting::Dread) => {
                if let Some(d) = p.despair.as_mut() {
                    let by = if dir > 0 { 0.1 } else { -0.1 };
                    d.max_strength = ((d.max_strength + by) * 10.0).round().clamp(0.0, 10.0) / 10.0;
                }
            }
            Row::Scene(SceneSetting::Grass) => {
                if let Some(grass) = p.grass.as_mut() {
                    grass.0 = !grass.0;
                }
            }
        }
    }

    pub fn value(self, p: &LookParams) -> String {
        match self {
            Row::Noir(s) => p
                .noir
                .0
                .as_ref()
                .map_or_else(|| "unavailable".into(), |n| s.value(n)),
            Row::Mode => p.mode.name().to_string(),
            Row::Retro(s) => s.value(&p.retro, &p.palettes),
            Row::Toon(s) => s.value(&p.toon),
            Row::Psx(s) => s.value(&p.psx),
            Row::Wash(s) => s.value(&p.wash),
            Row::Crt(s) => s.value(&p.crt),
            Row::Light(s) => s.value(*p.preset, &p.sky),
            Row::Scene(SceneSetting::Outline) => p
                .noir
                .0
                .as_ref()
                .map_or_else(|| p.outline.value(), |n| n.outline.to_string()),
            Row::Scene(SceneSetting::OutlineWalls) => p.outline.walls_value(),
            Row::Scene(SceneSetting::Lamps) => p.lamps.name().to_string(),
            Row::Scene(SceneSetting::Quality) => p.quality.name().to_string(),
            Row::Scene(SceneSetting::Fog) => {
                p.fog.as_deref().map_or("n/a", |f| f.label()).to_string()
            }
            Row::Scene(SceneSetting::Dread) => {
                p.despair.as_deref().map_or("n/a".to_string(), |d| {
                    if d.max_strength <= 0.0 {
                        "off".to_string()
                    } else {
                        format!("{:.1}", d.max_strength)
                    }
                })
            }
            Row::Scene(SceneSetting::Grass) => p
                .grass
                .as_deref()
                .map_or("n/a", |g| if g.0 { "on" } else { "off" })
                .to_string(),
        }
    }
}
