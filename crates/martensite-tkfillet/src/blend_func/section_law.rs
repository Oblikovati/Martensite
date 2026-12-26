//! The section laws of a fillet (#698): the curve that joins the two contact points of
//! a section. Every law keeps the contact points of the rolling ball of the radius, so
//! the radius still sets where the blend meets its faces; the law sets only the shape
//! between them.
use martensite_tkernel::standard::Failure;
use std::sync::Arc;

/// Numerical tolerance for normalized `[0, 1]` planar profile endpoints and G1 tangents.
const PROFILE_TOL: f64 = 1.0e-12;

/// The kind name of every section-law decline, so a host can refuse the option by name.
pub const SECTION_LAW_DECLINE: &str = "ChFi3d_SectionLawDecline";

/// A section-law decline: `SECTION_LAW_DECLINE` with the offending value and the
/// expected shape; `section_law_decline("rho = 1.5, expected 0 < rho < 1")`.
pub(crate) fn section_law_decline(detail: &str) -> Failure {
    Failure::with_message(SECTION_LAW_DECLINE, detail)
}

/// Validates and snaps normalized planar rational Bezier poles `[xi, eta, w]`.
fn validate_bezier_poles(poles: &mut [[f64; 3]]) -> Result<(), Failure> {
    if poles.len() < 3 {
        return Err(section_law_decline(&format!(
            "planar profile pole count = {}, expected at least 3 poles (degree >= 2)",
            poles.len()
        )));
    }
    for (idx, &[xi, eta, w]) in poles.iter().enumerate() {
        if !xi.is_finite() || !eta.is_finite() || !w.is_finite() || w <= 0. {
            return Err(section_law_decline(&format!(
                "planar profile pole[{idx}] = [{xi}, {eta}, {w}], expected finite coordinates and weight > 0"
            )));
        }
    }
    let last = poles.len() - 1;
    let [x0, y0, _] = poles[0];
    if x0.abs() > PROFILE_TOL || y0.abs() > PROFILE_TOL {
        return Err(section_law_decline(&format!(
            "planar profile start pole = ({x0}, {y0}), expected (0, 0)"
        )));
    }
    let [xn, yn, _] = poles[last];
    if (xn - 1.).abs() > PROFILE_TOL || (yn - 1.).abs() > PROFILE_TOL {
        return Err(section_law_decline(&format!(
            "planar profile end pole = ({xn}, {yn}), expected (1, 1)"
        )));
    }
    let [x1, y1, _] = poles[1];
    if y1.abs() > PROFILE_TOL || x1 <= PROFILE_TOL {
        return Err(section_law_decline(&format!(
            "planar profile second pole = ({x1}, {y1}), expected G1 tangency (xi_1 > 0, eta_1 = 0)"
        )));
    }
    let [xp, yp, _] = poles[last - 1];
    if (xp - 1.).abs() > PROFILE_TOL || yp >= 1. - PROFILE_TOL {
        return Err(section_law_decline(&format!(
            "planar profile penultimate pole = ({xp}, {yp}), expected G1 tangency (xi_{{n-1}} = 1, eta_{{n-1}} < 1)"
        )));
    }
    poles[0][0] = 0.;
    poles[0][1] = 0.;
    poles[1][1] = 0.;
    poles[last - 1][0] = 1.;
    poles[last][0] = 1.;
    poles[last][1] = 1.;
    Ok(())
}

/// Exact ratio `C(k, j) / C(degree, j) = prod_{m=0}^{j-1} (k - m) / (degree - m)`.
fn bernstein_ratio(k: usize, j: usize, degree: usize) -> f64 {
    let mut ratio = 1.0;
    for m in 0..j {
        ratio *= (k - m) as f64 / (degree - m) as f64;
    }
    ratio
}

/// Highest index with a non-zero coefficient (0 when all entries are zero).
fn effective_degree(coeffs: &[f64]) -> usize {
    coeffs.iter().rposition(|&c| c != 0.).unwrap_or(0)
}

/// Validates power-basis coefficients and returns `(degree, x_end, y_end)`.
fn validate_power_basis(x_coeffs: &[f64], y_coeffs: &[f64]) -> Result<(usize, f64, f64), Failure> {
    if x_coeffs.is_empty() || y_coeffs.is_empty() {
        return Err(section_law_decline(&format!(
            "power-basis lengths = ({}, {}), expected non-empty coefficient slices",
            x_coeffs.len(),
            y_coeffs.len()
        )));
    }
    if x_coeffs.iter().chain(y_coeffs).any(|c| !c.is_finite()) {
        return Err(section_law_decline(
            "power-basis coefficients contain a non-finite value, expected finite f64 coefficients",
        ));
    }
    let degree = effective_degree(x_coeffs).max(effective_degree(y_coeffs));
    if degree < 2 {
        return Err(section_law_decline(&format!(
            "power-basis degree = {degree}, expected degree >= 2"
        )));
    }
    let (x0, y0) = (x_coeffs[0], y_coeffs[0]);
    if x0.abs() > PROFILE_TOL || y0.abs() > PROFILE_TOL {
        return Err(section_law_decline(&format!(
            "power-basis start (X(0), Y(0)) = ({x0}, {y0}), expected (0, 0)"
        )));
    }
    let (x1, y1): (f64, f64) = (x_coeffs.iter().sum(), y_coeffs.iter().sum());
    if x1 <= PROFILE_TOL || y1 <= PROFILE_TOL {
        return Err(section_law_decline(&format!(
            "power-basis end (X(1), Y(1)) = ({x1}, {y1}), expected X(1) > 0 and Y(1) > 0"
        )));
    }
    Ok((degree, x1, y1))
}

/// Normalized planar rational Bezier poles `[xi, eta, weight]` in the corner tangent
/// triangle `(P1, T, P2)`:
/// `Pole_k = (1 - xi_k) * P1 + (xi_k - eta_k) * T + eta_k * P2`.
///
/// Endpoints must satisfy `(xi_0, eta_0) = (0, 0)` and `(xi_n, eta_n) = (1, 1)`,
/// G1 tangency requires `eta_1 = 0, xi_1 > 0` and `xi_{n-1} = 1, eta_{n-1} < 1`,
/// and all weights must be finite and positive.
///
/// ```
/// use martensite_tkfillet::blend_func::PlanarSectionProfile;
/// let prof = PlanarSectionProfile::from_bezier_poles(vec![
///     [0.0, 0.0, 1.0],
///     [1.0, 0.0, 1.0],
///     [1.0, 1.0, 1.0],
/// ])?;
/// assert_eq!(prof.degree(), 2);
/// assert!(!prof.is_rational());
/// # Ok::<(), martensite_tkernel::standard::Failure>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct PlanarSectionProfile {
    poles: Arc<[[f64; 3]]>,
}

impl PlanarSectionProfile {
    /// Constructs a validated profile from normalized rational Bezier poles `[xi, eta, w]`;
    /// declines with `SECTION_LAW_DECLINE` when degree < 2, weights are non-positive, or
    /// endpoints / G1 tangents are violated.
    ///
    /// ```
    /// use martensite_tkfillet::blend_func::PlanarSectionProfile;
    /// let prof = PlanarSectionProfile::from_bezier_poles(vec![
    ///     [0.0, 0.0, 1.0],
    ///     [0.5, 0.0, 1.0],
    ///     [1.0, 0.5, 1.0],
    ///     [1.0, 1.0, 1.0],
    /// ])?;
    /// assert_eq!(prof.poles().len(), 4);
    /// # Ok::<(), martensite_tkernel::standard::Failure>(())
    /// ```
    pub fn from_bezier_poles(mut poles: Vec<[f64; 3]>) -> Result<Self, Failure> {
        validate_bezier_poles(&mut poles)?;
        Ok(Self {
            poles: Arc::from(poles),
        })
    }

    /// Constructs a validated polynomial profile from monomial power-basis coefficients
    /// `X(t) = sum x_coeffs[j] t^j`, `Y(t) = sum y_coeffs[j] t^j` over `t in [0, 1]`,
    /// normalized by `(X(1), Y(1))` and converted exactly to Bernstein poles with unit
    /// weights; declines with `SECTION_LAW_DECLINE` on invalid inputs.
    ///
    /// ```
    /// use martensite_tkfillet::blend_func::PlanarSectionProfile;
    /// let prof = PlanarSectionProfile::from_power_basis(
    ///     &[0.0, 1.0, 0.0, 0.0, 0.0, -9.0 / 5.0, 2.0, -4.0 / 7.0],
    ///     &[0.0, 0.0, 0.0, 2.0, -1.0],
    /// )?;
    /// assert_eq!(prof.degree(), 7);
    /// # Ok::<(), martensite_tkernel::standard::Failure>(())
    /// ```
    pub fn from_power_basis(x_coeffs: &[f64], y_coeffs: &[f64]) -> Result<Self, Failure> {
        let (degree, x1, y1) = validate_power_basis(x_coeffs, y_coeffs)?;
        let mut poles = Vec::with_capacity(degree + 1);
        for k in 0..=degree {
            let (mut xi, mut eta) = (0.0, 0.0);
            for j in 0..=k {
                let ratio = bernstein_ratio(k, j, degree);
                if let Some(&cx) = x_coeffs.get(j) {
                    xi += (cx / x1) * ratio;
                }
                if let Some(&cy) = y_coeffs.get(j) {
                    eta += (cy / y1) * ratio;
                }
            }
            poles.push([xi, eta, 1.0]);
        }
        Self::from_bezier_poles(poles)
    }

    /// The normalized rational Bezier poles `[xi, eta, weight]`; `prof.poles().len()`.
    pub fn poles(&self) -> &[[f64; 3]] {
        &self.poles
    }

    /// The polynomial/rational degree (`poles.len() - 1`); `prof.degree()`.
    pub fn degree(&self) -> usize {
        self.poles.len() - 1
    }

    /// Whether any pole has a non-unit weight (`|w - 1| > 1e-12`); `prof.is_rational()`.
    pub fn is_rational(&self) -> bool {
        self.poles.iter().any(|p| (p[2] - 1.0).abs() > PROFILE_TOL)
    }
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

/// The section law of a fillet contour (#698, #699).
///
/// ```
/// use martensite_tkfillet::blend_func::{ConicRho, SectionLaw};
/// let law = SectionLaw::Conic(ConicRho::new(0.5)?);
/// assert!(!law.is_circular());
/// assert!(SectionLaw::default().is_circular());
/// # Ok::<(), martensite_tkernel::standard::Failure>(())
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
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
    /// A validated planar rational Bezier section profile normalized in `(P1, T, P2)` (#699).
    CustomPlanar(PlanarSectionProfile),
}

impl SectionLaw {
    /// Whether the sections are circular arcs, the only law of the closed-form
    /// particular cases; `SectionLaw::Circular.is_circular()`.
    pub fn is_circular(&self) -> bool {
        *self == Self::Circular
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

    #[test]
    fn power_basis_builds_zero_end_curvature_degree_7_profile() {
        let prof = PlanarSectionProfile::from_power_basis(
            &[0., 1., 0., 0., 0., -9. / 5., 2., -4. / 7.],
            &[0., 0., 0., 2., -1.],
        )
        .unwrap();
        assert_eq!(prof.degree(), 7);
        assert!(!prof.is_rational());
        assert_eq!(prof.poles()[0], [0., 0., 1.]);
        assert_eq!(prof.poles()[7], [1., 1., 1.]);
        // Zero end curvature: eta_0 = eta_1 = eta_2 = 0 and xi_5 = xi_6 = xi_7 = 1.
        for (k, pole) in prof.poles()[0..3].iter().enumerate() {
            assert!(pole[1].abs() < 1e-12, "k={k}");
        }
        for (k, pole) in prof.poles()[5..8].iter().enumerate() {
            assert!((pole[0] - 1.).abs() < 1e-12, "k={}", k + 5);
        }
    }

    #[test]
    fn invalid_planar_profiles_are_declined_by_name() {
        let bad_poles = [
            vec![[0., 0., 1.], [1., 1., 1.]],
            vec![[0.1, 0., 1.], [1., 0., 1.], [1., 1., 1.]],
            vec![[0., 0., 1.], [1., 0., 1.], [1., 0.9, 1.]],
            vec![[0., 0., 1.], [0.5, 0.2, 1.], [1., 0.5, 1.], [1., 1., 1.]],
            vec![[0., 0., 1.], [0.5, 0., 1.], [0.8, 0.5, 1.], [1., 1., 1.]],
            vec![[0., 0., 1.], [1., 0., 0.], [1., 1., 1.]],
            vec![[0., 0., 1.], [1., 0., f64::NAN], [1., 1., 1.]],
        ];
        for poles in bad_poles {
            let err = PlanarSectionProfile::from_bezier_poles(poles).unwrap_err();
            assert_eq!(err.exception_type(), SECTION_LAW_DECLINE);
        }
        let err = PlanarSectionProfile::from_power_basis(&[], &[0., 0., 1.]).unwrap_err();
        assert_eq!(err.exception_type(), SECTION_LAW_DECLINE);
        let err = PlanarSectionProfile::from_power_basis(&[0., 1.], &[0., 1.]).unwrap_err();
        assert_eq!(err.exception_type(), SECTION_LAW_DECLINE);
    }
}
