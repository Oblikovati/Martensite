//! Compact 3D vector helpers and a 3x3 linear solver for convex polyhedron rounding.
use martensite_tkernel::standard::Failure;
use martensite_tkmath::gp::{Direction3, Point3};

/// A 3D Cartesian coordinate or vector.
pub(crate) type Vec3 = [f64; 3];

#[inline]
pub(crate) fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub(crate) fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub(crate) fn scale(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
pub(crate) fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
pub(crate) fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
pub(crate) fn norm_sq(a: Vec3) -> f64 {
    dot(a, a)
}

#[inline]
pub(crate) fn norm(a: Vec3) -> f64 {
    norm_sq(a).sqrt()
}

/// Normalizes `a`, returning `None` when its length is below `1e-15`.
pub(crate) fn normalize(a: Vec3) -> Option<Vec3> {
    let len = norm(a);
    if len <= 1.0e-15 || !len.is_finite() {
        return None;
    }
    Some([a[0] / len, a[1] / len, a[2] / len])
}

/// Returns a deterministic unit vector orthogonal to unit vector `n`.
pub(crate) fn perpendicular_unit(n: Vec3) -> Option<Vec3> {
    let aux = if n[0].abs() <= n[1].abs() && n[0].abs() <= n[2].abs() {
        [1.0, 0.0, 0.0]
    } else if n[1].abs() <= n[2].abs() {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    normalize(cross(n, aux))
}

#[inline]
pub(crate) fn to_point3(p: Vec3) -> Point3 {
    Point3::new(p[0], p[1], p[2])
}

#[inline]
pub(crate) fn from_point3(p: Point3) -> Vec3 {
    [p.x(), p.y(), p.z()]
}

#[inline]
pub(crate) fn to_dir3(v: Vec3) -> Result<Direction3, Failure> {
    Direction3::new(v[0], v[1], v[2])
}

/// Solves `a * x = b` via Gaussian elimination with partial pivoting.
/// Returns `None` if the system is singular or ill-conditioned.
pub(crate) fn solve_3x3(mut a: [[f64; 3]; 3], mut b: Vec3) -> Option<Vec3> {
    for col in 0..3 {
        let mut pivot_row = col;
        let mut pivot_abs = a[col][col].abs();
        for (row, rvals) in a.iter().enumerate().skip(col + 1) {
            let candidate = rvals[col].abs();
            if candidate > pivot_abs {
                pivot_abs = candidate;
                pivot_row = row;
            }
        }
        if pivot_abs < 1.0e-14 || !pivot_abs.is_finite() {
            return None;
        }
        if pivot_row != col {
            a.swap(col, pivot_row);
            b.swap(col, pivot_row);
        }
        let diag = a[col][col];
        for row in (col + 1)..3 {
            let factor = a[row][col] / diag;
            a[row][col] = 0.0;
            for k in (col + 1)..3 {
                a[row][k] -= factor * a[col][k];
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = [0.0; 3];
    for row in (0..3).rev() {
        let mut sum = b[row];
        for k in (row + 1)..3 {
            sum -= a[row][k] * x[k];
        }
        let val = sum / a[row][row];
        if !val.is_finite() {
            return None;
        }
        x[row] = val;
    }
    Some(x)
}
