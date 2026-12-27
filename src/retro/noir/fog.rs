//! Bevy 0.20 keeps the volumetric pipeline handle private. Specialize its
//! loaded WESL asset in memory, retaining the stock loop for complex rays.
//! No changes to the engine checkout or the on-disk shader.
use super::Active;
use bevy::{prelude::*, shader::Source};

const ANCHOR: &str = "let is_orthographic = view.clip_from_view[3].w == 1.0;";
const FAST: &str = include_str!("fog.wesl");

fn specialize(source: &str) -> Option<String> {
    let (head, tail) = source.split_once(ANCHOR)?;
    if tail.contains(ANCHOR) || !tail.contains("fetch_spot_shadow_without_normal(") {
        return None;
    }
    Some(format!("{head}{ANCHOR}\n{FAST}\n{tail}"))
}

pub(super) fn sync(
    active: Res<Active>,
    shaders: Option<ResMut<Assets<Shader>>>,
    mut saved: Local<Option<(AssetId<Shader>, Source)>>,
) {
    let Some(mut shaders) = shaders else { return };
    let enabled = active.0.as_ref().is_some_and(|p| p.fast_fog);
    if !enabled {
        if let Some((id, original)) = saved.take()
            && let Some(mut shader) = shaders.get_mut(id)
        {
            shader.source = original;
        }
        return;
    }
    if saved.is_some() || !(active.is_changed() || shaders.is_changed()) {
        return;
    }
    let Some((id, shader)) = shaders.iter().find(|(_, s)| {
        s.path
            .ends_with("bevy_pbr/volumetric_fog/volumetric_fog.wesl")
    }) else {
        return;
    };
    let Source::Wesl(source) = &shader.source else {
        return;
    };
    let Some(code) = specialize(source) else {
        warn!("Unrecognized Bevy fog shader, keeping stock fog");
        return;
    };
    if let Some(mut shader) = shaders.get_mut(id) {
        *saved = Some((
            id,
            std::mem::replace(&mut shader.source, Source::Wesl(code.into())),
        ));
        info!("Enabled single-cluster fog integration");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::retro::noir::{Knob, parse};

    const PATH: &str = "embedded://bevy_pbr/volumetric_fog/volumetric_fog.wesl";

    #[test]
    fn rejects_unknown_or_ambiguous_shader_versions() {
        assert!(specialize("no match").is_none());
        assert!(specialize(ANCHOR).is_none());
        assert!(
            specialize(&format!(
                "{ANCHOR}{ANCHOR} fetch_spot_shadow_without_normal("
            ))
            .is_none()
        );
    }

    #[test]
    fn late_shader_load_toggle_and_leaving_noir_restore_original() {
        let mut app = App::new();
        let profile = parse(include_str!("../../../assets/looks/nordic-noir.ron")).unwrap();
        let original = format!("{ANCHOR}\nfetch_spot_shadow_without_normal(");
        app.init_resource::<Assets<Shader>>()
            .insert_resource(Active(Some(profile.clone())))
            .add_systems(Update, sync);
        app.update();
        let handle = app
            .world_mut()
            .resource_mut::<Assets<Shader>>()
            .add(Shader::from_wesl(original.clone(), PATH));
        let code = |app: &App| {
            let assets = app.world().resource::<Assets<Shader>>();
            let shader = assets.get(&handle).unwrap();
            let Source::Wesl(text) = &shader.source else {
                panic!("expected WESL")
            };
            text.to_string()
        };
        app.update();
        app.update();
        assert_eq!(code(&app).matches(FAST).count(), 1);
        let mut off = profile.clone();
        Knob::FastFog.step(&mut off, 1);
        app.insert_resource(Active(Some(off)));
        app.update();
        assert_eq!(code(&app), original);
        app.insert_resource(Active(Some(profile)));
        app.update();
        assert!(code(&app).contains(FAST));
        app.insert_resource(Active(None));
        app.update();
        assert_eq!(code(&app), original);
    }

    #[test]
    fn old_profiles_keep_the_stock_shader() {
        let old =
            include_str!("../../../assets/looks/nordic-noir.ron").replace(" fast_fog: true,", "");
        assert!(!parse(&old).unwrap().fast_fog);
    }

    #[test]
    fn regrouping_samples_preserves_light_and_extinction() {
        // Reference integration for a ray with two overlapping shafts,
        // a fully occluded light and an empty section. Use the same cutoff
        // as Bevy and compare in single precision.
        for steps in [1, 28, 128] {
            for transmission in [0.0_f32, 0.6, 0.998, 1.] {
                let gain = |lamp: usize, j: usize| match lamp {
                    0 if j < 12 => 0.008,
                    1 if j > 6 => 0.003,
                    _ => 0.,
                };
                let (mut reference, mut alpha) = (0_f32, 1_f32);
                for j in 0..steps {
                    if alpha < 0.001 {
                        break;
                    }
                    alpha *= transmission;
                    reference += alpha * (0..3).map(|i| gain(i, j)).sum::<f32>();
                }
                let (mut count, mut opacity) = (0, 1_f32);
                while count < steps && opacity >= 0.001 {
                    opacity *= transmission;
                    count += 1;
                }
                let mut fast = 0_f32;
                for i in 0..3 {
                    let mut weight = 1_f32;
                    let mut integral = 0_f32;
                    for j in 0..count {
                        weight *= transmission;
                        integral += weight * gain(i, j);
                    }
                    fast += integral;
                }
                assert_eq!(alpha, opacity);
                assert!((reference - fast).abs() < 1e-6);
            }
        }
    }
}
