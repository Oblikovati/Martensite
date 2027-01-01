//! Shared transformation helpers for lock-free direct curve and surface evaluators (#741).
use crate::geom::{GeomSurfaceD1, GeomSurfaceD2};
use martensite_tkmath::gp::{Point3, Transform3, TransformForm, Vector3};

/// Filters out identity transforms so untransformed adaptors incur zero math overhead.
#[inline]
pub(super) fn non_identity(trsf: Option<Transform3>) -> Option<Transform3> {
    trsf.filter(|t| t.form() != TransformForm::Identity)
}

/// Bitwise equality check for optional non-identity `Transform3` snapshots.
pub(super) fn trsf_bits_eq(left: Option<Transform3>, right: Option<Transform3>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(a), Some(b)) => same_transform(a, b),
        _ => false,
    }
}

fn same_transform(a: Transform3, b: Transform3) -> bool {
    if a.form() != b.form() || a.scale_factor().to_bits() != b.scale_factor().to_bits() {
        return false;
    }
    for row in 1..=3 {
        for col in 1..=4 {
            let lhs = a.value(row, col).ok().map(f64::to_bits);
            let rhs = b.value(row, col).ok().map(f64::to_bits);
            if lhs != rhs {
                return false;
            }
        }
    }
    true
}

/// Applies `trsf` to a `GeomSurfaceD1` evaluation result.
#[inline]
pub(super) fn d1_transformed(mut result: GeomSurfaceD1, trsf: Transform3) -> GeomSurfaceD1 {
    result.point = result.point.transformed(trsf);
    result.d1u = result.d1u.transformed(trsf);
    result.d1v = result.d1v.transformed(trsf);
    result
}

/// Applies `trsf` to a `GeomSurfaceD2` evaluation result.
#[inline]
pub(super) fn d2_transformed(mut result: GeomSurfaceD2, trsf: Transform3) -> GeomSurfaceD2 {
    result.point = result.point.transformed(trsf);
    for vector in [
        &mut result.d1u,
        &mut result.d1v,
        &mut result.d2u,
        &mut result.d2v,
        &mut result.d2uv,
    ] {
        *vector = vector.transformed(trsf);
    }
    result
}

/// Applies an optional `trsf` to a `(Point3, Vector3)` curve D1 pair.
#[inline]
pub(super) fn curve_d1_transformed(
    (point, d1): (Point3, Vector3),
    trsf: Option<Transform3>,
) -> (Point3, Vector3) {
    match trsf {
        Some(t) => (point.transformed(t), d1.transformed(t)),
        None => (point, d1),
    }
}

/// Applies an optional `trsf` to a `(Point3, Vector3, Vector3)` curve D2 triple.
#[inline]
pub(super) fn curve_d2_transformed(
    (point, d1, d2): (Point3, Vector3, Vector3),
    trsf: Option<Transform3>,
) -> (Point3, Vector3, Vector3) {
    match trsf {
        Some(t) => (point.transformed(t), d1.transformed(t), d2.transformed(t)),
        None => (point, d1, d2),
    }
}
