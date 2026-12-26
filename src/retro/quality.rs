//! Graphics quality, over whatever look is on: `High`, or `Low` for an integrated GPU
//! (`--low-gfx`, the F12 panel's Graphics row, saved in `retro-settings.ron`).
//!
//! Low takes away what `docs/performance.md` found to cost the most there: the grass blades
//! (the lawn's ground stays green), the lamps' shadow maps (the players' flashlights keep
//! theirs), half the resolution each way (through the retro canvas, `canvas_look`) and MSAA.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::look::RetroLook;
use super::mode::{LookMode, PsxLook};
use crate::camera::components::GameCamera;

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    #[default]
    High,
    Low,
}

/// `--low-gfx`: Low for this run; the settings file keeps `saved`.
#[derive(Resource, Clone, Copy, Debug)]
pub struct ForcedQuality {
    pub saved: Quality,
}

/// Screen pixels per rendered one, at least, on Low.
const LOW_PIXELS: u32 = 2;

impl Quality {
    pub const fn name(self) -> &'static str {
        match self {
            Self::High => "High",
            Self::Low => "Low",
        }
    }

    pub const fn step(self) -> Self {
        match self {
            Self::High => Self::Low,
            Self::Low => Self::High,
        }
    }

    pub const fn grass(self) -> bool {
        matches!(self, Self::High)
    }

    pub const fn lamp_shadows(self) -> bool {
        matches!(self, Self::High)
    }

    const fn msaa(self) -> Msaa {
        match self {
            Self::High => Msaa::Sample4,
            Self::Low => Msaa::Off,
        }
    }

    /// The canvas `mode` is drawn through: its own, or on Low a plain half-resolution one
    /// for a look without any.
    pub fn canvas_look(
        self,
        mode: LookMode,
        retro: &RetroLook,
        psx: &PsxLook,
    ) -> Option<RetroLook> {
        let own = mode.canvas_look(retro, psx);
        if self == Self::High {
            return own;
        }
        let look = own.unwrap_or_else(|| RetroLook {
            pixel_size: LOW_PIXELS,
            palette: 0,
            dither: 0.0,
            ..RetroLook::default()
        });
        Some(RetroLook {
            pixel_size: look.pixel_size.max(LOW_PIXELS),
            ..look
        })
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Quality>().add_systems(
        PostUpdate,
        set_msaa.after(super::noir::buildings::occlusion),
    );
}

fn set_msaa(
    quality: Res<Quality>,
    mut cameras: Query<(&mut Msaa, Has<bevy::pbr::ScreenSpaceAmbientOcclusion>), With<GameCamera>>,
) {
    for (mut msaa, ao) in &mut cameras {
        msaa.set_if_neq(if ao { Msaa::Off } else { quality.msaa() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_draws_every_look_at_half_resolution_or_less() {
        let (retro, psx) = (RetroLook::default(), PsxLook::default());
        for mode in LookMode::ALL {
            let look = Quality::Low.canvas_look(mode, &retro, &psx);
            assert!(look.is_some_and(|l| l.pixel_size >= 2), "{mode:?}");
        }
        // The look's own coarser pixels stay.
        let coarse = RetroLook {
            pixel_size: 5,
            ..retro.clone()
        };
        let look = Quality::Low.canvas_look(LookMode::Retro, &coarse, &psx);
        assert_eq!(look.map(|l| l.pixel_size), Some(5));
    }

    #[test]
    fn high_leaves_the_looks_alone() {
        let (retro, psx) = (RetroLook::default(), PsxLook::default());
        for mode in LookMode::ALL {
            assert_eq!(
                Quality::High.canvas_look(mode, &retro, &psx),
                mode.canvas_look(&retro, &psx)
            );
        }
    }
}
