//! Fast certified local point-to-face projection for `face_distance` (#735).
use super::super::Cached;
use super::Context;
use super::walking::WalkingPart;
use martensite_tkbrep::{brep::BRepTool, topods::Face};
use martensite_tkernel::{precision, standard::Failure};
use martensite_tkg3d::{
    adaptor3d::Adaptor3dSurface, geom::GeomSurfaceD2, geom_adaptor::GeomAdaptorSurface,
};
use martensite_tkgeomalgo::{geom_api::ProjectPointOnSurf, int_patch::IntPatchPointLine};
use martensite_tkmath::{
    elslib,
    geom_abs::SurfaceType,
    gp::{Plane3, Point3, Vector3},
};

const BORDER_TOL: f64 = 1.0e-9;

/// Retained walking-line UV sequences on `(faces[0], faces[1])` for one intersection curve.
#[derive(Clone, Default)]
pub(super) struct CurveUvHints {
    surfaces: [Vec<[f64; 2]>; 2],
}

impl CurveUvHints {
    pub(super) fn from_walking_part(part: &WalkingPart) -> Result<Self, Failure> {
        let count = (part.last - part.first + 1).max(0) as usize;
        let (mut first, mut second) = (Vec::with_capacity(count), Vec::with_capacity(count));
        for index in part.first..=part.last {
            let (u1, v1, u2, v2) = part.line.point(index)?.parameters();
            first.push([u1, v1]);
            second.push([u2, v2]);
        }
        Ok(Self {
            surfaces: [first, second],
        })
    }

    pub(super) fn uv_slice(&self, surface_index: usize) -> &[[f64; 2]] {
        debug_assert!(surface_index < 2);
        &self.surfaces[surface_index]
    }
}

enum ProjectorKind {
    Plane(Plane3),
    Analytic,
    Parametric(GeomAdaptorSurface),
}

/// Evaluates point-to-face distance via closed-form plane projection, certified 2x2 damped
/// Newton from `WLine`/carried UV hints, and lazy `context.proj_ps(face)` fallback.
pub(super) struct FaceProjector<'a> {
    face: &'a Face,
    context: &'a Context,
    bounds: [f64; 4],
    kind: ProjectorKind,
    hints: &'a [[f64; 2]],
    range: (f64, f64),
    last_uv: Option<(f64, f64)>,
    fallback: Option<Cached<ProjectPointOnSurf>>,
}

impl<'a> FaceProjector<'a> {
    pub(super) fn new(
        face: &'a Face,
        context: &'a Context,
        range: (f64, f64),
        hints: &'a [[f64; 2]],
    ) -> Result<Self, Failure> {
        let bounds = clamp_uv_bounds(context.uv_bounds(face)?);
        let kind = build_projector_kind(face, bounds)?;
        Ok(Self {
            face,
            context,
            bounds,
            kind,
            hints,
            range,
            last_uv: None,
            fallback: None,
        })
    }

    pub(super) fn point_distance(&mut self, parameter: f64, point: Point3) -> Result<f64, Failure> {
        match &self.kind {
            ProjectorKind::Plane(plane) => {
                let plane = *plane;
                self.plane_distance(&plane, point)
            }
            ProjectorKind::Analytic => self.fallback_distance(point),
            ProjectorKind::Parametric(_) => self.parametric_distance(parameter, point),
        }
    }

    fn plane_distance(&mut self, plane: &Plane3, point: Point3) -> Result<f64, Failure> {
        let (u, v) = elslib::parameters(plane, point);
        let [uinf, usup, vinf, vsup] = self.bounds;
        if u >= uinf && u <= usup && v >= vinf && v <= vsup {
            return Ok(elslib::value(u, v, plane).distance(&point));
        }
        self.fallback_distance(point)
    }

    fn parametric_distance(&mut self, parameter: f64, point: Point3) -> Result<f64, Failure> {
        let norm = normalized_hint_param(self.range, parameter);
        let seeds = [interpolate_uv_hint(self.hints, norm), self.last_uv];
        if let ProjectorKind::Parametric(adaptor) = &self.kind {
            for seed in seeds.into_iter().flatten() {
                if let Some((dist, uv)) = certified_local_newton(adaptor, self.bounds, point, seed)?
                {
                    self.last_uv = Some(uv);
                    return Ok(dist);
                }
            }
        }
        self.fallback_distance(point)
    }

    fn fallback_distance(&mut self, point: Point3) -> Result<f64, Failure> {
        let cache = match &self.fallback {
            Some(cached) => cached,
            None => self.fallback.insert(self.context.proj_ps(self.face)?),
        };
        let mut projector = cache.write();
        projector.perform(point)?;
        if projector.nb_points()? > 0 {
            self.last_uv = Some(projector.lower_distance_parameters()?);
            return projector.lower_distance();
        }
        Ok(0.0)
    }
}

fn build_projector_kind(face: &Face, [u1, u2, v1, v2]: [f64; 4]) -> Result<ProjectorKind, Failure> {
    let surface = BRepTool::surface(face)?;
    let adaptor = GeomAdaptorSurface::with_bounds(&surface, (u1, u2, v1, v2))?;
    Ok(match adaptor.get_type()? {
        SurfaceType::Plane => ProjectorKind::Plane(adaptor.plane()?),
        SurfaceType::Cylinder | SurfaceType::Cone | SurfaceType::Sphere | SurfaceType::Torus => {
            ProjectorKind::Analytic
        }
        _ => ProjectorKind::Parametric(adaptor),
    })
}

fn normalized_hint_param((first, last): (f64, f64), parameter: f64) -> f64 {
    let span = last - first;
    if span.abs() > 0.0 {
        return (parameter - first) / span;
    }
    0.0
}

fn clamp_bound(value: f64) -> f64 {
    if precision::is_negative_infinite(value) {
        return -1.0e10;
    }
    if precision::is_positive_infinite(value) {
        return 1.0e10;
    }
    value
}

fn clamp_uv_bounds((u1, u2, v1, v2): (f64, f64, f64, f64)) -> [f64; 4] {
    [
        clamp_bound(u1),
        clamp_bound(u2),
        clamp_bound(v1),
        clamp_bound(v2),
    ]
}

fn interpolate_uv_hint(hints: &[[f64; 2]], normalized: f64) -> Option<(f64, f64)> {
    if hints.is_empty() {
        return None;
    }
    if hints.len() == 1 {
        return Some((hints[0][0], hints[0][1]));
    }
    let pos = normalized.clamp(0.0, 1.0) * (hints.len() - 1) as f64;
    let idx = (pos.floor() as usize).min(hints.len() - 2);
    let frac = pos - idx as f64;
    let ([u0, v0], [u1, v1]) = (hints[idx], hints[idx + 1]);
    Some((u0 + frac * (u1 - u0), v0 + frac * (v1 - v0)))
}

type LocalProjectionHit = (f64, (f64, f64));

fn certified_local_newton(
    adaptor: &GeomAdaptorSurface,
    bounds: [f64; 4],
    point: Point3,
    seed: (f64, f64),
) -> Result<Option<LocalProjectionHit>, Failure> {
    let mut u = seed.0.clamp(bounds[0], bounds[1]);
    let mut v = seed.1.clamp(bounds[2], bounds[3]);
    let mut eval = adaptor.eval_d2(u, v)?;
    let (d_hint, mut d_sq) = (
        eval.point.distance(&point),
        eval.point.square_distance(&point),
    );
    for _ in 0..8 {
        let Some(step) = newton_step_2x2(&eval, point) else {
            break;
        };
        if step_is_tiny(&eval, step) {
            break;
        }
        let Some(next) = backtrack_step(adaptor, bounds, point, (u, v, d_sq), step)? else {
            break;
        };
        ((u, v), eval, d_sq) = next;
    }
    Ok(certify_projection(&eval, point, (u, v), bounds, d_hint))
}

fn step_is_tiny(eval: &GeomSurfaceD2, (du, dv): (f64, f64)) -> bool {
    du.abs() * eval.d1u.magnitude() <= 1.0e-15 && dv.abs() * eval.d1v.magnitude() <= 1.0e-15
}

fn newton_step_2x2(eval: &GeomSurfaceD2, point: Point3) -> Option<(f64, f64)> {
    let diff = Vector3::new(
        eval.point.x() - point.x(),
        eval.point.y() - point.y(),
        eval.point.z() - point.z(),
    );
    let (f1, f2) = (diff.dot(eval.d1u), diff.dot(eval.d1v));
    let [a11, a12, a22] = regularized_hessian(eval, diff);
    let det = a11 * a22 - a12 * a12;
    if !det.is_finite() || det <= 0.0 {
        return None;
    }
    let (du, dv) = (-(a22 * f1 - a12 * f2) / det, -(-a12 * f1 + a11 * f2) / det);
    (du.is_finite() && dv.is_finite()).then_some((du, dv))
}

fn regularized_hessian(eval: &GeomSurfaceD2, diff: Vector3) -> [f64; 3] {
    let (g11, g12, g22) = (
        eval.d1u.dot(eval.d1u),
        eval.d1u.dot(eval.d1v),
        eval.d1v.dot(eval.d1v),
    );
    let (h11, h12, h22) = (
        g11 + diff.dot(eval.d2u),
        g12 + diff.dot(eval.d2uv),
        g22 + diff.dot(eval.d2v),
    );
    if h11 > 0.0 && h22 > 0.0 && (h11 * h22 - h12 * h12) > 1.0e-20 * g11 * g22 {
        return [h11, h12, h22];
    }
    let reg = (g11 + g22) * 1.0e-6 + 1.0e-15;
    [g11 + reg, g12, g22 + reg]
}

#[allow(clippy::type_complexity)]
fn backtrack_step(
    adaptor: &GeomAdaptorSurface,
    bounds: [f64; 4],
    point: Point3,
    (u, v, d_sq): (f64, f64, f64),
    (du, dv): (f64, f64),
) -> Result<Option<((f64, f64), GeomSurfaceD2, f64)>, Failure> {
    let limit = d_sq * (1.0 + 1.0e-12) + 1.0e-30;
    for alpha in [1.0, 0.5, 0.25, 0.125] {
        let u_try = (u + alpha * du).clamp(bounds[0], bounds[1]);
        let v_try = (v + alpha * dv).clamp(bounds[2], bounds[3]);
        let eval_try = adaptor.eval_d2(u_try, v_try)?;
        let try_sq = eval_try.point.square_distance(&point);
        if try_sq <= limit {
            return Ok(Some(((u_try, v_try), eval_try, try_sq)));
        }
    }
    Ok(None)
}

fn certify_projection(
    eval: &GeomSurfaceD2,
    point: Point3,
    (u, v): (f64, f64),
    [uinf, usup, vinf, vsup]: [f64; 4],
    d_hint: f64,
) -> Option<(f64, (f64, f64))> {
    let interior = u > uinf + BORDER_TOL
        && u < usup - BORDER_TOL
        && v > vinf + BORDER_TOL
        && v < vsup - BORDER_TOL;
    let d_loc = eval.point.distance(&point);
    if !interior || !d_loc.is_finite() || d_loc > d_hint * (1.0 + 1.0e-6) + 1.0e-12 {
        return None;
    }
    check_ortho_and_weingarten(eval, point, d_loc).then_some((d_loc, (u, v)))
}

fn check_ortho_and_weingarten(eval: &GeomSurfaceD2, point: Point3, d_loc: f64) -> bool {
    let diff = Vector3::new(
        eval.point.x() - point.x(),
        eval.point.y() - point.y(),
        eval.point.z() - point.z(),
    );
    let metric = (
        eval.d1u.dot(eval.d1u),
        eval.d1u.dot(eval.d1v),
        eval.d1v.dot(eval.d1v),
    );
    let (su_norm, sv_norm) = (metric.0.sqrt(), metric.2.sqrt());
    let ortho = su_norm > 1.0e-12
        && sv_norm > 1.0e-12
        && diff.dot(eval.d1u).abs() <= 1.0e-12 * su_norm * (1.0 + d_loc)
        && diff.dot(eval.d1v).abs() <= 1.0e-12 * sv_norm * (1.0 + d_loc);
    ortho && is_weingarten_convex(eval, diff, metric)
}

fn is_weingarten_convex(
    eval: &GeomSurfaceD2,
    diff: Vector3,
    (g11, g12, g22): (f64, f64, f64),
) -> bool {
    let (h11, h12, h22) = (
        g11 + diff.dot(eval.d2u),
        g12 + diff.dot(eval.d2uv),
        g22 + diff.dot(eval.d2v),
    );
    let metric_det = g11 * g22 - g12 * g12;
    metric_det > 1.0e-2 * g11 * g22
        && h11 > 0.5 * g11
        && h22 > 0.5 * g22
        && (h11 * h22 - h12 * h12) > 0.25 * metric_det
}
