//! The Wash look: flat ink-and-watercolour, full resolution, no canvas.
//!
//! Every mesh keeps its base-colour texture as pigment (or authored vertex/material colours
//! on procedural meshes), including texture alpha for cutouts. The Wash tones replace baked
//! lighting. Surfaces are drawn in two tones, lit and shadow, with no highlights (no specular,
//! no gradient) or hatch marks.
//!
//! The watercolour is in small touches: pigment that pools in blotches (`bleed`), darker
//! where a surface turns away (`edge`), paper grain fixed to the screen (`paper`), the lit
//! tone lifted towards the paper (`lift`) and a little less chroma (`colour`). Models get
//! a thick contour in an ink colour of their own (`contour`, `ink`), and the lawn is drawn
//! flat in two greens (`flat_grass`, `map::grass`).
//!
//! The shader is `assets/shaders/wash.wesl` (an asset, so it hot-reloads); the settings
//! are saved with the others in `retro-settings.ron` under `wash`.

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use serde::{Deserialize, Serialize};

use super::mode::{nudge, off_or, wrap};

const SHADER: &str = "shaders/wash.wesl";

pub type WashMaterial = ExtendedMaterial<StandardMaterial, WashShader>;

/// The colour of the contour round every model.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum InkColour {
    Black,
    /// Warm brown-black, the pen-and-wash default.
    #[default]
    Sepia,
    Indigo,
}

impl InkColour {
    const ALL: [InkColour; 3] = [InkColour::Black, InkColour::Sepia, InkColour::Indigo];

    pub fn colour(self) -> Color {
        match self {
            InkColour::Black => Color::BLACK,
            InkColour::Sepia => Color::srgb(0.16, 0.11, 0.08),
            InkColour::Indigo => Color::srgb(0.09, 0.09, 0.2),
        }
    }

    fn name(self) -> &'static str {
        match self {
            InkColour::Black => "black",
            InkColour::Sepia => "sepia",
            InkColour::Indigo => "indigo",
        }
    }
}

/// The Wash look's settings (`retro-settings.ron`, `wash`).
#[derive(Resource, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct WashLook {
    /// Brightness of the shadow tone, 0 black to 1 no shadow.
    pub shadow: f32,
    /// How far the shadow tone leans blue-violet.
    pub shadow_cool: f32,
    /// The light level that splits lit from shadow.
    pub split: f32,
    /// Below this light level the shadow tone itself goes a step darker (night); 0 off.
    pub deep_at: f32,
    /// Brightness of that darker step against the shadow tone.
    pub deep: f32,
    /// How unevenly the pigment lies, in blotches.
    pub bleed: f32,
    /// Size of a blotch, metres.
    pub bleed_size: f32,
    /// How much darker a surface is where it turns away from the camera.
    pub edge: f32,
    /// Paper grain.
    pub paper: f32,
    /// How far the lit tone is lifted towards the paper.
    pub lift: f32,
    /// Chroma, 1 as the model has it.
    pub colour: f32,
    /// How much a coloured light (fire, a muzzle flash) tints what it hits.
    pub lamp_hue: f32,
    /// The contour's colour (its width is the Scene outline row, `OutlineLook::width`).
    pub ink: InkColour,
    /// The lawn in two greens, no highlights (`map::grass::lawn_style`).
    pub flat_grass: bool,
}

impl Default for WashLook {
    fn default() -> Self {
        Self {
            shadow: 0.55,
            shadow_cool: 0.25,
            split: 0.2,
            deep_at: 0.03,
            deep: 0.65,
            bleed: 0.06,
            bleed_size: 2.0,
            edge: 0.15,
            paper: 0.035,
            lift: 0.12,
            colour: 0.9,
            lamp_hue: 0.4,
            ink: InkColour::Sepia,
            flat_grass: true,
        }
    }
}

impl WashLook {
    fn shadow_tint(&self) -> Vec4 {
        let cool = Vec3::ONE.lerp(Vec3::new(0.8, 0.82, 1.2), self.shadow_cool);
        let c = cool * self.shadow;
        let l = LinearRgba::from(Color::srgb(c.x, c.y, c.z));
        Vec4::new(l.red, l.green, l.blue, 1.0)
    }

    pub fn for_mode(&self, mode: super::LookMode) -> WashParams {
        WashParams {
            sable: mode.sable_pass() as f32,
            ..self.params()
        }
    }

    pub fn params(&self) -> WashParams {
        WashParams {
            shadow: self.shadow_tint(),
            split: self.split.max(0.001),
            deep_at: self.deep_at,
            deep: self.deep,
            bleed: self.bleed,
            bleed_size: self.bleed_size.max(0.05),
            edge: self.edge,
            paper: self.paper,
            lift: self.lift,
            colour: self.colour,
            lamp_hue: self.lamp_hue,
            sable: 0.0,
        }
    }
}

/// `WashLook` as the shader takes it (`wash.wesl`, `WashParams`; same order).
#[derive(ShaderType, Reflect, Clone, Copy, Debug, PartialEq)]
pub struct WashParams {
    pub shadow: Vec4,
    pub split: f32,
    pub deep_at: f32,
    pub deep: f32,
    pub bleed: f32,
    pub bleed_size: f32,
    pub edge: f32,
    pub paper: f32,
    pub lift: f32,
    pub colour: f32,
    pub lamp_hue: f32,
    pub sable: f32,
}

/// The extension on each mesh's `StandardMaterial` copy (`shading.rs`).
#[derive(Asset, AsBindGroup, Reflect, Clone, Debug, PartialEq)]
pub struct WashShader {
    #[uniform(100)]
    pub params: WashParams,
}

impl MaterialExtension for WashShader {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WashSetting {
    Shadow,
    ShadowCool,
    Split,
    DeepAt,
    Deep,
    Bleed,
    Edge,
    Paper,
    Lift,
    Colour,
    LampHue,
    Ink,
    FlatGrass,
}

impl WashSetting {
    pub const ALL: [WashSetting; 13] = [
        WashSetting::Shadow,
        WashSetting::ShadowCool,
        WashSetting::Split,
        WashSetting::DeepAt,
        WashSetting::Deep,
        WashSetting::Bleed,
        WashSetting::Edge,
        WashSetting::Paper,
        WashSetting::Lift,
        WashSetting::Colour,
        WashSetting::LampHue,
        WashSetting::Ink,
        WashSetting::FlatGrass,
    ];

    pub fn name(self) -> &'static str {
        match self {
            WashSetting::Shadow => "Shadow",
            WashSetting::ShadowCool => "Cool",
            WashSetting::Split => "Split",
            WashSetting::DeepAt => "Night at",
            WashSetting::Deep => "Night",
            WashSetting::Bleed => "Bleed",
            WashSetting::Edge => "Edges",
            WashSetting::Paper => "Paper",
            WashSetting::Lift => "Lift",
            WashSetting::Colour => "Colour",
            WashSetting::LampHue => "Lamp hue",
            WashSetting::Ink => "Ink",
            WashSetting::FlatGrass => "Grass",
        }
    }

    pub fn step(self, w: &mut WashLook, dir: i32) {
        match self {
            WashSetting::Shadow => w.shadow = nudge(w.shadow, 0.05, dir, 0.0, 1.0),
            WashSetting::ShadowCool => w.shadow_cool = nudge(w.shadow_cool, 0.1, dir, 0.0, 1.0),
            WashSetting::Split => w.split = nudge(w.split, 0.02, dir, 0.02, 2.0),
            WashSetting::DeepAt => w.deep_at = nudge(w.deep_at, 0.01, dir, 0.0, 0.5),
            WashSetting::Deep => w.deep = nudge(w.deep, 0.05, dir, 0.0, 1.0),
            WashSetting::Bleed => w.bleed = nudge(w.bleed, 0.02, dir, 0.0, 0.5),
            WashSetting::Edge => w.edge = nudge(w.edge, 0.05, dir, 0.0, 1.0),
            WashSetting::Paper => w.paper = nudge(w.paper, 0.02, dir, 0.0, 0.4),
            WashSetting::Lift => w.lift = nudge(w.lift, 0.05, dir, 0.0, 0.6),
            WashSetting::Colour => w.colour = nudge(w.colour, 0.05, dir, 0.0, 1.5),
            WashSetting::LampHue => w.lamp_hue = nudge(w.lamp_hue, 0.1, dir, 0.0, 1.0),
            WashSetting::Ink => {
                let at = InkColour::ALL.iter().position(|i| *i == w.ink).unwrap_or(0);
                w.ink = wrap(&InkColour::ALL, at, dir).unwrap_or(w.ink);
            }
            WashSetting::FlatGrass => w.flat_grass = !w.flat_grass,
        }
    }

    pub fn value(self, w: &WashLook) -> String {
        match self {
            WashSetting::Shadow => format!("{:.2}", w.shadow),
            WashSetting::ShadowCool => off_or(w.shadow_cool, format!("{:.1}", w.shadow_cool)),
            WashSetting::Split => format!("{:.2}", w.split),
            WashSetting::DeepAt => off_or(w.deep_at, format!("{:.2}", w.deep_at)),
            WashSetting::Deep => format!("{:.2}", w.deep),
            WashSetting::Bleed => off_or(w.bleed, format!("{:.2}", w.bleed)),
            WashSetting::Edge => off_or(w.edge, format!("{:.2}", w.edge)),
            WashSetting::Paper => off_or(w.paper, format!("{:.2}", w.paper)),
            WashSetting::Lift => off_or(w.lift, format!("{:.2}", w.lift)),
            WashSetting::Colour => format!("{:.2}", w.colour),
            WashSetting::LampHue => off_or(w.lamp_hue, format!("{:.1}", w.lamp_hue)),
            WashSetting::Ink => w.ink.name().to_string(),
            WashSetting::FlatGrass => if w.flat_grass { "two-tone" } else { "as lit" }.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sable_does_not_change_the_saved_wash_controls() {
        use crate::retro::LookMode;
        let wash = WashLook::default();
        for mode in [LookMode::WarmSable, LookMode::PixelSable] {
            assert_eq!(wash.for_mode(mode).sable, 1.);
        }
        assert_eq!(wash.for_mode(LookMode::WetSable).sable, 2.);
        assert_eq!(wash.for_mode(LookMode::Wash), wash.params());
    }

    #[test]
    fn wash_steps_stay_in_range() {
        let mut w = WashLook::default();
        for _ in 0..60 {
            WashSetting::Shadow.step(&mut w, 1);
        }
        assert_eq!(w.shadow, 1.0);
        WashSetting::Ink.step(&mut w, 1);
        assert_eq!(w.ink, InkColour::Indigo);
        WashSetting::Ink.step(&mut w, 1);
        assert_eq!(w.ink, InkColour::Black);
        WashSetting::FlatGrass.step(&mut w, -1);
        assert!(!w.flat_grass);
    }

    #[test]
    fn the_shadow_tone_is_darker_and_leans_cool() {
        let p = WashLook::default().params();
        assert!(
            p.shadow.x < 0.5 && p.shadow.z > p.shadow.x,
            "{:?}",
            p.shadow
        );
        let neutral = WashLook {
            shadow_cool: 0.0,
            ..default()
        }
        .params();
        assert!((neutral.shadow.x - neutral.shadow.z).abs() < 1e-6);
    }

    #[test]
    fn a_partial_wash_fills_in_the_defaults() {
        let w: WashLook = ron::from_str("(ink: Black)").unwrap_or_default();
        assert_eq!(w.ink, InkColour::Black);
        assert_eq!(w.split, WashLook::default().split);
    }
}
