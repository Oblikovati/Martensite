//! Pole-avoiding exact spherical face construction for arbitrary-valence vertices of `Q`.
use super::shrink::ShrunkPolyhedron;
use super::vec3::{
    Vec3, add, cross, dot, normalize, perpendicular_unit, scale, sub, to_dir3, to_point3,
};
use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topods::{Edge, Face, Wire};
use martensite_tkernel::ncollection::{Array1, HArray1};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::{Geom2dBSplineCurve, Geom2dCurve};
use martensite_tkg3d::geom::{GeomSphericalSurface, GeomSurface};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkgeomalgo::geom2d_api::Interpolate;
use martensite_tkmath::gp::{Axis3, Point2, Vector2};
use std::collections::BTreeMap;
use std::f64::consts::PI;

/// Shared circular arc edge connecting two adjacent faces of `Q` at one endpoint vertex.
#[derive(Clone)]
pub(crate) struct ArcEdgeInfo {
    pub edge: Edge,
    /// Unit radial direction at parameter `t = 0` (`n_left`).
    pub x_axis: Vec3,
    /// Unit radial direction at parameter `t = PI/2` (`u_e x n_left`).
    pub y_axis: Vec3,
    /// Arc sweep angle in `(0, PI)`.
    pub angle: f64,
}

/// Sphere local right-handed basis where the polygon center lies on `-x_axis` (`u = PI, v = 0`).
struct SphereFrame {
    x: Vec3,
    y: Vec3,
    z: Vec3,
}

/// Builds the exact spherical corner face at vertex `v_idx` of `poly` (any valence `k >= 3`),
/// attaching exact 2D pcurves onto the shared circular arc edges.
pub(crate) fn build_sphere_face(
    poly: &ShrunkPolyhedron,
    v_idx: usize,
    radius: f64,
    half_edges: &BTreeMap<(usize, usize), usize>,
    edge_by_pair: &BTreeMap<(usize, usize), usize>,
    arc_edges: &BTreeMap<(usize, usize), ArcEdgeInfo>,
) -> Result<Option<Face>, Failure> {
    let Some(cycle) = incident_face_cycle(poly, v_idx, half_edges, edge_by_pair) else {
        return Ok(None);
    };
    let normals: Vec<Vec3> = cycle
        .iter()
        .map(|&(fi, _, _)| poly.faces[fi].normal)
        .collect();
    let v_pos = poly.vertices[v_idx];
    let Some(center_dir) = hemisphere_center(&normals, v_pos, poly.interior_point) else {
        return Ok(None);
    };
    let Some(frame) = build_pole_free_frame(center_dir) else {
        return Ok(None);
    };
    let ax3 = Axis3::new(to_point3(v_pos), to_dir3(frame.z)?, to_dir3(frame.x)?)?;
    let sphere_surf: Handle<dyn GeomSurface> =
        Handle::new(GeomSphericalSurface::new(ax3, radius)?).into_upcast();
    let tol = precision::confusion();
    let builder = BRepBuilder::default();
    let mut face = Face::default();
    builder.make_face_on_surface(&mut face, &sphere_surf, tol)?;

    let mut wire = Wire::default();
    builder.make_wire(&mut wire);
    for &(_fi, e_idx, forward) in &cycle {
        let Some(info) = arc_edges.get(&(e_idx, v_idx)) else {
            return Ok(None);
        };
        let Some(pcurve) = great_circle_pcurve(&frame, info)? else {
            return Ok(None);
        };
        builder.update_edge_pcurve_on_face(&info.edge, &pcurve, &face, tol)?;
        builder.range_on_face(&info.edge, &face, 0.0, info.angle)?;
        let orient = if forward {
            Orientation::Forward
        } else {
            Orientation::Reversed
        };
        builder.add(&mut wire, &info.edge.oriented(orient))?;
    }
    wire.set_closed(true)?;
    builder.add(&mut face, &wire)?;
    Ok(Some(face))
}

/// Walks the `k >= 3` faces incident to `v_idx` in CCW cyclic order viewed from outside `Q`,
/// returning `(face_idx, shared_edge_to_next_face, arc_is_forward_on_sphere)`.
fn incident_face_cycle(
    poly: &ShrunkPolyhedron,
    v_idx: usize,
    half_edges: &BTreeMap<(usize, usize), usize>,
    edge_by_pair: &BTreeMap<(usize, usize), usize>,
) -> Option<Vec<(usize, usize, bool)>> {
    let inc_count = poly
        .faces
        .iter()
        .filter(|f| f.vertices.contains(&v_idx))
        .count();
    if inc_count < 3 {
        return None;
    }
    let start_face = poly
        .faces
        .iter()
        .position(|f| f.vertices.contains(&v_idx))?;
    let mut cycle = Vec::with_capacity(inc_count);
    let mut cur_face = start_face;
    for _ in 0..inc_count {
        let f = &poly.faces[cur_face];
        let pos = f.vertices.iter().position(|&v| v == v_idx)?;
        let prev_v = f.vertices[(pos + f.vertices.len() - 1) % f.vertices.len()];
        let next_face = *half_edges.get(&(v_idx, prev_v))?;
        let e_idx = *edge_by_pair.get(&(v_idx, prev_v))?;
        let edge = poly.edges[e_idx];
        // When `v_idx == edge.v_end`, `(prev_v -> v_idx)` is on `face_left`, so walking
        // `cur_face -> next_face` goes `n_left -> n_right`, matching the canonical arc direction.
        let forward = edge.v_end == v_idx;
        let expected_cur = if forward {
            edge.face_left
        } else {
            edge.face_right
        };
        let expected_next = if forward {
            edge.face_right
        } else {
            edge.face_left
        };
        if cur_face != expected_cur || next_face != expected_next {
            return None;
        }
        cycle.push((cur_face, e_idx, forward));
        cur_face = next_face;
    }
    if cur_face != start_face {
        return None;
    }
    Some(cycle)
}

/// Finds a unit direction `m` strictly inside the open hemisphere containing all `normals`
/// (`min_j (n_j · m) > 0`), maximizing the angular margin from the equator / poles.
fn hemisphere_center(normals: &[Vec3], v_pos: Vec3, interior_point: Vec3) -> Option<Vec3> {
    let min_dot = |dir: Vec3| {
        normals
            .iter()
            .map(|&n| dot(n, dir))
            .fold(f64::INFINITY, f64::min)
    };
    let radial = normalize(sub(v_pos, interior_point))?;
    let mut sum = [0.0; 3];
    for &n in normals {
        sum = add(sum, n);
    }
    let mut best = radial;
    let mut best_min = min_dot(best);
    if let Some(mean) = normalize(sum) {
        let mean_min = min_dot(mean);
        if mean_min > best_min {
            best = mean;
            best_min = mean_min;
        }
    }
    // Iterative Chebyshev refinement moves `best` away from the tightest normal.
    let mut step = 0.25;
    for _ in 0..24 {
        let worst = normals
            .iter()
            .copied()
            .min_by(|a, b| dot(*a, best).total_cmp(&dot(*b, best)))?;
        if let Some(cand) = normalize(add(best, scale(worst, step))) {
            let cand_min = min_dot(cand);
            if cand_min > best_min {
                best = cand;
                best_min = cand_min;
            } else {
                step *= 0.5;
            }
        } else {
            step *= 0.5;
        }
    }
    if best_min <= 1.0e-5 {
        return None;
    }
    Some(best)
}

/// Places `-center_dir` on the sphere's +X axis so the entire spherical polygon sits near
/// `(u = PI, v = 0)`, strictly away from both poles (`v = ±PI/2`) and the `u = 0/2*PI` seam.
fn build_pole_free_frame(center_dir: Vec3) -> Option<SphereFrame> {
    let x = scale(center_dir, -1.0);
    let z = perpendicular_unit(center_dir)?;
    let y = normalize(cross(z, x))?;
    Some(SphereFrame { x, y, z })
}

/// Evaluates `(u(t), v(t))` and exact analytic `(u'(t), v'(t))` of the great-circle arc on
/// the pole-free sphere frame. Returns `None` if the point ever crosses `x >= -1e-7`.
fn eval_sphere_uv_and_deriv(
    frame: &SphereFrame,
    info: &ArcEdgeInfo,
    t: f64,
) -> Option<(Point2, Vector2)> {
    let (sin_t, cos_t) = martensite_cmath::sincos(t);
    let r = add(scale(info.x_axis, cos_t), scale(info.y_axis, sin_t));
    let dr = add(scale(info.x_axis, -sin_t), scale(info.y_axis, cos_t));
    let (x, y, z) = (dot(r, frame.x), dot(r, frame.y), dot(r, frame.z));
    let (dx, dy, dz) = (dot(dr, frame.x), dot(dr, frame.y), dot(dr, frame.z));
    if x >= -1.0e-7 {
        return None;
    }
    let r_xy_sq = x * x + y * y;
    let r_xy = r_xy_sq.sqrt();
    if r_xy <= 1.0e-7 {
        return None;
    }
    let mut u = martensite_cmath::atan2(y, x);
    if u < 0.0 {
        u += 2.0 * PI;
    }
    let v = martensite_cmath::atan2(z, r_xy);
    let du = (x * dy - y * dx) / r_xy_sq;
    let dv = dz / r_xy;
    Some((Point2::new(u, v), Vector2::new(du, dv)))
}

/// Builds a C2 cubic 2D B-spline pcurve on `[0, info.angle]` whose parameter matches the
/// 3D `GeomCircle` parameter `t` to well below `Precision::Confusion()`.
fn great_circle_pcurve(
    frame: &SphereFrame,
    info: &ArcEdgeInfo,
) -> Result<Option<Handle<dyn Geom2dCurve>>, Failure> {
    let mut n = ((info.angle / 0.06).ceil() as usize + 1).clamp(9, 65);
    while n > 3 && (info.angle / ((n - 1) as f64)) < 1.0e-5 {
        n = (n / 2).max(3);
    }
    if info.angle < 2.0e-5 {
        let Some((uv0, _)) = eval_sphere_uv_and_deriv(frame, info, 0.0) else {
            return Ok(None);
        };
        let Some((uv1, _)) = eval_sphere_uv_and_deriv(frame, info, info.angle) else {
            return Ok(None);
        };
        let seg: Handle<Geom2dBSplineCurve> = crate::chfikpart::pcurve(uv0, uv1, 0.0, info.angle)?;
        return Ok(Some(seg.into_upcast()));
    }
    let mut pts = Array1::with_bounds(1, n as i32)
        .map_err(|e| e.into_failure("convex_polyhedron::great_circle_pcurve"))?;
    let mut pars = Array1::with_bounds(1, n as i32)
        .map_err(|e| e.into_failure("convex_polyhedron::great_circle_pcurve"))?;
    let mut start_tan = Vector2::new(0.0, 0.0);
    let mut end_tan = Vector2::new(0.0, 0.0);
    for i in 0..n {
        let t = if i == 0 {
            0.0
        } else if i + 1 == n {
            info.angle
        } else {
            info.angle * (i as f64) / ((n - 1) as f64)
        };
        let Some((uv, duv)) = eval_sphere_uv_and_deriv(frame, info, t) else {
            return Ok(None);
        };
        if i == 0 {
            start_tan = duv;
        }
        if i + 1 == n {
            end_tan = duv;
        }
        let idx = (i + 1) as i32;
        pts.set_value(idx, uv)
            .map_err(|e| e.into_failure("convex_polyhedron::great_circle_pcurve"))?;
        pars.set_value(idx, t)
            .map_err(|e| e.into_failure("convex_polyhedron::great_circle_pcurve"))?;
    }
    let pts_h = Handle::new(HArray1::from_owned(pts));
    let pars_h = Handle::new(HArray1::from_owned(pars));
    let mut interp = Interpolate::with_parameters(&pts_h, &pars_h, false, 1.0e-12)?;
    interp.load_ends(start_tan, end_tan, false)?;
    interp.perform()?;
    if !interp.is_done() {
        return Ok(None);
    }
    Ok(Some(interp.curve()?.into_upcast()))
}
