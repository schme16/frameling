//! What kind of Quill he is, as three leanings. For now they are all in the middle, so every doing is weighed the same; the way they grow
//! with how you draw comes later and will sit here. The brain already asks (`mul`), so nothing else changes when it does.

use super::objects::Kind;

/// Each leaning runs from -1 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Personality {
    /// Dreamy and cosy (-1) to zippy and bouncy (1).
    pub energy_style: f32,
    /// Painterly (-1) to pixel and sprite-crafty (1).
    pub craft_style: f32,
    /// Quiet and shy (-1) to a show-off who likes company (1).
    pub social_style: f32,
}

impl Personality {
    /// How much more or less he fancies a kind of doing, from 0.70 to 1.35. A leaning of 1 is worth a third more of what it likes, and a
    /// little less of what it doesn't.
    pub fn mul(&self, kind: Kind) -> f32 {
        let (e, s) = (self.energy_style.clamp(-1.0, 1.0), self.social_style.clamp(-1.0, 1.0));
        let m = match kind {
            Kind::Play | Kind::Stroll => 1.0 + 0.35 * e,
            Kind::Sleep | Kind::Rest => 1.0 - 0.3 * e,
            Kind::Social => 1.0 + 0.35 * s,
            Kind::Look | Kind::Create | Kind::Snack => 1.0,
        };
        m.clamp(0.70, 1.35)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_quill_weighs_everything_the_same_and_a_leaning_stays_in_range() {
        let none = Personality::default();
        for k in [Kind::Sleep, Kind::Rest, Kind::Look, Kind::Play, Kind::Snack, Kind::Create, Kind::Social, Kind::Stroll] {
            assert_eq!(none.mul(k), 1.0);
        }
        let zippy = Personality { energy_style: 1.0, social_style: 1.0, ..Default::default() };
        assert!(zippy.mul(Kind::Play) > 1.3 && (zippy.mul(Kind::Sleep) - 0.7).abs() < 1e-6);
        let wild = Personality { energy_style: 50.0, social_style: -50.0, craft_style: 0.0 };
        for k in [Kind::Sleep, Kind::Play, Kind::Social] {
            assert!((0.70..=1.35).contains(&wild.mul(k)));
        }
    }
}
