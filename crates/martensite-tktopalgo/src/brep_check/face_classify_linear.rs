//! Zero-`FClass2d` single-wire polygonal UV cycle classification for `BRepCheck_Face` (#733).
use super::super::wire_simple_cycle::{MAX_SIMPLE_CYCLE_EDGES, detect_simple_wire_cycle};
use crate::brep_top_adaptor::FacePCurves;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topods::{Edge, Face, Shape};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::{Geom2dBezierCurve, Geom2dCurve, Geom2dLine, Geom2dTrimmedCurve};
use martensite_tkg3d::geom::{
    GeomBezierSurface, GeomPlane, GeomRectangularTrimmedSurface, GeomSurface,
};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkmath::elslib;
use martensite_tkmath::gp::{Plane3, Point2, Point3, Transform3};
use martensite_tkmath::toploc::Location;

struct SurfaceEval<'a> {
    surface: &'a Handle<dyn GeomSurface>,
    plane: Option<Plane3>,
    bezier_corners: Option<[[Point3; 2]; 2]>,
    transform: Option<Transform3>,
}

impl<'a> SurfaceEval<'a> {
    fn new(surface: &'a Handle<dyn GeomSurface>, location: &Location) -> Self {
        let basis = unwrap_trimmed_surface(surface);
        let plane = basis.downcast_ref::<GeomPlane>().map(GeomPlane::pln);
        let bezier_corners = extract_bezier_corners(&basis);
        let transform = (!location.is_identity()).then(|| location.transformation());
        Self {
            surface,
            plane,
            bezier_corners,
            transform,
        }
    }

    fn point_at(&self, uv: Point2) -> Result<Point3, Failure> {
        let mut pt = self.raw_point_at(uv)?;
        if let Some(ref trsf) = self.transform {
            pt.transform(*trsf);
        }
        Ok(pt)
    }

    fn raw_point_at(&self, uv: Point2) -> Result<Point3, Failure> {
        if let Some(ref plane) = self.plane {
            return Ok(elslib::value(uv.x(), uv.y(), plane));
        }
        if let (Some(corners), Some((ui, vi))) = (&self.bezier_corners, unit_corner(uv)) {
            return Ok(corners[ui][vi]);
        }
        self.surface
            .get()
            .ok_or_else(|| Failure::with_message("Standard_NullObject", "No surface"))?
            .value(uv.x(), uv.y())
    }
}

fn unwrap_trimmed_surface(surface: &Handle<dyn GeomSurface>) -> Handle<dyn GeomSurface> {
    let mut basis = surface.clone();
    while let Some(trimmed) = basis.downcast_ref::<GeomRectangularTrimmedSurface>() {
        basis = trimmed.basis_surface();
    }
    basis
}

fn extract_bezier_corners(basis: &Handle<dyn GeomSurface>) -> Option<[[Point3; 2]; 2]> {
    let bezier = basis.downcast_ref::<GeomBezierSurface>()?;
    if bezier.has_eval_representation() {
        return None;
    }
    let (nu, nv) = (bezier.nb_u_poles(), bezier.nb_v_poles());
    Some([
        [bezier.pole(1, 1).ok()?, bezier.pole(1, nv).ok()?],
        [bezier.pole(nu, 1).ok()?, bezier.pole(nu, nv).ok()?],
    ])
}

#[inline]
fn unit_bit(coord: f64) -> Option<usize> {
    if coord == 0.0 {
        Some(0)
    } else if coord == 1.0 {
        Some(1)
    } else {
        None
    }
}

#[inline]
fn unit_corner(uv: Point2) -> Option<(usize, usize)> {
    Some((unit_bit(uv.x())?, unit_bit(uv.y())?))
}

#[derive(Clone, Copy, Default)]
struct UvBounds {
    umin: f64,
    umax: f64,
    vmin: f64,
    vmax: f64,
}

impl UvBounds {
    fn include(&mut self, pt: Point2) {
        self.umin = self.umin.min(pt.x());
        self.umax = self.umax.max(pt.x());
        self.vmin = self.vmin.min(pt.y());
        self.vmax = self.vmax.max(pt.y());
    }

    fn spans_above(&self, min_span: f64) -> bool {
        self.umax - self.umin > min_span && self.vmax - self.vmin > min_span
    }
}

/// Classifies a single closed linear-UV polygon wire ($3 \le k \le 16$ edges) directly
/// from its exact UV trapezoid signed area: `Some(true)` for a hole (`area >= 0`),
/// `Some(false)` for an outer loop (`area < 0`), `None` to fall back to `FClass2d`.
pub(super) fn try_single_linear_wire_is_hole(
    forward: &Face,
    wire1: &Shape,
    pcurves: Option<&mut FacePCurves>,
) -> Result<Option<bool>, Failure> {
    let (surface, location) = resolve_face_surface(forward, pcurves.as_deref())?;
    let Some(cycle) = (!surface.is_null())
        .then(|| detect_simple_wire_cycle(wire1))
        .transpose()?
        .flatten()
    else {
        return Ok(None);
    };
    let eval = SurfaceEval::new(&surface, &location);
    let mut segments = [(Point2::default(), Point2::default()); MAX_SIMPLE_CYCLE_EDGES];
    let slice = &mut segments[..cycle.count];
    if !fill_linear_segments(
        slice,
        &cycle.ordered_edges,
        (forward, &eval, &location),
        pcurves,
    )? {
        return Ok(None);
    }
    Ok(classify_uv_polygon(slice))
}

fn fill_linear_segments(
    out: &mut [(Point2, Point2)],
    ordered: &[Edge; MAX_SIMPLE_CYCLE_EDGES],
    (forward, eval, location): (&Face, &SurfaceEval<'_>, &Location),
    mut pcurves: Option<&mut FacePCurves>,
) -> Result<bool, Failure> {
    let is_planar = pcurves.as_deref().is_some_and(FacePCurves::is_planar);
    for (slot, edge) in out.iter_mut().zip(ordered) {
        let cache = pcurves.as_deref_mut();
        let Some(seg) = linear_edge_uv_segment(edge, forward, is_planar, eval, location, cache)?
        else {
            return Ok(false);
        };
        *slot = seg;
    }
    Ok(true)
}

fn resolve_face_surface(
    forward: &Face,
    pcurves: Option<&FacePCurves>,
) -> Result<(Handle<dyn GeomSurface>, Location), Failure> {
    match pcurves {
        Some(cache) => Ok((cache.surface().clone(), cache.location().clone())),
        None => BRepTool::surface_with_location(forward),
    }
}

fn linear_edge_uv_segment(
    edge: &Edge,
    forward: &Face,
    is_planar: bool,
    eval: &SurfaceEval<'_>,
    location: &Location,
    pcurves: Option<&mut FacePCurves>,
) -> Result<Option<(Point2, Point2)>, Failure> {
    if BRepTool::degenerated(edge)? || (!is_planar && BRepTool::is_closed_on_face(edge, forward)?) {
        return Ok(None);
    }
    let found = FacePCurves::resolve_on_surface(pcurves, edge, forward, eval.surface, location)?;
    if !is_linear_pcurve(&found.pcurve) || !valid_pcurve_span(found.first, found.last) {
        return Ok(None);
    }
    let Some(ends) = eval_pcurve_endpoints(&found.pcurve, found.first, found.last)? else {
        return Ok(None);
    };
    orient_nondegenerate_segment(edge.orientation(), ends, eval)
}

fn orient_nondegenerate_segment(
    orientation: Orientation,
    (pf, pl): (Point2, Point2),
    eval: &SurfaceEval<'_>,
) -> Result<Option<(Point2, Point2)>, Failure> {
    let (start, end) = if orientation == Orientation::Forward {
        (pf, pl)
    } else {
        (pl, pf)
    };
    if eval.point_at(start)?.distance(&eval.point_at(end)?) < precision::confusion() {
        return Ok(None);
    }
    Ok(Some((start, end)))
}

fn valid_pcurve_span(first: f64, last: f64) -> bool {
    first.is_finite()
        && last.is_finite()
        && !precision::is_infinite(first)
        && !precision::is_infinite(last)
        && last - first >= 1.0e-9
}

fn eval_pcurve_endpoints(
    pcurve: &Handle<dyn Geom2dCurve>,
    first: f64,
    last: f64,
) -> Result<Option<(Point2, Point2)>, Failure> {
    if first == 0.0
        && last == 1.0
        && let Some(b) = pcurve.downcast_ref::<Geom2dBezierCurve>()
        && is_two_pole_linear_bezier(b)
    {
        return Ok(Some((b.pole(1)?, b.pole(2)?)));
    }
    let Some(pc) = pcurve.get() else {
        return Ok(None);
    };
    Ok(Some((pc.value(first)?, pc.value(last)?)))
}

fn is_linear_pcurve(curve: &Handle<dyn Geom2dCurve>) -> bool {
    let mut basis = curve.clone();
    while let Some(trimmed) = basis.downcast_ref::<Geom2dTrimmedCurve>() {
        basis = trimmed.basis_curve();
    }
    basis.downcast_ref::<Geom2dLine>().is_some()
        || basis
            .downcast_ref::<Geom2dBezierCurve>()
            .is_some_and(is_two_pole_linear_bezier)
}

#[inline]
fn is_two_pole_linear_bezier(bezier: &Geom2dBezierCurve) -> bool {
    bezier.nb_poles() == 2 && !bezier.is_rational() && !bezier.has_eval_representation()
}

fn classify_uv_polygon(segments: &[(Point2, Point2)]) -> Option<bool> {
    let count = segments.len();
    let mut vertices = [Point2::default(); MAX_SIMPLE_CYCLE_EDGES];
    let mut bounds = UvBounds::default();
    for step in 0..count {
        let prev_end = segments[(step + count - 1) % count].1;
        let (start, end) = segments[step];
        if (prev_end.xy() - start.xy()).modulus() > 1.0e-5 {
            return None;
        }
        bounds.include(start);
        bounds.include(end);
        vertices[step] = if step == 0 { start } else { prev_end };
    }
    let (area, perim) = trapezoid_metrics(&vertices[..count]);
    let ok = bounds.spans_above(4.0 * precision::p_confusion())
        && area.is_finite()
        && perim.is_finite()
        && perim > 0.0;
    ok.then_some(area >= 0.0)
}

fn trapezoid_metrics(vertices: &[Point2]) -> (f64, f64) {
    let (mut area, mut perimeter) = (0.0_f64, 0.0_f64);
    let mut previous = vertices[vertices.len() - 1];
    for &current in vertices {
        area += (current.x() - previous.x()) * (current.y() + previous.y()) * 0.5;
        perimeter += (current.xy() - previous.xy()).modulus();
        previous = current;
    }
    (area, perimeter)
}
