//! A CRT monitor over the picture: a post-process pass on the game camera (Bevy's
//! `FullscreenMaterial`, after tonemapping), so it works in every look that draws
//! straight to the window (Plain, Toon, Wash), at full resolution.
//!
//! What it does, in the order the shader (`assets/shaders/crt.wesl`) does it:
//! - the glass bulges (`curvature`), with rounded black corners;
//! - red and blue land a little apart towards the edges (`aberration`, pixels);
//! - bright parts bleed light round them (`glow`);
//! - scanlines (`scanlines`, every `scan_size` pixels), thinner where it is bright, like
//!   a beam that blooms;
//! - an aperture grille of red, green and blue stripes (`mask`, `mask_size` pixels each);
//! - darker corners (`vignette`), a faint 60 Hz flicker with a slow rolling band
//!   (`flicker`) and static (`noise`);
//! - `brightness` makes up for what the lines and the grille take away.
//!
//! Settings are saved in `retro-settings.ron` under `crt`; the F12 panel has a CRT
//! section and **Ctrl+N** switches it on and off. The HUD is drawn after it, so it stays
//! sharp. Off in the character editor and under the retro canvas (that has a look of its
//! own, at a few pixels per texel).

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

/// The CRT's settings (`retro-settings.ron`, `crt`).
#[derive(Resource, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct CrtLook {
    pub on: bool,
    /// How far the glass bulges; 0 flat, with square corners.
    pub curvature: f32,
    /// How dark the gap between two scanlines is; 0 no lines.
    pub scanlines: f32,
    /// Screen pixels per scanline.
    pub scan_size: f32,
    /// How strongly the red/green/blue stripes of the grille show; 0 none.
    pub mask: f32,
    /// Screen pixels per stripe.
    pub mask_size: f32,
    /// Pixels red and blue move apart at the edge of the screen.
    pub aberration: f32,
    /// Light bleeding round bright parts.
    pub glow: f32,
    /// Darker corners.
    pub vignette: f32,
    /// Flicker and the rolling band.
    pub flicker: f32,
    /// Static.
    pub noise: f32,
    /// Gain over the whole picture, for what the lines and grille take away.
    pub brightness: f32,
}

impl Default for CrtLook {
    fn default() -> Self {
        Self {
            on: false,
            curvature: 0.06,
            scanlines: 0.5,
            scan_size: 3.0,
            mask: 0.25,
            mask_size: 1.0,
            aberration: 1.0,
            glow: 0.2,
            vignette: 0.3,
            flicker: 0.03,
            noise: 0.03,
            brightness: 1.15,
        }
    }
}

impl CrtLook {
    fn settings(&self, time: f32) -> CrtSettings {
        CrtSettings {
            curvature: self.curvature,
            scanlines: self.scanlines,
            scan_size: self.scan_size.max(1.0),
            mask: self.mask,
            mask_size: self.mask_size.max(1.0),
            aberration: self.aberration,
            glow: self.glow,
            vignette: self.vignette,
            flicker: self.flicker,
            noise: self.noise,
            brightness: self.brightness,
            time,
        }
    }
}

/// On the game camera while the CRT is on: the pass's uniform. Same field order as
/// `CrtParams` in the shader.
#[derive(Component, ExtractComponent, ShaderType, Clone, Copy, Default, Debug, PartialEq)]
#[extract_app(RenderApp)]
pub struct CrtSettings {
    curvature: f32,
    scanlines: f32,
    scan_size: f32,
    mask: f32,
    mask_size: f32,
    aberration: f32,
    glow: f32,
    vignette: f32,
    flicker: f32,
    noise: f32,
    brightness: f32,
    time: f32,
}

impl FullscreenMaterial for CrtSettings {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    /// After tonemapping: the grille and lines work on the picture as it is shown.
    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        system.in_set(Core3dSystems::PostProcess).after(tonemapping)
    }
}

pub fn plugin(app: &mut App) {
    app.add_plugins(FullscreenMaterialPlugin::<CrtSettings>::default())
        .add_systems(PostUpdate, sync_crt);
}

/// Whether the CRT is drawn in `mode`: only where the game camera draws to the window.
pub fn shows_in(mode: LookMode) -> bool {
    mode.canvas() == Canvas::Off
}

/// Puts the pass on the game camera, keeps its uniform (and clock) up to date, or takes
/// it off.
fn sync_crt(
    mut commands: Commands,
    crt: Res<CrtLook>,
    mode: Res<LookMode>,
    editor: Option<Res<EditorSession>>,
    time: Res<Time>,
    mut cameras: Query<(Entity, Option<&mut CrtSettings>), With<GameCamera>>,
) {
    let want = crt.on && shows_in(*mode) && editor.is_none();
    for (camera, settings) in &mut cameras {
        match (want, settings) {
            (true, Some(mut s)) => *s = crt.settings(time.elapsed_secs_wrapped()),
            (true, None) => {
                commands
                    .entity(camera)
                    .insert(crt.settings(time.elapsed_secs_wrapped()));
            }
            (false, Some(_)) => {
                commands.entity(camera).remove::<CrtSettings>();
            }
            (false, None) => {}
        }
    }
}

/// A row of the F12 panel's CRT section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrtSetting {
    On,
    Curvature,
    Scanlines,
    ScanSize,
    Mask,
    MaskSize,
    Aberration,
    Glow,
    Vignette,
    Flicker,
    Noise,
    Brightness,
}

impl CrtSetting {
    pub const ALL: [CrtSetting; 12] = [
        CrtSetting::On,
        CrtSetting::Curvature,
        CrtSetting::Scanlines,
        CrtSetting::ScanSize,
        CrtSetting::Mask,
        CrtSetting::MaskSize,
        CrtSetting::Aberration,
        CrtSetting::Glow,
        CrtSetting::Vignette,
        CrtSetting::Flicker,
        CrtSetting::Noise,
        CrtSetting::Brightness,
    ];

    pub fn name(self) -> &'static str {
        match self {
            CrtSetting::On => "CRT",
            CrtSetting::Curvature => "Curvature",
            CrtSetting::Scanlines => "Scanlines",
            CrtSetting::ScanSize => "Line size",
            CrtSetting::Mask => "Grille",
            CrtSetting::MaskSize => "Grille size",
            CrtSetting::Aberration => "Aberration",
            CrtSetting::Glow => "Glow",
            CrtSetting::Vignette => "Vignette",
            CrtSetting::Flicker => "Flicker",
            CrtSetting::Noise => "Static",
            CrtSetting::Brightness => "Brightness",
        }
    }

    pub fn step(self, c: &mut CrtLook, dir: i32) {
        match self {
            CrtSetting::On => c.on = !c.on,
            CrtSetting::Curvature => c.curvature = nudge(c.curvature, 0.02, dir, 0.0, 0.3),
            CrtSetting::Scanlines => c.scanlines = nudge(c.scanlines, 0.05, dir, 0.0, 1.0),
            CrtSetting::ScanSize => c.scan_size = nudge(c.scan_size, 0.5, dir, 1.5, 8.0),
            CrtSetting::Mask => c.mask = nudge(c.mask, 0.05, dir, 0.0, 1.0),
            CrtSetting::MaskSize => c.mask_size = nudge(c.mask_size, 1.0, dir, 1.0, 4.0),
            CrtSetting::Aberration => c.aberration = nudge(c.aberration, 0.5, dir, 0.0, 5.0),
            CrtSetting::Glow => c.glow = nudge(c.glow, 0.05, dir, 0.0, 1.0),
            CrtSetting::Vignette => c.vignette = nudge(c.vignette, 0.05, dir, 0.0, 1.0),
            CrtSetting::Flicker => c.flicker = nudge(c.flicker, 0.01, dir, 0.0, 0.2),
            CrtSetting::Noise => c.noise = nudge(c.noise, 0.01, dir, 0.0, 0.3),
            CrtSetting::Brightness => c.brightness = nudge(c.brightness, 0.05, dir, 0.5, 2.0),
        }
    }

    pub fn value(self, c: &CrtLook) -> String {
        match self {
            CrtSetting::On => if c.on { "on" } else { "off" }.to_string(),
            CrtSetting::Curvature => off_or(c.curvature, format!("{:.2}", c.curvature)),
            CrtSetting::Scanlines => off_or(c.scanlines, format!("{:.2}", c.scanlines)),
            CrtSetting::ScanSize => format!("{:.1} px", c.scan_size),
            CrtSetting::Mask => off_or(c.mask, format!("{:.2}", c.mask)),
            CrtSetting::MaskSize => format!("{:.0} px", c.mask_size),
            CrtSetting::Aberration => off_or(c.aberration, format!("{:.1} px", c.aberration)),
            CrtSetting::Glow => off_or(c.glow, format!("{:.2}", c.glow)),
            CrtSetting::Vignette => off_or(c.vignette, format!("{:.2}", c.vignette)),
            CrtSetting::Flicker => off_or(c.flicker, format!("{:.2}", c.flicker)),
            CrtSetting::Noise => off_or(c.noise, format!("{:.2}", c.noise)),
            CrtSetting::Brightness => format!("{:.2}", c.brightness),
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
            CrtSetting::Curvature.step(&mut c, 1);
            CrtSetting::Noise.step(&mut c, -1);
        }
        assert_eq!(c.scan_size, 1.5);
        assert_eq!(c.curvature, 0.3);
        assert_eq!(CrtSetting::Noise.value(&c), "off");
        CrtSetting::On.step(&mut c, 1);
        assert_eq!(CrtSetting::On.value(&c), "on");
    }

    #[test]
    fn only_looks_without_the_canvas_get_a_crt() {
        assert!(shows_in(LookMode::Wash) && shows_in(LookMode::Toon) && shows_in(LookMode::Plain));
        assert!(!shows_in(LookMode::Retro) && !shows_in(LookMode::Psx));
    }

    #[test]
    fn a_partial_crt_fills_in_the_defaults() {
        let c: CrtLook = ron::from_str("(on: true, mask: 0.5)").unwrap_or_default();
        assert!(c.on);
        assert_eq!(c.mask, 0.5);
        assert_eq!(c.scan_size, CrtLook::default().scan_size);
    }
}
