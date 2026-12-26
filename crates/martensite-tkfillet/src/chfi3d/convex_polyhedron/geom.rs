//! Shared geometric helpers built on `martensite_tkmath::gp` and `math::Gauss` (#699).
use super::types::{FanStep, ShrunkFace};
use martensite_tkernel::standard::Failure;
use martensite_tkmath::gp::{Direction3, Point3, Vector3};
use martensite_tkmath::math::{Gauss, Matrix, Vector};
use std::collections::BTreeMap;

/// Scalar projection `dir · pt` treating `pt` as a position vector from the origin.
#[inline]
pub(crate) fn point_dot(dir: Direction3, pt: Point3) -> f64 {
    Vector3::new(pt.x(), pt.y(), pt.z()).dot(Vector3::from(dir))
}

/// Shifts `pt` along unit direction `dir` by signed distance `dist`.
#[inline]
pub(crate) fn shift_point(pt: Point3, dir: Direction3, dist: f64) -> Point3 {
    pt.translated(Vector3::from(dir) * dist)
}

/// Returns a deterministic unit direction orthogonal to `n`.
pub(crate) fn perpendicular_dir(n: Direction3) -> Result<Direction3, Failure> {
    let (ax, ay, az) = (n.x().abs(), n.y().abs(), n.z().abs());
    let aux = if ax <= ay && ax <= az {
        Direction3::X
    } else if ay <= az {
        Direction3::Y
    } else {
        Direction3::Z
    };
    n.crossed(aux)
}

/// Twice the signed area of a planar polygon with outward unit normal `normal`.
pub(crate) fn signed_area2(normal: Direction3, pts: &[Point3]) -> f64 {
    if pts.len() < 3 {
        return 0.0;
    }
    let n = Vector3::from(normal);
    let p0 = pts[0];
    let mut sum = 0.0;
    for pair in pts[1..].windows(2) {
        let e1 = Vector3::between(p0, pair[0]);
        let e2 = Vector3::between(p0, pair[1]);
        sum += n.dot(e1.crossed(e2));
    }
    sum
}

/// Solves `a * x = b` via `martensite_tkmath::math::Gauss`, rejecting singular or
/// non-finite solutions.
pub(crate) fn solve_linear_system(
    a: &Matrix<'_>,
    b: &Vector<'_>,
    min_pivot: f64,
) -> Option<Vector<'static>> {
    let solver = Gauss::with_min_pivot(a, min_pivot).ok()?;
    if !solver.is_done() {
        return None;
    }
    let mut sol = Vector::with_bounds(b.lower(), b.upper()).ok()?;
    solver.solve_into(b, &mut sol).ok()?;
    for idx in sol.lower()..=sol.upper() {
        if !sol.value(idx).ok()?.is_finite() {
            return None;
        }
    }
    Some(sol)
}

/// Walks the `expected_len` faces incident to `v_idx` in CCW order viewed from outside
/// the polyhedron, returning `None` unless the fan closes after visiting every face once.
pub(crate) fn walk_vertex_fan(
    v_idx: usize,
    start_face: usize,
    expected_len: usize,
    faces: &[ShrunkFace],
    half_edges: &BTreeMap<(usize, usize), usize>,
) -> Option<Vec<FanStep>> {
    let mut steps = Vec::with_capacity(expected_len);
    let mut cur_face = start_face;
    for _ in 0..expected_len {
        let step = next_fan_step(v_idx, cur_face, faces, half_edges)?;
        cur_face = step.next_face;
        steps.push(step);
        if cur_face == start_face {
            break;
        }
    }
    (cur_face == start_face && steps.len() == expected_len).then_some(steps)
}

/// Advances one CCW step around `v_idx` from `face_idx` across its incoming edge.
fn next_fan_step(
    v_idx: usize,
    face_idx: usize,
    faces: &[ShrunkFace],
    half_edges: &BTreeMap<(usize, usize), usize>,
) -> Option<FanStep> {
    let verts = &faces[face_idx].vertices;
    let pos = verts.iter().position(|&v| v == v_idx)?;
    let prev_vertex = verts[(pos + verts.len() - 1) % verts.len()];
    let next_face = *half_edges.get(&(v_idx, prev_vertex))?;
    Some(FanStep {
        face: face_idx,
        prev_vertex,
        next_face,
    })
}
