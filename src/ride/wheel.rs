//! A player at the wheel (`RideRules::driven`): point the stick where the car should go,
//! and it turns and goes there. Pure.

use bevy::math::Vec2;

/// Radians a second at speed.
const TURN: f32 = 2.4;
/// Speeding up and braking, m/s².
const PULL: f32 = 4.0;
const BRAKE: f32 = 9.0;
/// Backwards, at most.
const REVERSE: f32 = 1.8;
/// Further round than this from where it points, the car backs up instead.
const BEHIND: f32 = 2.3;
/// The car's corners and middle, ahead and across: what must be on open ground.
const BODY: [Vec2; 6] = [
    Vec2::new(0.95, 0.38),
    Vec2::new(0.95, -0.38),
    Vec2::new(0.0, 0.42),
    Vec2::new(0.0, -0.42),
    Vec2::new(-0.95, 0.38),
    Vec2::new(-0.95, -0.38),
];

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Car {
    pub at: Vec2,
    /// Which way it points.
    pub dir: Vec2,
    /// Along `dir`; negative is backwards.
    pub speed: f32,
}

impl Car {
    /// How much of it is somewhere it can't be.
    fn blocked(&self, open: &dyn Fn(Vec2) -> bool) -> usize {
        BODY.iter()
            .filter(|p| !open(self.at + self.dir * p.x + self.dir.perp() * p.y))
            .count()
    }

    /// A step towards `wish` (which way, and how hard: 0 to 1 long), at most `top` fast.
    /// Returns it and whether it hit something.
    pub fn step(self, wish: Vec2, top: f32, dt: f32, open: &dyn Fn(Vec2) -> bool) -> (Self, bool) {
        let throttle = wish.length().min(1.0);
        let off = if throttle > 0.05 {
            self.dir.angle_to(wish)
        } else {
            0.0
        };
        let backing = off.abs() > BEHIND && self.speed < 1.0;
        let target = if throttle <= 0.05 {
            0.0
        } else if backing {
            -REVERSE.min(top) * throttle
        } else {
            // Slower round a corner.
            top * throttle * off.cos().max(0.4)
        };
        let slowing = self.speed.abs() > target.abs() || self.speed * target < 0.0;
        let pull = if slowing { BRAKE } else { PULL } * dt;
        let speed = self.speed + (target - self.speed).clamp(-pull, pull);

        // Backing up, the tail goes where the stick points.
        let to = if backing {
            (-self.dir).angle_to(wish)
        } else {
            off
        };
        let turn = TURN * dt * (speed.abs() / 1.5).min(1.0);
        let dir = Vec2::from_angle(to.clamp(-turn, turn))
            .rotate(self.dir)
            .normalize_or(self.dir);

        let was = self.blocked(open);
        let go = dir * speed * dt;
        let full = Self {
            at: self.at + go,
            dir,
            speed,
        };
        // Stuck already (a tile closed under it), it may still get out.
        if full.blocked(open) <= was {
            return (full, false);
        }
        // Along the wall, or at least without turning into it.
        let tries = [
            (Vec2::new(go.x, 0.0), dir),
            (Vec2::new(0.0, go.y), dir),
            (go, self.dir),
            (Vec2::new(go.x, 0.0), self.dir),
            (Vec2::new(0.0, go.y), self.dir),
        ];
        for (by, dir) in tries {
            let slid = Self {
                at: self.at + by,
                dir,
                speed: speed * 0.94,
            };
            if by.length() > go.length() * 0.3 && slid.blocked(open) <= was {
                return (slid, false);
            }
        }
        let hit = speed.abs() > 1.0;
        (
            Self {
                speed: -speed * 0.3,
                ..self
            },
            hit,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.05;

    fn drive(mut car: Car, wish: Vec2, secs: f32, open: &dyn Fn(Vec2) -> bool) -> Car {
        for _ in 0..(secs / DT) as usize {
            car = car.step(wish, 5.0, DT, open).0;
        }
        car
    }

    fn parked() -> Car {
        Car {
            at: Vec2::ZERO,
            dir: Vec2::X,
            speed: 0.0,
        }
    }

    #[test]
    fn it_goes_where_the_stick_points_and_stops_without_it() {
        for wish in [Vec2::X, Vec2::Y, Vec2::NEG_Y, Vec2::new(-0.3, 0.95)] {
            let car = drive(parked(), wish.normalize(), 4.0, &|_| true);
            assert!(car.dir.dot(wish.normalize()) > 0.99, "{wish}: {car:?}");
            assert!(car.speed > 4.5 && car.at.dot(wish) > 5.0, "{wish}: {car:?}");
            let stopped = drive(car, Vec2::ZERO, 2.0, &|_| true);
            assert!(stopped.speed.abs() < 0.01);
        }
    }

    #[test]
    fn straight_back_is_reverse() {
        let car = drive(parked(), Vec2::NEG_X, 2.0, &|_| true);
        assert!(car.speed < -1.0 && car.at.x < -1.0 && car.dir.x > 0.9, "{car:?}");
    }

    #[test]
    fn walls_stop_it_and_it_gets_away_from_them() {
        let open = |p: Vec2| p.x < 4.0;
        let car = drive(parked(), Vec2::X, 5.0, &open);
        assert!(car.at.x + 0.95 <= 4.0 && car.at.x > 1.5, "{car:?}");
        let away = drive(car, Vec2::NEG_X, 3.0, &open);
        assert!(away.at.x < car.at.x - 1.0, "{away:?}");
    }

    #[test]
    fn it_slides_along_a_wall() {
        let open = |p: Vec2| p.y < 1.0;
        let car = drive(parked(), Vec2::new(0.9, 0.44), 4.0, &open);
        assert!(car.at.x > 6.0, "{car:?}");
    }
}
