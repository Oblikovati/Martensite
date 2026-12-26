//! The section laws of a fillet (#698): the curve that joins the two contact points of
//! a section. Every law keeps the contact points of the rolling ball of the radius, so
//! the radius still sets where the blend meets its faces; the law sets only the shape
//! between them.
use martensite_tkernel::standard::Failure;

/// The kind name of every section-law decline, so a host can refuse the option by name.
pub const SECTION_LAW_DECLINE: &str = "ChFi3d_SectionLawDecline";

/// A section-law decline: `SECTION_LAW_DECLINE` with the offending value and the
/// expected shape; `section_law_decline("rho = 1.5, expected 0 < rho < 1")`.
pub(crate) fn section_law_decline(detail: &str) -> Failure {
    Failure::with_message(SECTION_LAW_DECLINE, detail)
}

/// The fullness of a conic section, `rho = |M S| / |M T|`, where `M` is the middle of
/// the chord, `T` the apex of the end tangents and `S` the shoulder point of the curve
/// on `M T`. It is validated once, here: `0 < rho < 1`.
///
/// ```
/// use martensite_tkfillet::blend_func::ConicRho;
/// assert_eq!(ConicRho::new(0.5)?.value(), 0.5);
/// assert!(ConicRho::new(1.0).is_err());
/// # Ok::<(), martensite_tkernel::standard::Failure>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConicRho(f64);

impl ConicRho {
    /// The fullness `rho`; a decline outside `]0, 1[` (1 puts the curve on the apex, 0
    /// on the chord, and both are degenerate); `ConicRho::new(0.5)?`.
    pub fn new(rho: f64) -> Result<Self, Failure> {
        if rho > 0. && rho < 1. {
            return Ok(Self(rho));
        }
        Err(section_law_decline(&format!(
            "conic section rho = {rho}, expected 0 < rho < 1"
        )))
    }

    /// The fullness; `ConicRho::new(0.4)?.value() == 0.4`.
    pub fn value(self) -> f64 {
        self.0
    }

    /// The weight of the apex pole of the rational quadratic section,
    /// `w = rho / (1 - rho)`; a parabola (`rho = 0.5`) has `w = 1`.
    ///
    /// ```
    /// use martensite_tkfillet::blend_func::ConicRho;
    /// assert_eq!(ConicRho::new(0.5)?.apex_weight(), 1.0);
    /// # Ok::<(), martensite_tkernel::standard::Failure>(())
    /// ```
    pub fn apex_weight(self) -> f64 {
        self.0 / (1. - self.0)
    }
}

/// The section law of a fillet contour (#698).
///
/// ```
/// use martensite_tkfillet::blend_func::{ConicRho, SectionLaw};
/// let law = SectionLaw::Conic(ConicRho::new(0.5)?);
/// assert!(!law.is_circular());
/// assert!(SectionLaw::default().is_circular());
/// # Ok::<(), martensite_tkernel::standard::Failure>(())
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SectionLaw {
    /// A circular arc of the radius, written as the `FilletShape` of the builder asks.
    #[default]
    Circular,
    /// A rational quadratic conic of fullness `rho` in the triangle of the contact
    /// points and the apex of their tangents: tangent (G1) to both faces.
    Conic(ConicRho),
    /// A quartic curve that is tangent to both faces and has their normal curvature
    /// across the border: curvature continuous (G2) to both faces.
    CurvatureContinuous,
}

impl SectionLaw {
    /// Whether the sections are circular arcs, the only law of the closed-form
    /// particular cases; `SectionLaw::Circular.is_circular()`.
    pub fn is_circular(self) -> bool {
        self == Self::Circular
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rho_is_declined_by_name_outside_the_open_unit_interval() {
        for rho in [0., 1., -0.2, 1.5, f64::NAN] {
            let error = ConicRho::new(rho).unwrap_err();
            assert!(format!("{error:?}").contains(SECTION_LAW_DECLINE), "{rho}");
        }
    }

    #[test]
    fn apex_weight_of_a_parabola_is_one() {
        assert_eq!(ConicRho::new(0.5).unwrap().apex_weight(), 1.);
        assert!((ConicRho::new(0.25).unwrap().apex_weight() - 1. / 3.).abs() < 1e-15);
    }

    #[test]
    fn only_the_default_law_is_circular() {
        assert!(SectionLaw::default().is_circular());
        assert!(!SectionLaw::CurvatureContinuous.is_circular());
    }
}
