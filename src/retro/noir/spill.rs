//! Short, shadowless cones from occupied panes. Keep the lights parented to
//! streamed building meshes so unloading a chunk also drops its lighting.
use super::{Active, CameraFocus, Quality, buildings::occupancy};
use crate::map::wall_mesh::{Pane, WindowSites};
use bevy::prelude::*;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Settings {
    pub enabled: bool,
    lumens: f32,
    range: f32,
    budget: usize,
    low_budget: usize,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            lumens: 4500.,
            range: 2.2,
            budget: 12,
            low_budget: 3,
        }
    }
}
impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        if self.budget > 48
            || self.low_budget > 48
            || !(0.1..=6.).contains(&self.range)
            || !(0.0..=50000.).contains(&self.lumens)
        {
            return Err("spill expects budgets 0..48, range 0.1..6 and lumens 0..50000".into());
        }
        Ok(())
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Spill {
    owner: Entity,
    index: usize,
}

pub(super) struct Candidate {
    key: Spill,
    pane: Pane,
    score: f32,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn sync(
    mut commands: Commands,
    active: Res<Active>,
    quality: Res<Quality>,
    focus: Option<Res<CameraFocus>>,
    intro: Option<Res<crate::intro::Intro>>,
    sites: Query<(Entity, &WindowSites)>,
    lights: Query<(Entity, &Spill)>,
    mut choices: Local<Vec<Candidate>>,
    mut last: Local<Option<Vec3>>,
    mut removed: RemovedComponents<WindowSites>,
    added: Query<(), Added<WindowSites>>,
) {
    let changed = removed.read().count() > 0 || !added.is_empty();
    let settings = active.0.as_ref().filter(|n| {
        n.spill.enabled && n.spill.lumens > 0. && n.buildings.glow > 0. && n.buildings.windows > 0.
    });
    let Some((n, f)) = settings
        .zip(focus)
        .filter(|(_, f)| f.primed && !crate::intro::holding_camera(intro))
    else {
        for (e, _) in &lights {
            commands.entity(e).try_despawn();
        }
        *last = None;
        return;
    };
    let s = &n.spill;
    let limit = if *quality == Quality::Low {
        s.low_budget
    } else {
        s.budget
    };
    let retune = active.is_changed() || quality.is_changed();
    if !changed && !retune && last.is_some_and(|p| p.distance_squared(f.center) < 0.04) {
        return;
    }
    *last = Some(f.center);
    choices.clear();
    // Streamed gameplay chunks share the level's coordinate system. The separate
    // intro backdrop never gets WindowSites.
    if limit > 0 {
        for (owner, windows) in &sites {
            for (index, &pane) in windows.0.iter().enumerate() {
                if occupancy(pane.cell, pane.row) >= n.buildings.windows {
                    continue;
                }
                let patch = pane.center + pane.outward * (0.4 * s.range);
                let distance = patch.distance_squared(f.center);
                if distance > 144. {
                    continue;
                }
                let key = Spill { owner, index };
                // A small preference for lights already in use prevents swapping at ties.
                let score = if lights.iter().any(|(_, l)| *l == key) {
                    distance * 0.85
                } else {
                    distance
                };
                choices.push(Candidate { key, pane, score });
            }
        }
    }
    if choices.len() > limit {
        choices.select_nth_unstable_by(limit, |a, b| a.score.total_cmp(&b.score));
        choices.truncate(limit);
    }
    for (e, key) in &lights {
        if let Some(i) = choices.iter().position(|c| c.key == *key) {
            let c = choices.swap_remove(i);
            if retune {
                commands.entity(e).insert(lamp(n, c.pane));
            }
        } else {
            commands.entity(e).try_despawn();
        }
    }
    for c in choices.drain(..) {
        commands.spawn((
            Name::new("Window spill"),
            c.key,
            ChildOf(c.key.owner),
            lamp(n, c.pane),
        ));
    }
}

fn lamp(n: &super::Profile, pane: Pane) -> (SpotLight, Transform) {
    let [r, g, b] = n.buildings.tint;
    let t = Transform::from_translation(pane.center + pane.outward * 0.04)
        .looking_to(pane.outward - Vec3::Y * 0.88, Vec3::Y);
    (
        SpotLight {
            color: Color::srgb_u8(r, g, b),
            intensity: n.spill.lumens * (n.buildings.glow / 3.2),
            range: n.spill.range,
            radius: 0.14,
            inner_angle: 0.36,
            outer_angle: 0.8,
            shadow_maps_enabled: false,
            ..default()
        },
        t,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn budget_occupancy_and_cleanup_follow_runtime_changes() {
        let mut profile =
            super::super::parse(include_str!("../../../assets/looks/nordic-noir.ron")).unwrap();
        profile.spill.budget = 2;
        profile.spill.low_budget = 1;
        let mut app = App::new();
        app.init_resource::<Quality>()
            .insert_resource(CameraFocus {
                primed: true,
                ..default()
            })
            .insert_resource(Active(Some(profile.clone())))
            .add_systems(Update, sync);
        let pane = |x, cell| Pane {
            center: Vec3::new(x, 0.5, 0.),
            outward: Vec3::Z,
            size: Vec2::ONE,
            cell,
            row: 0,
        };
        let owner = app
            .world_mut()
            .spawn(WindowSites(
                vec![pane(0., 1), pane(1., 0), pane(2., 0), pane(3., 0)].into(),
            ))
            .id();
        let mut q = app.world_mut().query::<(&Spill, &SpotLight, &Transform)>();
        app.update();
        assert_eq!(q.iter(app.world()).count(), 2);
        for (key, light, t) in q.iter(app.world()) {
            assert!([1, 2].contains(&key.index));
            assert!(!light.shadow_maps_enabled);
            assert!(t.forward().y < 0. && t.forward().z > 0.);
        }
        app.insert_resource(Quality::Low);
        app.update();
        assert_eq!(q.iter(app.world()).count(), 1);
        profile.spill.enabled = false;
        app.insert_resource(Active(Some(profile.clone())));
        app.update();
        assert_eq!(q.iter(app.world()).count(), 0);
        profile.spill.enabled = true;
        app.insert_resource(Active(Some(profile)));
        app.update();
        assert_eq!(q.iter(app.world()).count(), 1);
        app.world_mut().despawn(owner);
        app.update();
        assert_eq!(q.iter(app.world()).count(), 0);
    }
}
