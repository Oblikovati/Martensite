//! Closed-form `GeomLine` orthogonal projection and AABB helpers for `Cutting` (#733).
use super::Projections;
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::native::std_min;
use martensite_tkg3d::geom::{GeomCurve, GeomLine, GeomTrimmedCurve};
use martensite_tkg3d::geom_adaptor::GeomAdaptorCurve;
use martensite_tkgeombase::bnd_lib::Add3dCurve;
use martensite_tkmath::bnd::BoundingBox3;
use martensite_tkmath::elclib;
use martensite_tkmath::gp::{Line3, Point3, Vector3};

pub(super) fn unwrap_geom_line(curve: &Handle<dyn GeomCurve>) -> Option<Line3> {
    let mut basis = curve.clone();
    while let Some(trimmed) = basis.downcast_ref::<GeomTrimmedCurve>() {
        basis = trimmed.basis_curve();
    }
    basis.downcast_ref::<GeomLine>().map(GeomLine::lin)
}

pub(super) fn curve_selection_box(
    c3d: &Handle<dyn GeomCurve>,
    (first, last): (f64, f64),
    line: Option<&Line3>,
    tol: f64,
) -> Result<BoundingBox3, Failure> {
    let mut global_box = BoundingBox3::default();
    if let Some(line) = line
        && first <= last
        && !precision::is_infinite(first)
        && !precision::is_infinite(last)
    {
        global_box.add_point(elclib::value(first, line));
        global_box.add_point(elclib::value(last, line));
        global_box.enlarge(tol);
        return Ok(global_box);
    }
    let adaptor = GeomAdaptorCurve::with_range(c3d, first, last)?;
    Add3dCurve::add(&adaptor, tol, &mut global_box)?;
    Ok(global_box)
}

pub(super) fn project_points_on_line(
    line: &Line3,
    (first, last): (f64, f64),
    arr_pnt: &Array1<'_, Point3>,
    worktol: f64,
    is_consider_ends: bool,
    out: &mut Projections,
) {
    let ends = (elclib::value(first, line), elclib::value(last, line));
    let lind = arr_pnt.length();
    for i1 in 1..=lind {
        let pt = arr_pnt[i1];
        let end_d2 = (ends.0.square_distance(&pt), ends.1.square_distance(&pt));
        let ends_count = (is_consider_ends || i1 == 1 || i1 == lind, is_consider_ends);
        let projected = try_interior_line_projection(
            line,
            (first, last),
            end_d2,
            (i1, pt),
            ends_count,
            worktol,
            out,
        );
        if !projected && is_consider_ends {
            nearest_end_points(ends, (first, last), (i1, pt), worktol, out);
        }
    }
}

pub(super) fn nearest_end_points(
    (pfirst, plast): (Point3, Point3),
    range: (f64, f64),
    (i1, pt): (i32, Point3),
    worktol: f64,
    out: &mut Projections,
) {
    let (dist_f2, dist_l2) = (pfirst.square_distance(&pt), plast.square_distance(&pt));
    if std_min(dist_f2, dist_l2) >= worktol * worktol {
        return;
    }
    if dist_f2 < dist_l2 {
        (out.dist[i1], out.para[i1], out.proj[i1]) = (dist_f2.sqrt(), range.0, pfirst);
    } else {
        (out.dist[i1], out.para[i1], out.proj[i1]) = (dist_l2.sqrt(), range.1, plast);
    }
}

fn try_interior_line_projection(
    line: &Line3,
    (first, last): (f64, f64),
    (dist_f2, dist_l2): (f64, f64),
    (i1, pt): (i32, Point3),
    (consider, is_consider_ends): (bool, bool),
    worktol: f64,
    out: &mut Projections,
) -> bool {
    let dir = Vector3::from(line.direction());
    let t = dir.dot(Vector3::between(line.location(), pt));
    let tol_line = precision::confusion();
    if t < first - tol_line || t > last + tol_line {
        return false;
    }
    let pt_proj = line.location().translated(dir * t);
    let sq_dist = pt.square_distance(&pt_proj);
    let dist2_min = if consider {
        std_min(dist_f2, dist_l2)
    } else {
        precision::infinite()
    };
    if sq_dist >= dist2_min {
        return false;
    }
    if sq_dist < worktol * worktol || !is_consider_ends {
        (out.dist[i1], out.para[i1], out.proj[i1]) = (sq_dist.sqrt(), t, pt_proj);
    }
    true
}
