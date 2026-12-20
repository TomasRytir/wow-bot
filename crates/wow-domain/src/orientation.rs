use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Radians(pub f32);

impl Radians {
    pub fn normalized(value: f32) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        let angle = value.rem_euclid(TAU);
        // A small negative input can round up to a full turn.
        Some(Self(if angle >= TAU { 0.0 } else { angle }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounded_full_turn_is_canonical_zero() {
        assert_eq!(Radians::normalized(-f32::EPSILON), Some(Radians(0.0)));
        assert_eq!(Radians::normalized(TAU), Some(Radians(0.0)));
        assert_eq!(Radians::normalized(f32::NAN), None);
        assert_eq!(Radians::normalized(f32::INFINITY), None);
    }

    #[test]
    fn normalization_is_canonical() {
        let a = Radians::normalized(-1.0).unwrap().0;
        let b = Radians::normalized(std::f32::consts::TAU - 1.0).unwrap().0;
        assert!((a - b).abs() < 1e-5);
    }
}
