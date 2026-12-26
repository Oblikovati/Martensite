//! Pole-avoiding exact spherical face construction for arbitrary-valence vertices of `Q`.
use super::geom::{perpendicular_dir, walk_vertex_fan};
use super::types::{
    ArcEdgeInfo, EdgeEndpointKey, FanStep, GeneratedSurfaceRecord, ShrunkPolyhedron,
};
use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topods::{Face, Wire};
use martensite_tkernel::ncollection::{Array1, HArray1};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::{Geom2dBSplineCurve, Geom2dCurve};
use martensite_tkg3d::geom::{GeomSphericalSurface, GeomSurface};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkgeomalgo::geom2d_api::Interpolate;
use martensite_tkmath::gp::{Axis3, Direction3, Point2, Point3, Vector2, Vector3};
use std::collections::BTreeMap;
use std::f64::consts::PI;

/// Shared topology and tolerances needed to build spherical corner faces.
pub(crate) struct SphereTopology<'a> {
    pub half_edges: &'a BTreeMap<(usize, usize), usize>,
    pub edge_by_pair: &'a BTreeMap<(usize, usize), usize>,
    pub arc_edges: &'a BTreeMap<EdgeEndpointKey, ArcEdgeInfo>,
    pub tol: f64,
    pub param_tol: f64,
}

/// Sphere local right-handed basis where the polygon center lies on `-x` (`u = PI, v = 0`).
struct SphereFrame {
    x: Direction3,
    y: Direction3,
    z: Direction3,
}

/// One oriented boundary arc of a spherical corner polygon.
struct SphereArcStep {
    face: usize,
    edge: usize,
    forward: bool,
}

/// Builds the exact spherical corner face at vertex `v_idx` of `poly` (any valence `k >= 3`),
/// attaching exact 2D pcurves onto the shared circular arc edges.
pub(crate) fn build_sphere_face(
    poly: &ShrunkPolyhedron,
    v_idx: usize,
    radius: f64,
    topo: &SphereTopology<'_>,
) -> Result<Option<GeneratedSurfaceRecord>, Failure> {
    let Some(cycle) = incident_arc_cycle(poly, v_idx, topo) else {
        return Ok(None);
    };
    let normals: Vec<Direction3> = cycle.iter().map(|s| poly.faces[s.face].normal).collect();
    let v_pos = poly.vertices[v_idx];
    let Some(frame) =
        hemisphere_center(&normals, v_pos, poly.interior_point).and_then(build_pole_free_frame)
    else {
        return Ok(None);
    };
    let surf: Handle<dyn GeomSurface> = Handle::new(GeomSphericalSurface::new(
        Axis3::new(v_pos, frame.z, frame.x)?,
        radius,
    )?)
    .into_upcast();
    let Some(face) = build_trimmed_sphere_face(&surf, &frame, v_idx, &cycle, topo)? else {
        return Ok(None);
    };
    Ok(Some(GeneratedSurfaceRecord {
        face,
        surface: surf,
        tolerance: topo.tol,
    }))
}

fn build_trimmed_sphere_face(
    sphere_surf: &Handle<dyn GeomSurface>,
    frame: &SphereFrame,
    v_idx: usize,
    cycle: &[SphereArcStep],
    topo: &SphereTopology<'_>,
) -> Result<Option<Face>, Failure> {
    let builder = BRepBuilder::default();
    let mut face = Face::default();
    builder.make_face_on_surface(&mut face, sphere_surf, topo.tol)?;
    let mut wire = Wire::default();
    builder.make_wire(&mut wire);
    for step in cycle {
        if !attach_sphere_arc(frame, v_idx, step, topo, &face, &mut wire)? {
            return Ok(None);
        }
    }
    wire.set_closed(true)?;
    builder.add(&mut face, &wire)?;
    Ok(Some(face))
}

fn attach_sphere_arc(
    frame: &SphereFrame,
    v_idx: usize,
    step: &SphereArcStep,
    topo: &SphereTopology<'_>,
    face: &Face,
    wire: &mut Wire,
) -> Result<bool, Failure> {
    let Some(info) = topo.arc_edges.get(&EdgeEndpointKey {
        edge: step.edge,
        vertex: v_idx,
    }) else {
        return Ok(false);
    };
    let Some(pcurve) = great_circle_pcurve(frame, info, topo.param_tol)? else {
        return Ok(false);
    };
    let builder = BRepBuilder::default();
    builder.update_edge_pcurve_on_face(&info.edge, &pcurve, face, topo.tol)?;
    builder.range_on_face(&info.edge, face, 0.0, info.angle)?;
    let orient = if step.forward {
        Orientation::Forward
    } else {
        Orientation::Reversed
    };
    builder.add(wire, &info.edge.oriented(orient))?;
    Ok(true)
}

/// Walks the `k >= 3` faces incident to `v_idx` via the shared CCW vertex-fan walker.
fn incident_arc_cycle(
    poly: &ShrunkPolyhedron,
    v_idx: usize,
    topo: &SphereTopology<'_>,
) -> Option<Vec<SphereArcStep>> {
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
    let fan = walk_vertex_fan(v_idx, start_face, inc_count, &poly.faces, topo.half_edges)?;
    fan.into_iter()
        .map(|step| fan_step_to_arc(poly, v_idx, step, topo.edge_by_pair))
        .collect()
}

fn fan_step_to_arc(
    poly: &ShrunkPolyhedron,
    v_idx: usize,
    step: FanStep,
    edge_by_pair: &BTreeMap<(usize, usize), usize>,
) -> Option<SphereArcStep> {
    let edge_idx = *edge_by_pair.get(&(v_idx, step.prev_vertex))?;
    let edge = poly.edges[edge_idx];
    let forward = edge.v_end == v_idx;
    let (expected_cur, expected_next) = if forward {
        (edge.face_left, edge.face_right)
    } else {
        (edge.face_right, edge.face_left)
    };
    (step.face == expected_cur && step.next_face == expected_next).then_some(SphereArcStep {
        face: step.face,
        edge: edge_idx,
        forward,
    })
}

/// Finds a unit direction `m` strictly inside the open hemisphere containing all `normals`.
fn hemisphere_center(
    normals: &[Direction3],
    v_pos: Point3,
    interior_point: Point3,
) -> Option<Direction3> {
    let mut best = initial_hemisphere_guess(normals, v_pos, interior_point)?;
    let mut best_min = min_normal_dot(normals, best);
    let mut step = 0.25;
    for _ in 0..24 {
        let worst = worst_normal(normals, best)?;
        let cand_vec = Vector3::from(best) + Vector3::from(worst) * step;
        if let Ok(cand) = Direction3::from_vector(cand_vec)
            && min_normal_dot(normals, cand) > best_min
        {
            best = cand;
            best_min = min_normal_dot(normals, cand);
        } else {
            step *= 0.5;
        }
    }
    (best_min > 1.0e-5).then_some(best)
}

fn initial_hemisphere_guess(
    normals: &[Direction3],
    v_pos: Point3,
    interior_point: Point3,
) -> Option<Direction3> {
    let radial = Direction3::from_vector(Vector3::between(interior_point, v_pos)).ok()?;
    let mut sum = Vector3::default();
    for &n in normals {
        sum += Vector3::from(n);
    }
    let Ok(mean) = Direction3::from_vector(sum) else {
        return Some(radial);
    };
    if min_normal_dot(normals, mean) > min_normal_dot(normals, radial) {
        Some(mean)
    } else {
        Some(radial)
    }
}

fn min_normal_dot(normals: &[Direction3], dir: Direction3) -> f64 {
    normals
        .iter()
        .map(|&n| n.dot(dir))
        .fold(f64::INFINITY, f64::min)
}

fn worst_normal(normals: &[Direction3], dir: Direction3) -> Option<Direction3> {
    normals
        .iter()
        .copied()
        .min_by(|a, b| a.dot(dir).total_cmp(&b.dot(dir)))
}

/// Places `-center_dir` on the sphere's +X axis so the polygon sits near `(u = PI, v = 0)`.
fn build_pole_free_frame(center_dir: Direction3) -> Option<SphereFrame> {
    let x = center_dir.reversed();
    let z = perpendicular_dir(center_dir).ok()?;
    let y = z.crossed(x).ok()?;
    Some(SphereFrame { x, y, z })
}

/// Evaluates `(u(t), v(t))` and exact analytic `(u'(t), v'(t))` of the great-circle arc.
fn eval_sphere_uv_and_deriv(
    frame: &SphereFrame,
    info: &ArcEdgeInfo,
    t: f64,
) -> Option<(Point2, Vector2)> {
    let (sin_t, cos_t) = martensite_cmath::sincos(t);
    let (xa, ya) = (Vector3::from(info.x_axis), Vector3::from(info.y_axis));
    let (x, y, z) = project_to_frame(frame, xa * cos_t + ya * sin_t);
    let (dx, dy, dz) = project_to_frame(frame, xa * (-sin_t) + ya * cos_t);
    let r_xy_sq = x * x + y * y;
    let r_xy = r_xy_sq.sqrt();
    if x >= -1.0e-7 || r_xy <= 1.0e-7 {
        return None;
    }
    let u = martensite_cmath::atan2(y, x);
    let u = if u < 0.0 { u + 2.0 * PI } else { u };
    let v = martensite_cmath::atan2(z, r_xy);
    Some((
        Point2::new(u, v),
        Vector2::new((x * dy - y * dx) / r_xy_sq, dz / r_xy),
    ))
}

fn project_to_frame(frame: &SphereFrame, v: Vector3) -> (f64, f64, f64) {
    (
        v.dot(Vector3::from(frame.x)),
        v.dot(Vector3::from(frame.y)),
        v.dot(Vector3::from(frame.z)),
    )
}

/// Builds a C2 cubic 2D B-spline pcurve on `[0, info.angle]` matching the 3D circle parameter.
fn great_circle_pcurve(
    frame: &SphereFrame,
    info: &ArcEdgeInfo,
    param_tol: f64,
) -> Result<Option<Handle<dyn Geom2dCurve>>, Failure> {
    if info.angle < 2.0e-5 {
        return short_arc_pcurve(frame, info);
    }
    let n = sample_count(info.angle);
    let Some((pts, pars, start_tan, end_tan)) = sample_great_circle(frame, info, n)? else {
        return Ok(None);
    };
    let tol = param_tol.min(1.0e-12);
    let mut interp = Interpolate::with_parameters(&pts, &pars, false, tol)?;
    interp.load_ends(start_tan, end_tan, false)?;
    interp.perform()?;
    if !interp.is_done() {
        return Ok(None);
    }
    Ok(Some(interp.curve()?.into_upcast()))
}

fn short_arc_pcurve(
    frame: &SphereFrame,
    info: &ArcEdgeInfo,
) -> Result<Option<Handle<dyn Geom2dCurve>>, Failure> {
    let (Some((uv0, _)), Some((uv1, _))) = (
        eval_sphere_uv_and_deriv(frame, info, 0.0),
        eval_sphere_uv_and_deriv(frame, info, info.angle),
    ) else {
        return Ok(None);
    };
    let seg: Handle<Geom2dBSplineCurve> = crate::chfikpart::pcurve(uv0, uv1, 0.0, info.angle)?;
    Ok(Some(seg.into_upcast()))
}

fn sample_count(angle: f64) -> usize {
    let mut n = ((angle / 0.06).ceil() as usize + 1).clamp(9, 65);
    while n > 3 && (angle / ((n - 1) as f64)) < 1.0e-5 {
        n = (n / 2).max(3);
    }
    n
}

type SampledCurve = (
    Handle<HArray1<Point2>>,
    Handle<HArray1<f64>>,
    Vector2,
    Vector2,
);

fn sample_great_circle(
    frame: &SphereFrame,
    info: &ArcEdgeInfo,
    n: usize,
) -> Result<Option<SampledCurve>, Failure> {
    let mut pts = Array1::with_bounds(1, n as i32)
        .map_err(|e| e.into_failure("convex_polyhedron::sample_great_circle"))?;
    let mut pars = Array1::with_bounds(1, n as i32)
        .map_err(|e| e.into_failure("convex_polyhedron::sample_great_circle"))?;
    let Some((start_tan, end_tan)) = fill_circle_samples(frame, info, n, &mut pts, &mut pars)?
    else {
        return Ok(None);
    };
    Ok(Some((
        Handle::new(HArray1::from_owned(pts)),
        Handle::new(HArray1::from_owned(pars)),
        start_tan,
        end_tan,
    )))
}

fn fill_circle_samples(
    frame: &SphereFrame,
    info: &ArcEdgeInfo,
    n: usize,
    pts: &mut Array1<Point2>,
    pars: &mut Array1<f64>,
) -> Result<Option<(Vector2, Vector2)>, Failure> {
    let (mut start_tan, mut end_tan) = (Vector2::new(0.0, 0.0), Vector2::new(0.0, 0.0));
    for i in 0..n {
        let t = sample_param(info.angle, i, n);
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
            .map_err(|e| e.into_failure("convex_polyhedron::fill_circle_samples"))?;
        pars.set_value(idx, t)
            .map_err(|e| e.into_failure("convex_polyhedron::fill_circle_samples"))?;
    }
    Ok(Some((start_tan, end_tan)))
}

fn sample_param(angle: f64, i: usize, n: usize) -> f64 {
    if i == 0 {
        0.0
    } else if i + 1 == n {
        angle
    } else {
        angle * (i as f64) / ((n - 1) as f64)
    }
}
