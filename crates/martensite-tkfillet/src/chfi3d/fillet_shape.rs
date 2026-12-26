//! The shape of the sections of a fillet.

/// The shape of the sections of a fillet surface (`ChFi3dFilletShape`): rational
/// (exact circular arcs), quasi-angular (polynomial with a quasi-angular
/// parametrization) or polynomial; `FilletShape::Polynomial as i32 == 2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum FilletShape {
    /// `ChFi3dRational`.
    Rational = 0,
    /// `ChFi3dQuasiAngular`.
    QuasiAngular = 1,
    /// `ChFi3dPolynomial`.
    Polynomial = 2,
}

/// Geometric definition of fillet cross-sections for both constant- and variable-radius
/// blends.
///
/// - [`FilletSectionMode::NormalSection`] (default): each section in the plane normal to
///   the spine is a circular arc of radius `r(t)` tangent to the projected surface normals
///   (matches legacy OCCT replay behavior).
/// - [`FilletSectionMode::RollingBall`]: exact 3D rolling-ball geometry using unprojected
///   3D surface normals (great-circle sections for constant radius, sphere-envelope canal
///   characteristic circles for variable radius).
///
/// ```
/// use martensite_tkfillet::chfi3d::FilletSectionMode;
/// assert_eq!(FilletSectionMode::default(), FilletSectionMode::NormalSection);
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FilletSectionMode {
    /// Circular sections in planes normal to the spine guideline (default).
    #[default]
    NormalSection,
    /// Exact 3D rolling-ball sections (sphere envelope / canal surface for variable radius).
    RollingBall,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn values_follow_the_native_order() {
        assert_eq!(
            [
                FilletShape::Rational as i32,
                FilletShape::QuasiAngular as i32,
                FilletShape::Polynomial as i32
            ],
            [0, 1, 2]
        );
    }

    #[test]
    fn fillet_section_mode_defaults_to_normal_section_and_is_send_sync() {
        assert_send_sync::<FilletSectionMode>();
        assert_eq!(
            FilletSectionMode::default(),
            FilletSectionMode::NormalSection
        );
    }
}
