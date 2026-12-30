//! Commit to a direction, show the threatened sector, then rake across it once.
use crate::general::{
    components::{CollisionLayer, Health},
    damage::ApplyDamage,
};
use crate::gore::components::DamageKind;
use crate::infestation::Neighbour;
use crate::physics::prelude::{LinearVelocity, Position, SpatialQuery, SpatialQueryFilter};
use crate::player::components::{Player, PlayerDead};
use crate::townsfolk::Indoors;
use bevy::prelude::*;

const WINDUP: f32 = 0.9;
const SWEEP: f32 = 0.42;
const RECOVER: f32 = 0.35;
const HALF_ARC: f32 = 0.85;
const REACH: f32 = 2.4;

#[derive(Component)]
pub struct Rake {
    heading: Vec2,
    age: f32,
    struck: Vec<Entity>,
}

impl Rake {
    pub fn start(from: Vec3, to: Vec3, spatial: &SpatialQuery) -> Option<Self> {
        let delta = to - from;
        let heading = delta.xz().try_normalize()?;
        if delta.y.abs() > 0.65 || delta.xz().length() > reach(from, heading, spatial) {
            return None;
        }
        Some(Self {
            heading,
            age: 0.,
            struck: Vec::new(),
        })
    }

    fn direction(&self, angle: f32) -> Vec2 {
        Vec2::from_angle(angle).rotate(self.heading)
    }

    // Test the whole arc traversed this frame, including on slow machines.
    fn hits(&self, delta: Vec3, previous: f32) -> bool {
        if self.age < WINDUP
            || previous > WINDUP + SWEEP
            || delta.y.abs() > 0.65
            || delta.xz().length() > REACH
        {
            return false;
        }
        let angle = self.heading.angle_to(delta.xz());
        (blade_angle(previous) - 0.07..=blade_angle(self.age) + 0.07).contains(&angle)
    }
}
fn blade_angle(age: f32) -> f32 {
    HALF_ARC * (2. * ((age - WINDUP) / SWEEP).clamp(0., 1.) - 1.)
}
fn world(d: Vec2) -> Vec3 {
    Vec3::new(d.x, 0., d.y)
}
fn reach(origin: Vec3, d: Vec2, spatial: &SpatialQuery) -> f32 {
    let Ok(dir) = Dir3::new(world(d)) else {
        return 0.;
    };
    let walls = SpatialQueryFilter::from_mask([CollisionLayer::ImpassableAll]);
    spatial
        .cast_ray(origin + Vec3::Y * 0.1, dir, REACH, true, &walls)
        .map_or(REACH, |hit| hit.distance)
}

#[allow(clippy::type_complexity)]
pub fn sweep(
    mut commands: Commands,
    time: Res<Time>,
    spatial: SpatialQuery,
    mut attackers: Query<(Entity, &Position, &Health, &mut Rake, &mut LinearVelocity)>,
    prey: Query<
        (Entity, &Position),
        (
            Or<(With<Player>, With<Neighbour>)>,
            Without<PlayerDead>,
            Without<Indoors>,
        ),
    >,
    mut damage: MessageWriter<ApplyDamage>,
) {
    for (entity, pos, health, mut rake, mut velocity) in &mut attackers {
        if health.is_dead() {
            continue;
        }
        velocity.x = 0.;
        velocity.z = 0.;
        let previous = rake.age;
        rake.age += time.delta_secs();
        for (target, at) in &prey {
            let delta = at.0 - pos.0;
            if !rake.struck.contains(&target)
                && rake.hits(delta, previous)
                && delta.xz().length() <= reach(pos.0, delta.xz(), &spatial)
            {
                rake.struck.push(target);
                damage.write(
                    ApplyDamage::at(target, 14, DamageKind::Blunt, at.0)
                        .from(entity)
                        .along(delta),
                );
            }
        }
        if rake.age >= WINDUP + SWEEP + RECOVER {
            commands.entity(entity).remove::<Rake>();
        }
    }
}

#[derive(Component)]
pub(super) struct Arm;
#[derive(Component)]
pub(super) struct Segment(u8);

pub(super) struct Parts {
    bone: Handle<Mesh>,
    claw: Handle<Mesh>,
    skin: Handle<StandardMaterial>,
    ivory: Handle<StandardMaterial>,
}

pub(super) fn grow_arm(
    mut commands: Commands,
    attackers: Query<Entity, Added<Rake>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut parts: Local<Option<Parts>>,
) {
    for owner in &attackers {
        let p = parts.get_or_insert_with(|| Parts {
            bone: meshes.add(Capsule3d::new(0.055, 1.)),
            claw: meshes.add(Cone::new(0.035, 0.28)),
            skin: materials.add(StandardMaterial {
                base_color: Color::srgb(0.55, 0.05, 0.09),
                emissive: LinearRgba::rgb(0.28, 0.015, 0.02),
                ..default()
            }),
            ivory: materials.add(StandardMaterial {
                base_color: Color::srgb(1., 0.88, 0.58),
                emissive: LinearRgba::rgb(1., 0.5, 0.17),
                ..default()
            }),
        });
        commands
            .spawn((
                Arm,
                ChildOf(owner),
                Transform::default(),
                Visibility::default(),
            ))
            .with_children(|arm| {
                for i in 0..5 {
                    let (mesh, material) = if i < 2 {
                        (&p.bone, &p.skin)
                    } else {
                        (&p.claw, &p.ivory)
                    };
                    arm.spawn((
                        Segment(i),
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::default(),
                    ));
                }
            });
    }
}

#[allow(clippy::type_complexity)]
pub(super) fn show_arm(
    mut commands: Commands,
    mut gizmos: Gizmos,
    spatial: SpatialQuery,
    owners: Query<(&Rake, &Transform), Without<Segment>>,
    arms: Query<(Entity, &ChildOf, &Children), With<Arm>>,
    mut segments: Query<(&Segment, &mut Transform)>,
) {
    for (arm, parent, children) in &arms {
        let Ok((rake, body)) = owners.get(parent.parent()) else {
            commands.entity(arm).despawn();
            continue;
        };
        let origin = body.translation;
        if rake.age < WINDUP {
            let ground = origin - Vec3::Y * 0.19;
            let mut last = ground;
            for step in 0..=24 {
                let d = rake.direction(HALF_ARC * (step as f32 / 12. - 1.));
                let tip = ground + world(d) * reach(origin, d, &spatial);
                let color = Color::srgb(1., 0.7 * (1. - rake.age / WINDUP), 0.05);
                gizmos.line(last, tip, color);
                if step % 6 == 0 {
                    gizmos.line(ground, tip, color);
                }
                last = tip;
            }
        }
        let d = rake.direction(blade_angle(rake.age));
        let forward = body.rotation.inverse() * world(d);
        let side = forward.cross(Vec3::Y);
        let stretch = ((rake.age - WINDUP + 0.18) / 0.18).clamp(0., 1.)
            * (1. - ((rake.age - WINDUP - SWEEP) / RECOVER).clamp(0., 1.));
        let length = (0.38 + (REACH - 0.38) * stretch).min(reach(origin, d, &spatial));
        let shoulder = Vec3::Y * 0.21;
        let wrist = forward * (length - 0.2).max(0.) + Vec3::Y * 0.05;
        let elbow = shoulder.lerp(wrist, 0.5) + side * (0.30 - 0.21 * stretch) + Vec3::Y * 0.10;
        for child in children.iter() {
            let Ok((part, mut t)) = segments.get_mut(child) else {
                continue;
            };
            let (a, b) = match part.0 {
                0 => (shoulder, elbow),
                1 => (elbow, wrist),
                n => {
                    let offset = side * ((f32::from(n) - 3.) * 0.075);
                    (
                        wrist + offset,
                        wrist + offset * 1.6 + forward * 0.24 - Vec3::Y * 0.08,
                    )
                }
            };
            t.translation = a.lerp(b, 0.5);
            t.rotation = Quat::from_rotation_arc(Vec3::Y, (b - a).normalize_or(Vec3::Y));
            t.scale.y = if part.0 < 2 { a.distance(b) } else { 1. };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_hit_per_exposed_player_and_none_through_a_wall() {
        use crate::physics::prelude::{Collider, CollisionLayers, RigidBody};
        let mut app = crate::physics::jolt::tests::app();
        app.add_message::<ApplyDamage>().add_systems(Update, sweep);
        let world = app.world_mut();
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(0.2, 2., 0.3),
            Transform::from_xyz(1., 0., 0.),
            CollisionLayers::new([CollisionLayer::ImpassableAll], [CollisionLayer::Player]),
        ));
        let owner = world
            .spawn((
                Rake {
                    heading: Vec2::X,
                    age: 0.,
                    struck: vec![],
                },
                Position(Vec3::ZERO),
                Health::full(70),
                LinearVelocity::default(),
            ))
            .id();
        let mut expected = Vec::new();
        for z in [-1., 1., 0.] {
            let id = world.spawn((Player, Position(Vec3::new(1.7, 0., z)))).id();
            if z != 0. {
                expected.push(id);
            }
        }
        let mut struck = Vec::new();
        for tick in 0..40 {
            app.update();
            for hit in app
                .world_mut()
                .resource_mut::<Messages<ApplyDamage>>()
                .drain()
            {
                assert!(tick >= 18);
                assert_eq!(hit.source, Some(owner));
                struck.push(hit.target);
            }
        }
        assert_eq!(struck, expected);
        assert!(app.world().get::<Rake>(owner).is_none());
    }

    #[test]
    fn dodging_and_the_entire_sweep_are_frame_rate_independent() {
        let mut r = Rake {
            heading: Vec2::X,
            age: WINDUP - 0.01,
            struck: vec![],
        };
        assert!(!r.hits(Vec3::X, 0.));
        r.age = WINDUP + SWEEP;
        for angle in [-0.8, 0., 0.8] {
            assert!(r.hits(world(r.direction(angle)), 0.));
        }
        for miss in [Vec3::NEG_X, Vec3::Z, Vec3::X * 3., Vec3::X + Vec3::Y] {
            assert!(!r.hits(miss, 0.));
        }
        assert!(!r.hits(Vec3::X, r.age + 0.01));
    }
}
