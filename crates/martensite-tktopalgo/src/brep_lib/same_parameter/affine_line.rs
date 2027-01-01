//! Certified closed-form `SameParameter` check for affine `GeomLine` + `Geom2dLine` on
//! `GeomPlane`, avoiding 32 KB `Approx_SameParameter` workspaces and 23-point sampling.
use super::edge::{Adaptors, BIG_ERROR, Curve3d, EdgeState, finish_edge};
use martensite_tkbrep::brep::update_curves::as_gcurve;
use martensite_tkbrep::brep::{BRepCurveRepresentation, BRepGCurve, BRepTool};
use martensite_tkbrep::topods::Edge;
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::native::std_max;
use martensite_tkg2d::geom2d::{Geom2dCurve, Geom2dLine, Geom2dTrimmedCurve};
use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
use martensite_tkg3d::geom::{
    GeomCurve, GeomLine, GeomPlane, GeomRectangularTrimmedSurface, GeomSurface, GeomTrimmedCurve,
};
use martensite_tkgeombase::geom_lib;
use martensite_tkmath::gp::{self, Axis1, Axis3, Point2, Point3};
use martensite_tkmath::toploc::Location;
use martensite_tkmath::{elclib, elslib};

type TrimBounds = (f64, f64, f64, f64);

struct PendingPCurveUpdate {
    rep_index: usize,
    slot: usize,
    pcurve: Handle<dyn Geom2dCurve>,
}

struct AffineEdgeFrame {
    range: (f64, f64),
    ends3d: (Point3, Point3),
    same_range: bool,
    tol_same_range: f64,
    tolerance: f64,
}

/// Whole-edge zero-adaptor fast path when the 3D curve is a `GeomLine` and every
/// `CurveOnSurface` representation is a `Geom2dLine` on a `GeomPlane` within `0.99 * tol`.
pub(super) fn try_same_parameter_affine_edge(
    edge: &Edge,
    c3d: &Curve3d,
    tolerance: f64,
    new_tol: &mut f64,
) -> Result<bool, Failure> {
    let Some(frame) = build_affine_edge_frame(edge, c3d, tolerance)? else {
        return Ok(false);
    };
    let mut updates: Vec<PendingPCurveUpdate> = Vec::new();
    let mut state = EdgeState {
        is_same_p: true,
        maxdist: 0.0,
        ya_pcu: false,
    };
    for (rep_index, rep) in c3d.list.iter().enumerate() {
        if let Some(g) = as_gcurve(rep).get().filter(|g| g.is_curve_on_surface()) {
            state.ya_pcu = true;
            if !check_affine_representation(rep_index, g, &frame, &mut state, &mut updates)? {
                return Ok(false);
            }
        }
    }
    apply_pending_updates(&c3d.list, &updates)?;
    finish_edge(edge, frame.range, &state, new_tol)?;
    Ok(true)
}

/// Per-pcurve fallback fast path when an edge mixes planar and curved representations.
pub(super) fn try_affine_adaptor_tol(
    surface: &Handle<dyn GeomSurface>,
    cur_pc: &Handle<dyn Geom2dCurve>,
    adaptors: &Adaptors,
    tolerance: f64,
) -> Result<Option<f64>, Failure> {
    let (f3d, l3d) = (adaptors.f3d, adaptors.l3d);
    if !valid_affine_span((f3d, l3d), tolerance) || !is_geom2d_line(cur_pc) {
        return Ok(None);
    }
    let Some(gac) = adaptors.gac.get() else {
        return Ok(None);
    };
    if unwrap_geom_line(&gac.curve()).is_none() {
        return Ok(None);
    }
    let Some((plane_pos, trim)) = unwrap_plane_frame(surface, &Location::default()) else {
        return Ok(None);
    };
    let ends3d = (gac.value(f3d)?, gac.value(l3d)?);
    check_affine_endpoints(cur_pc, (f3d, l3d), ends3d, plane_pos, trim, tolerance)
}

fn build_affine_edge_frame(
    edge: &Edge,
    c3d: &Curve3d,
    tolerance: f64,
) -> Result<Option<AffineEdgeFrame>, Failure> {
    let Some((axis, (f3d, l3d))) = extract_moved_line_and_range(c3d, tolerance) else {
        return Ok(None);
    };
    Ok(Some(AffineEdgeFrame {
        range: (f3d, l3d),
        ends3d: (elclib::line_value(f3d, axis), elclib::line_value(l3d, axis)),
        same_range: BRepTool::same_range(edge)?,
        tol_same_range: std_max(tolerance, precision::p_confusion()),
        tolerance,
    }))
}

fn extract_moved_line_and_range(c3d: &Curve3d, tolerance: f64) -> Option<(Axis1, (f64, f64))> {
    if !is_positive_unit_scale(&c3d.location) || !c3d.first.is_finite() || !c3d.last.is_finite() {
        return None;
    }
    let mut axis = unwrap_geom_line(&c3d.curve)?;
    let curve_ref = c3d.curve.get()?;
    let range = (
        c3d.first.max(curve_ref.first_parameter()),
        c3d.last.min(curve_ref.last_parameter()),
    );
    if !valid_affine_span(range, tolerance) {
        return None;
    }
    if !c3d.location.is_identity() {
        axis.transform(c3d.location.transformation());
    }
    Some((axis, range))
}

fn check_affine_representation(
    rep_index: usize,
    g: &dyn BRepGCurve,
    frame: &AffineEdgeFrame,
    state: &mut EdgeState,
    updates: &mut Vec<PendingPCurveUpdate>,
) -> Result<bool, Failure> {
    let Some(plane_spec) = representation_plane(g)? else {
        return Ok(false);
    };
    for (slot, pc) in representation_pcurves(g)?.into_iter().enumerate() {
        if pc.is_null() {
            break;
        }
        let target = ((rep_index, slot), (g, &pc));
        if !check_one_affine_pcurve(target, plane_spec, frame, state, updates)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn representation_plane(
    g: &dyn BRepGCurve,
) -> Result<Option<(Axis3, Option<TrimBounds>)>, Failure> {
    let location = g.location();
    if !is_positive_unit_scale(&location) {
        return Ok(None);
    }
    Ok(unwrap_plane_frame(&g.surface()?, &location))
}

fn representation_pcurves(g: &dyn BRepGCurve) -> Result<[Handle<dyn Geom2dCurve>; 2], Failure> {
    let second = if g.is_curve_on_closed_surface() {
        g.pcurve2()?
    } else {
        Handle::default()
    };
    Ok([g.pcurve()?, second])
}

type PCurveSlotTarget<'a> = (
    (usize, usize),
    (&'a dyn BRepGCurve, &'a Handle<dyn Geom2dCurve>),
);

fn check_one_affine_pcurve(
    ((rep_index, slot), (g, pc)): PCurveSlotTarget<'_>,
    (plane_pos, trim): (Axis3, Option<TrimBounds>),
    frame: &AffineEdgeFrame,
    state: &mut EdgeState,
    updates: &mut Vec<PendingPCurveUpdate>,
) -> Result<bool, Failure> {
    let (cur_pc, updated) = reparametrize_if_needed(g, pc, frame)?;
    if !is_geom2d_line(&cur_pc) {
        return Ok(false);
    }
    let (range, ends3d, tol) = (frame.range, frame.ends3d, frame.tolerance);
    let Some(tol_reached) = check_affine_endpoints(&cur_pc, range, ends3d, plane_pos, trim, tol)?
    else {
        return Ok(false);
    };
    state.maxdist = std_max(state.maxdist, tol_reached);
    if updated {
        updates.push(PendingPCurveUpdate {
            rep_index,
            slot,
            pcurve: cur_pc,
        });
    }
    Ok(true)
}

fn reparametrize_if_needed(
    g: &dyn BRepGCurve,
    pc: &Handle<dyn Geom2dCurve>,
    frame: &AffineEdgeFrame,
) -> Result<(Handle<dyn Geom2dCurve>, bool), Failure> {
    if frame.same_range {
        return Ok((pc.clone(), false));
    }
    let mut cur_pc = pc.clone();
    geom_lib::same_range(
        frame.tol_same_range,
        pc,
        g.range(),
        frame.range,
        &mut cur_pc,
    )?;
    let updated = cur_pc != *pc;
    Ok((cur_pc, updated))
}

fn check_affine_endpoints(
    cur_pc: &Handle<dyn Geom2dCurve>,
    (f3d, l3d): (f64, f64),
    (p3d_f, p3d_l): (Point3, Point3),
    plane_pos: Axis3,
    trim: Option<TrimBounds>,
    tolerance: f64,
) -> Result<Option<f64>, Failure> {
    let Some(pc_ref) = cur_pc.get() else {
        return Ok(None);
    };
    let (uv_f, uv_l) = (pc_ref.value(f3d)?, pc_ref.value(l3d)?);
    if let Some(bounds) = trim
        && (!uv_in_trim(uv_f, bounds) || !uv_in_trim(uv_l, bounds))
    {
        return Ok(None);
    }
    let s_f = elslib::plane_value(uv_f.x(), uv_f.y(), plane_pos);
    let s_l = elslib::plane_value(uv_l.x(), uv_l.y(), plane_pos);
    let d_end = std_max(p3d_f.distance(&s_f), p3d_l.distance(&s_l));
    if !d_end.is_finite() || d_end > 0.99 * tolerance || 1.5 * d_end > BIG_ERROR {
        return Ok(None);
    }
    Ok(Some(std_max(1.05 * d_end, precision::confusion())))
}

fn apply_pending_updates(
    list: &[Handle<dyn BRepCurveRepresentation>],
    updates: &[PendingPCurveUpdate],
) -> Result<(), Failure> {
    for item in updates {
        let gcurve = as_gcurve(&list[item.rep_index]);
        if let Some(g) = gcurve.get() {
            if item.slot == 0 {
                g.set_pcurve(&item.pcurve)?;
            } else {
                g.set_pcurve2(&item.pcurve)?;
            }
        }
    }
    Ok(())
}

fn valid_affine_span((f3d, l3d): (f64, f64), tolerance: f64) -> bool {
    tolerance.is_finite()
        && tolerance > 0.0
        && f3d.is_finite()
        && l3d.is_finite()
        && !precision::is_infinite(f3d)
        && !precision::is_infinite(l3d)
        && l3d - f3d > 25.0 * precision::p_confusion()
}

fn is_positive_unit_scale(location: &Location) -> bool {
    if location.is_identity() {
        return true;
    }
    (location.transformation().scale_factor() - 1.0).abs() <= gp::resolution()
}

fn unwrap_geom_line(curve: &Handle<dyn GeomCurve>) -> Option<Axis1> {
    let mut basis = curve.clone();
    while let Some(trimmed) = basis.downcast_ref::<GeomTrimmedCurve>() {
        basis = trimmed.basis_curve();
    }
    basis.downcast_ref::<GeomLine>().map(GeomLine::position)
}

fn is_geom2d_line(curve: &Handle<dyn Geom2dCurve>) -> bool {
    let mut basis = curve.clone();
    while let Some(trimmed) = basis.downcast_ref::<Geom2dTrimmedCurve>() {
        basis = trimmed.basis_curve();
    }
    basis.downcast_ref::<Geom2dLine>().is_some()
}

fn unwrap_plane_frame(
    surface: &Handle<dyn GeomSurface>,
    location: &Location,
) -> Option<(Axis3, Option<TrimBounds>)> {
    let (basis, trim) = match surface.downcast_ref::<GeomRectangularTrimmedSurface>() {
        Some(trimmed) => (trimmed.basis_surface(), Some(trimmed.bounds())),
        None => (surface.clone(), None),
    };
    let mut pos = basis.downcast_ref::<GeomPlane>()?.pln().position();
    if !location.is_identity() {
        pos.transform(location.transformation());
    }
    Some((pos, trim))
}

fn uv_in_trim(uv: Point2, (u1, u2, v1, v2): TrimBounds) -> bool {
    uv.x() >= u1 && uv.x() <= u2 && uv.y() >= v1 && uv.y() <= v2
}
