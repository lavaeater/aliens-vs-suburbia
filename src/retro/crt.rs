//! Scanlines over the picture: a post-process pass on the game camera (Bevy's
//! `FullscreenMaterial`, after tonemapping), so it works in every look that draws
//! straight to the window (Plain, Toon, Wash). One sample per pixel, darkened in
//! horizontal bands every `scan_size` screen pixels, `scanlines` deep. The shader is
//! `assets/shaders/crt.wesl`.
//!
//! Kept deliberately simple: an earlier full CRT (curvature, grille, glow, flicker)
//! was slow and pulsed to black. The uniform here is only written when a setting
//! changes, never per frame.
//!
//! Settings are saved in `retro-settings.ron` under `crt`; the F12 panel has a CRT
//! section and **Ctrl+N** switches it on and off. The HUD is drawn after it. Off in the
//! character editor and under the retro canvas.

use bevy::core_pipeline::Core3dSystems;
use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::BoxedSystem;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::shader::ShaderRef;
use serde::{Deserialize, Serialize};

use super::mode::{Canvas, LookMode, nudge, off_or};
use crate::camera::components::GameCamera;
use crate::character_editor::state::EditorSession;

const SHADER: &str = "shaders/crt.wesl";

/// The scanlines' settings (`retro-settings.ron`, `crt`).
#[derive(Resource, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct CrtLook {
    pub on: bool,
    /// How dark the gap between two lines is; 0 no lines, 1 black.
    pub scanlines: f32,
    /// Screen pixels from one line to the next.
    pub scan_size: f32,
}

impl Default for CrtLook {
    fn default() -> Self {
        Self {
            on: false,
            scanlines: 0.3,
            scan_size: 3.0,
        }
    }
}

impl CrtLook {
    fn settings(&self) -> CrtSettings {
        CrtSettings {
            scanlines: self.scanlines,
            scan_size: self.scan_size.max(1.0),
            _pad0: 0.0,
            _pad1: 0.0,
        }
    }
}

/// On the game camera while the scanlines are on: the pass's uniform. Same field order
/// as `CrtParams` in the shader.
#[derive(Component, ExtractComponent, ShaderType, Clone, Copy, Default, Debug, PartialEq)]
#[extract_app(RenderApp)]
pub struct CrtSettings {
    scanlines: f32,
    scan_size: f32,
    _pad0: f32,
    _pad1: f32,
}

impl FullscreenMaterial for CrtSettings {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    /// After tonemapping: the lines darken the picture as it is shown.
    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        system.in_set(Core3dSystems::PostProcess).after(tonemapping)
    }
}

pub fn plugin(app: &mut App) {
    app.add_plugins(FullscreenMaterialPlugin::<CrtSettings>::default())
        .add_systems(PostUpdate, sync_crt);
}

/// Whether the scanlines are drawn in `mode`: only where the game camera draws to the
/// window.
pub fn shows_in(mode: LookMode) -> bool {
    mode.canvas() == Canvas::Off
}

/// Puts the pass on the game camera, updates it when a setting changes (only then), or
/// takes it off.
fn sync_crt(
    mut commands: Commands,
    crt: Res<CrtLook>,
    mode: Res<LookMode>,
    editor: Option<Res<EditorSession>>,
    cameras: Query<(Entity, Option<&CrtSettings>), With<GameCamera>>,
) {
    let want = (crt.on && shows_in(*mode) && editor.is_none()).then(|| crt.settings());
    for (camera, has) in &cameras {
        match (want, has) {
            (Some(new), Some(old)) if new == *old => {}
            (Some(new), _) => {
                commands.entity(camera).insert(new);
            }
            (None, Some(_)) => {
                commands.entity(camera).remove::<CrtSettings>();
            }
            (None, None) => {}
        }
    }
}

/// A row of the F12 panel's CRT section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrtSetting {
    On,
    Scanlines,
    ScanSize,
}

impl CrtSetting {
    pub const ALL: [CrtSetting; 3] = [CrtSetting::On, CrtSetting::Scanlines, CrtSetting::ScanSize];

    pub fn name(self) -> &'static str {
        match self {
            CrtSetting::On => "Scanlines",
            CrtSetting::Scanlines => "Darkness",
            CrtSetting::ScanSize => "Line size",
        }
    }

    pub fn step(self, c: &mut CrtLook, dir: i32) {
        match self {
            CrtSetting::On => c.on = !c.on,
            CrtSetting::Scanlines => c.scanlines = nudge(c.scanlines, 0.05, dir, 0.0, 1.0),
            CrtSetting::ScanSize => c.scan_size = nudge(c.scan_size, 0.5, dir, 2.0, 8.0),
        }
    }

    pub fn value(self, c: &CrtLook) -> String {
        match self {
            CrtSetting::On => if c.on { "on" } else { "off" }.to_string(),
            CrtSetting::Scanlines => off_or(c.scanlines, format!("{:.2}", c.scanlines)),
            CrtSetting::ScanSize => format!("{:.1} px", c.scan_size),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crt_steps_stay_in_range() {
        let mut c = CrtLook::default();
        for _ in 0..100 {
            CrtSetting::ScanSize.step(&mut c, -1);
            CrtSetting::Scanlines.step(&mut c, -1);
        }
        assert_eq!(c.scan_size, 2.0);
        assert_eq!(CrtSetting::Scanlines.value(&c), "off");
        CrtSetting::On.step(&mut c, 1);
        assert_eq!(CrtSetting::On.value(&c), "on");
    }

    #[test]
    fn only_looks_without_the_canvas_get_scanlines() {
        assert!(shows_in(LookMode::Wash) && shows_in(LookMode::Toon) && shows_in(LookMode::Plain));
        assert!(!shows_in(LookMode::Retro) && !shows_in(LookMode::Psx));
    }

    #[test]
    fn an_old_crt_block_still_reads() {
        // The fields of the first, fuller CRT are ignored.
        let c: CrtLook = ron::from_str("(on: true, curvature: 0.06, scanlines: 0.5)")
            .unwrap_or_default();
        assert!(c.on);
        assert_eq!(c.scanlines, 0.5);
        assert_eq!(c.scan_size, CrtLook::default().scan_size);
    }
}
