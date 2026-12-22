//! The six length units of a 3MF model.

/// A unit of the format; the default of a model without a `unit` is the millimeter.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum ModelUnit {
    Micron,
    #[default]
    Millimeter,
    Centimeter,
    Inch,
    Foot,
    Meter,
}

const UNITS: [ModelUnit; 6] = [
    ModelUnit::Micron,
    ModelUnit::Millimeter,
    ModelUnit::Centimeter,
    ModelUnit::Inch,
    ModelUnit::Foot,
    ModelUnit::Meter,
];

/// The relative roundoff between two computations of the same unit scale.
const SAME_UNIT: f64 = 1e-12;

impl ModelUnit {
    /// The value of the `unit` attribute; `ModelUnit::Inch.name() == "inch"`.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Micron => "micron",
            Self::Millimeter => "millimeter",
            Self::Centimeter => "centimeter",
            Self::Inch => "inch",
            Self::Foot => "foot",
            Self::Meter => "meter",
        }
    }
    /// The unit in meters; `ModelUnit::Inch.meters() == 0.0254`.
    pub(super) const fn meters(self) -> f64 {
        match self {
            Self::Micron => 1e-6,
            Self::Millimeter => 0.001,
            Self::Centimeter => 0.01,
            Self::Inch => 0.0254,
            Self::Foot => 0.3048,
            Self::Meter => 1.0,
        }
    }
    /// The unit of an attribute value; `ModelUnit::from_name("inch")`.
    pub(super) fn from_name(name: &str) -> Option<Self> {
        UNITS.into_iter().find(|unit| unit.name() == name)
    }
    /// The unit of a scale to meters; `ModelUnit::from_meters(0.0254)`.
    pub(super) fn from_meters(meters: f64) -> Option<Self> {
        UNITS
            .into_iter()
            .find(|unit| (meters / unit.meters() - 1.0).abs() < SAME_UNIT)
    }
}

#[cfg(test)]
mod tests {
    use super::{ModelUnit, UNITS};

    #[test]
    fn names_and_scales_give_the_unit_back() {
        for unit in UNITS {
            assert_eq!(ModelUnit::from_name(unit.name()), Some(unit));
            assert_eq!(ModelUnit::from_meters(unit.meters()), Some(unit));
        }
        assert_eq!(ModelUnit::from_meters(25.4 / 1000.0), Some(ModelUnit::Inch));
        assert_eq!(ModelUnit::from_meters(0.9144), None);
        assert_eq!(ModelUnit::from_meters(-1.0), None);
        assert_eq!(ModelUnit::from_name("yard"), None);
    }
}
