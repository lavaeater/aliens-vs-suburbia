//! The kill floor: a moving body that has fallen well below the ground (through it, or off
//! the edge of the map) is despawned. Before this, debris that slipped through the floor fell
//! for the rest of the match, and once it was kilometres down Jolt refused to make its body
//! again ("position must be finite and within MAX_POSITION", found by the playtests).

use crate::map::ground::GroundHeight;
use crate::physics::prelude::RigidBody;
use bevy::prelude::*;

/// How far below the ground (metres) a body is given up on.
pub const KILL_DEPTH: f32 = 60.0;

/// Despawns moving bodies more than [`KILL_DEPTH`] under the ground, with a warning naming
/// them: something falling through the world is a bug worth seeing, the cleanup only keeps
/// it from growing. Only debris: anything with `Health` (players, aliens, townsfolk) counts
/// for something, and the playtests' `nobody_under_the_world` rule watches those.
#[allow(clippy::type_complexity)]
pub fn despawn_fallen(
    ground: Option<Res<GroundHeight>>,
    bodies: Query<
        (Entity, &GlobalTransform, &RigidBody, Option<&Name>),
        Without<crate::general::components::Health>,
    >,
    mut commands: Commands,
) {
    for (entity, transform, body, name) in &bodies {
        if matches!(body, RigidBody::Static) {
            continue;
        }
        let at = transform.translation();
        let floor = ground.as_ref().map_or(0.0, |g| g.height(at.x, at.z));
        if at.y < floor - KILL_DEPTH || !at.is_finite() {
            warn!(
                "{} ({entity}) fell out of the world at {at}; despawned",
                name.map_or("an unnamed body", |n| n.as_str())
            );
            commands.entity(entity).try_despawn();
        }
    }
}
