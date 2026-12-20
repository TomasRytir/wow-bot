use crate::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Yards(pub f32);

impl Yards {
    pub const fn new(value: f32) -> Self {
        Self(value)
    }
    pub fn between(a: Vec3, b: Vec3) -> Option<Self> {
        if !a.is_finite() || !b.is_finite() {
            return None;
        }
        let distance = a.distance(b);
        distance.is_finite().then_some(Self(distance))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn between_rejects_nonfinite_or_unrepresentable_distance() {
        let origin = Vec3::default();
        assert_eq!(Yards::between(origin, origin), Some(Yards::new(0.0)));
        assert_eq!(
            Yards::between(origin, Vec3::new(f32::INFINITY, 0.0, 0.0)),
            None
        );
        assert_eq!(Yards::between(origin, Vec3::new(0.0, f32::NAN, 0.0)), None);
        assert_eq!(
            Yards::between(
                Vec3::new(-f32::MAX, 0.0, 0.0),
                Vec3::new(f32::MAX, 0.0, 0.0)
            ),
            None
        );
    }
}
