//! Filter looks: named grade presets.
//!
//! Reference filters are 3D LUTs. This pipeline has no LUT texture yet, so the same
//! idea is expressed with the grade's four parameters: a look applies in the
//! preview and the export through the one path that already exists, and every
//! application is an ordinary `SetEffect` edit, so undo works unchanged. When a
//! LUT node lands, `params()` can return its coefficients instead and the UI and
//! edit model stay as they are.

use crate::state::GradeParams;

/// Filter categories, reduced to what four grade parameters can
/// express. Order is the menu order, Original first.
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
}

impl Look {
    pub const ALL: [Look; 9] = [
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
    pub fn params(self) -> GradeParams {
        match self {
            Look::Original => GradeParams::default(),
            // Muted, contrasty, slightly lifted shadows.
            Look::Cinema => GradeParams {
                exposure: -0.05,
                contrast: 1.18,
                saturation: 0.9,
                gamma: 1.05,
            },
            // Warm and saturated, as food filters are.
            Look::Food => GradeParams {
                exposure: 0.1,
                contrast: 1.05,
                saturation: 1.55,
                gamma: 0.98,
            },
            // Airy and bright.
            Look::Light => GradeParams {
                exposure: 0.18,
                contrast: 0.95,
                saturation: 1.15,
                gamma: 0.92,
            },
            // Flat and gentle on skin.
            Look::Person => GradeParams {
                exposure: 0.05,
                contrast: 0.97,
                saturation: 1.1,
                gamma: 1.02,
            },
            // Faded, low contrast.
            Look::Retro => GradeParams {
                exposure: -0.02,
                contrast: 0.9,
                saturation: 0.8,
                gamma: 1.15,
            },
            // Deep and clean.
            Look::Scenery => GradeParams {
                exposure: 0.02,
                contrast: 1.12,
                saturation: 1.5,
                gamma: 1.0,
            },
            // Bright and punchy.
            Look::Travel => GradeParams {
                exposure: 0.08,
                contrast: 1.08,
                saturation: 1.45,
                gamma: 0.95,
            },
            // Maximum colour.
            Look::Vivid => GradeParams {
                exposure: 0.0,
                contrast: 1.15,
                saturation: 1.8,
                gamma: 1.0,
            },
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
        let mut seen: Vec<[f32; 4]> = Vec::new();
        for look in Look::ALL {
            let values = look.params().to_array();
            for value in values {
                assert!(value.is_finite(), "{} has a non-finite parameter", look.name());
            }
            if look != Look::Original {
                assert!(
                    !seen.contains(&values),
                    "{} duplicates another look",
                    look.name()
                );
            }
            seen.push(values);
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
