//! Where the car drives: a line of points, by the distance along it. Pure.

use bevy::math::Vec2;

/// How far ahead and behind the car looks for which way it points: corners are taken
/// smoothly rather than snapped round.
const LOOK: f32 = 1.4;

#[derive(Debug, Clone, Default)]
pub struct Route {
    points: Vec<Vec2>,
    /// The distance along the route at each point.
    along: Vec<f32>,
}

impl Route {
    pub fn new(points: impl IntoIterator<Item = Vec2>) -> Self {
        let mut route = Self::default();
        for at in points {
            let so_far = match (route.points.last(), route.along.last()) {
                (Some(last), Some(so_far)) if last.distance(at) > 1e-3 => {
                    so_far + last.distance(at)
                }
                (Some(_), _) => continue,
                _ => 0.0,
            };
            route.points.push(at);
            route.along.push(so_far);
        }
        route
    }

    pub fn length(&self) -> f32 {
        self.along.last().copied().unwrap_or(0.0)
    }

    /// The point `along` metres down the route, held to its ends.
    fn point(&self, along: f32) -> Vec2 {
        let next = self.along.partition_point(|&a| a < along);
        let last = self.points.last().copied().unwrap_or_default();
        let Some((&b, &to)) = self.points.get(next).zip(self.along.get(next)) else {
            return last;
        };
        let Some((&a, &from)) = next
            .checked_sub(1)
            .and_then(|i| self.points.get(i).zip(self.along.get(i)))
        else {
            return b;
        };
        a.lerp(b, (along - from) / (to - from))
    }

    /// How far along the route the point nearest `to` is.
    pub fn nearest(&self, to: Vec2) -> f32 {
        let ends = self.points.iter().zip(&self.along);
        ends.clone()
            .zip(ends.skip(1))
            .map(|((&a, &from), (&b, _))| {
                let on = (to - a).dot(b - a) / (b - a).length_squared();
                let on = on.clamp(0.0, 1.0);
                (a.lerp(b, on).distance(to), from + on * a.distance(b))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map_or(0.0, |(_, along)| along)
    }

    /// Where the car is `along` metres in, and which way it points.
    pub fn at(&self, along: f32) -> (Vec2, Vec2) {
        let (behind, ahead) = (self.point(along - LOOK), self.point(along + LOOK));
        // Cutting the corner a little, as a car does.
        let at = (behind + self.point(along) * 2.0 + ahead) / 4.0;
        (at, (ahead - behind).normalize_or(Vec2::Y))
    }
}

/// How fast the car goes with `hanging` monsters on it.
pub fn dragged(speed: f32, hanging: usize) -> f32 {
    speed * (1.0 / (1.0 + 0.3 * hanging as f32)).max(0.25)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_from_end_to_end_without_a_jump() {
        let route = Route::new([(0.0, 0.0), (10.0, 0.0), (10.0, 0.0), (10.0, 10.0)].map(Vec2::from));
        assert_eq!(route.length(), 20.0);
        let mut last = route.at(0.0);
        assert!(last.0.distance(Vec2::ZERO) < 0.5);
        for i in 1..=200 {
            let now = route.at(i as f32 * 0.1);
            assert!(now.0.distance(last.0) < 0.11, "{last:?} to {now:?}");
            assert!(now.1.angle_to(last.1).abs() < 0.3, "{last:?} to {now:?}");
            last = now;
        }
        assert!(last.0.distance(Vec2::new(10.0, 10.0)) < 0.5);
        assert!(last.1.distance(Vec2::Y) < 1e-3);
    }

    #[test]
    fn monsters_on_the_car_slow_it_but_never_stop_it() {
        let speeds: Vec<f32> = (0..20).map(|n| dragged(4.0, n)).collect();
        assert_eq!(speeds[0], 4.0);
        assert!(speeds.windows(2).all(|w| w[0] >= w[1]) && speeds[19] >= 1.0);
    }

    #[test]
    fn the_nearest_point_is_found_from_off_the_road() {
        let route = Route::new([(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)].map(Vec2::from));
        assert_eq!(route.nearest(Vec2::new(4.0, 2.0)), 4.0);
        assert_eq!(route.nearest(Vec2::new(13.0, 7.0)), 17.0);
        assert_eq!(route.nearest(Vec2::new(-5.0, 0.0)), 0.0);
    }

    #[test]
    fn an_empty_route_is_no_trouble() {
        assert_eq!(Route::new([]).at(3.0).0, Vec2::ZERO);
    }
}
