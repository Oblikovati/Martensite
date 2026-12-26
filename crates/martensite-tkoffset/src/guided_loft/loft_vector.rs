// SPDX-License-Identifier: GPL-2.0-only
//! Point and vector arithmetic of the guided loft, by coordinates (#697).
use martensite_tkmath::gp::{Point3, Vector3};

/// The vector from `to` to `from`: `difference(a, b)` is `a - b`.
pub(super) fn difference(from: Point3, to: Point3) -> Vector3 {
    Vector3::new(from.x() - to.x(), from.y() - to.y(), from.z() - to.z())
}

/// The point `origin + factor * direction`.
pub(super) fn shifted(origin: Point3, direction: Vector3, factor: f64) -> Point3 {
    Point3::new(
        origin.x() + factor * direction.x(),
        origin.y() + factor * direction.y(),
        origin.z() + factor * direction.z(),
    )
}

/// The affine combination `sum(weight_i * point_i)`; the weights must add up to one.
pub(super) fn affine_combination(terms: &[(f64, Point3)]) -> Point3 {
    let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
    for (weight, point) in terms {
        x += weight * point.x();
        y += weight * point.y();
        z += weight * point.z();
    }
    Point3::new(x, y, z)
}

/// The linear combination `sum(weight_i * vector_i)`.
pub(super) fn vector_combination(terms: &[(f64, Vector3)]) -> Vector3 {
    let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
    for (weight, vector) in terms {
        x += weight * vector.x();
        y += weight * vector.y();
        z += weight * vector.z();
    }
    Vector3::new(x, y, z)
}

#[cfg(test)]
mod loft_vector_tests {
    use super::*;

    #[test]
    fn difference_and_shift_are_inverse() {
        let a = Point3::new(1.0, 2.0, 3.0);
        let b = Point3::new(-1.0, 0.5, 2.0);
        let back = shifted(b, difference(a, b), 1.0);
        assert_eq!((back.x(), back.y(), back.z()), (1.0, 2.0, 3.0));
    }

    #[test]
    fn combinations_weight_each_term() {
        let p = affine_combination(&[
            (0.25, Point3::new(4.0, 0.0, 0.0)),
            (0.75, Point3::new(0.0, 4.0, 8.0)),
        ]);
        assert_eq!((p.x(), p.y(), p.z()), (1.0, 3.0, 6.0));
        let v = vector_combination(&[
            (2.0, Vector3::new(1.0, 0.0, 0.0)),
            (-1.0, Vector3::new(0.0, 1.0, 0.0)),
        ]);
        assert_eq!((v.x(), v.y(), v.z()), (2.0, -1.0, 0.0));
    }
}
