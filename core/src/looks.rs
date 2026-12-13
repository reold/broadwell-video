//! Filter looks: named grade presets, and the eight LUTs in `assets/luts/`.
//!
//! A look is still just a `GradeParams`: the presets fill the four sliders, and
//! the LUT looks set the sliders to identity and name a table index. Both apply
//! through the same `grade.wgsl` / `grade_y` / `grade_uv` path, and both are an
//! ordinary `SetEffect` edit, so undo and the export need no special case.

use crate::state::GradeParams;

/// Filter categories. The first nine are sliders; the last eight name a table
/// from `lut::PACK`. Order is the menu order, Original first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Look {
    Original,
    Cinema,
    Food,
    Light,
    Person,
    Retro,
    Scenery,
    Travel,
    Vivid,
    CoastalMist,
    EmberPortrait,
    GoldenHourGlow,
    InkStone,
    MidnightCity,
    RoseFade,
    SageGarden,
    SilverRain,
}

impl Look {
    pub const ALL: [Look; 17] = [
        Look::Original,
        Look::Cinema,
        Look::Food,
        Look::Light,
        Look::Person,
        Look::Retro,
        Look::Scenery,
        Look::Travel,
        Look::Vivid,
        Look::CoastalMist,
        Look::EmberPortrait,
        Look::GoldenHourGlow,
        Look::InkStone,
        Look::MidnightCity,
        Look::RoseFade,
        Look::SageGarden,
        Look::SilverRain,
    ];

    /// The nine looks that only move the sliders, in menu order.
    pub const PRESETS: [Look; 9] = [
        Look::Original,
        Look::Cinema,
        Look::Food,
        Look::Light,
        Look::Person,
        Look::Retro,
        Look::Scenery,
        Look::Travel,
        Look::Vivid,
    ];

    /// The vendored pack's looks, in menu order. Index `i` here is table
    /// `i + 1`, which is what `lut::PACK` holds.
    pub const LUTS: [Look; 8] = [
        Look::CoastalMist,
        Look::EmberPortrait,
        Look::GoldenHourGlow,
        Look::InkStone,
        Look::MidnightCity,
        Look::RoseFade,
        Look::SageGarden,
        Look::SilverRain,
    ];

    /// Which table this look samples: 0 for none, else `1..=8` into `lut::PACK`.
    pub fn lut_index(self) -> u8 {
        Look::LUTS
            .iter()
            .position(|look| *look == self)
            .map(|i| i as u8 + 1)
            .unwrap_or(0)
    }

    pub fn name(self) -> &'static str {
        match self {
            Look::Original => "Original",
            Look::Cinema => "Cinema",
            Look::Food => "Food",
            Look::Light => "Light",
            Look::Person => "Person",
            Look::Retro => "Retro",
            Look::Scenery => "Scenery",
            Look::Travel => "Travel",
            Look::Vivid => "Vivid",
            Look::CoastalMist => "Coastal Mist",
            Look::EmberPortrait => "Ember Portrait",
            Look::GoldenHourGlow => "Golden Hour Glow",
            Look::InkStone => "Ink Stone",
            Look::MidnightCity => "Midnight City",
            Look::RoseFade => "Rose Fade",
            Look::SageGarden => "Sage Garden",
            Look::SilverRain => "Silver Rain",
        }
    }

    pub fn from_name(name: &str) -> Option<Look> {
        Look::ALL
            .iter()
            .copied()
            .find(|look| look.name().eq_ignore_ascii_case(name))
    }

    /// The grade that renders this look. Values stay inside the slider ranges in
    /// `GRADE_CONTROLS`, so a chosen look is always reachable by hand.
    ///
    /// A LUT look sets the sliders to identity: the table was authored to be the
    /// whole look, so grading first would change what its author intended. Its
    /// strength defaults to 1, and the Strength slider can take it back down.
    pub fn params(self) -> GradeParams {
        if self.lut_index() != 0 {
            return GradeParams {
                exposure: 0.0,
                contrast: 1.0,
                saturation: 1.0,
                gamma: 1.0,
                lut: self.lut_index(),
                lut_strength: 1.0,
            };
        }
        match self {
            Look::Original => GradeParams::default(),
            // Muted, contrasty, slightly lifted shadows.
            Look::Cinema => GradeParams {
                exposure: -0.05,
                contrast: 1.18,
                saturation: 0.9,
                gamma: 1.05,
                ..GradeParams::default()
            },
            // Warm and saturated, as food filters are.
            Look::Food => GradeParams {
                exposure: 0.1,
                contrast: 1.05,
                saturation: 1.55,
                gamma: 0.98,
                ..GradeParams::default()
            },
            // Airy and bright.
            Look::Light => GradeParams {
                exposure: 0.18,
                contrast: 0.95,
                saturation: 1.15,
                gamma: 0.92,
                ..GradeParams::default()
            },
            // Flat and gentle on skin.
            Look::Person => GradeParams {
                exposure: 0.05,
                contrast: 0.97,
                saturation: 1.1,
                gamma: 1.02,
                ..GradeParams::default()
            },
            // Faded, low contrast.
            Look::Retro => GradeParams {
                exposure: -0.02,
                contrast: 0.9,
                saturation: 0.8,
                gamma: 1.15,
                ..GradeParams::default()
            },
            // Deep and clean.
            Look::Scenery => GradeParams {
                exposure: 0.02,
                contrast: 1.12,
                saturation: 1.5,
                gamma: 1.0,
                ..GradeParams::default()
            },
            // Bright and punchy.
            Look::Travel => GradeParams {
                exposure: 0.08,
                contrast: 1.08,
                saturation: 1.45,
                gamma: 0.95,
                ..GradeParams::default()
            },
            // Maximum colour.
            Look::Vivid => GradeParams {
                exposure: 0.0,
                contrast: 1.15,
                saturation: 1.8,
                gamma: 1.0,
                ..GradeParams::default()
            },
            // Handled above; listed so adding a variant does not compile by
            // accident.
            Look::CoastalMist
            | Look::EmberPortrait
            | Look::GoldenHourGlow
            | Look::InkStone
            | Look::MidnightCity
            | Look::RoseFade
            | Look::SageGarden
            | Look::SilverRain => unreachable!("a LUT look returns before the match"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_is_the_default_grade() {
        assert_eq!(Look::Original.params(), GradeParams::default());
    }

    #[test]
    fn every_look_is_finite_and_distinct() {
        let mut seen: Vec<([f32; 4], u8)> = Vec::new();
        for look in Look::ALL {
            let params = look.params();
            let values = params.to_array();
            for value in values {
                assert!(value.is_finite(), "{} has a non-finite parameter", look.name());
            }
            assert!(params.lut_strength.is_finite(), "{} strength", look.name());
            let key = (values, params.lut);
            if look != Look::Original {
                assert!(
                    !seen.contains(&key),
                    "{} duplicates another look",
                    look.name()
                );
            }
            seen.push(key);
        }
    }

    #[test]
    fn the_pack_and_the_menu_agree() {
        assert_eq!(Look::PRESETS.len() + Look::LUTS.len(), Look::ALL.len());
        for (i, look) in Look::LUTS.iter().enumerate() {
            assert_eq!(look.lut_index(), i as u8 + 1, "{}", look.name());
            assert_eq!(
                crate::lut::PACK[i].name,
                look.name(),
                "menu order and table order disagree at {i}"
            );
        }
        for look in Look::PRESETS {
            assert_eq!(look.lut_index(), 0, "{} is not a LUT look", look.name());
        }
    }

    #[test]
    fn names_round_trip() {
        for look in Look::ALL {
            assert_eq!(Look::from_name(look.name()), Some(look));
        }
        assert_eq!(Look::from_name("nope"), None);
    }
}
