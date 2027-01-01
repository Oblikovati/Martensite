//! Single-lock 3D geometric edge inspection for fast bounding-box accumulation (#738).
use super::BRepTool;
use super::face::floored_tolerance;
use crate::brep::access::edge_tshape;
use crate::brep::{BRepCurve3D, BRepCurveRepresentation};
use crate::topods::ShapeView;
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle, project_concrete};
use martensite_tkg3d::geom::{GeomCurve, GeomLine};
use martensite_tkmath::gp::{Line3, Transform3};
use martensite_tkmath::toploc::Location;

type DirectEdge3D = (f64, Option<(Line3, f64, f64)>);

impl BRepTool {
    /// Inspects `edge` at effective `edge_location` under one `BRep_TEdge` read lock:
    /// returns `None` when non-geometric, or `Some(edge_tol)` while populating `line_out`
    /// with `Some((line, first, last))` for a 3D `GeomLine` (`None` for other curves);
    /// `let mut line = None; BRepTool::direct_3d_edge(&edge, edge.location(), &mut line)?;`.
    #[inline]
    pub fn direct_3d_edge(
        edge: &ShapeView<'_>,
        edge_location: &Location,
        line_out: &mut Option<(Line3, f64, f64)>,
    ) -> Result<Option<f64>, Failure> {
        *line_out = None;
        let tedge = edge_tshape(edge, "BRep_Tool::IsGeometric")?;
        let fields = tedge.fields.read();
        let edge_tol = floored_tolerance(fields.tolerance);
        let Some((tol, line)) = inspect_edge_curves(&fields.curves, edge_location, edge_tol)?
        else {
            return Ok(None);
        };
        *line_out = line;
        Ok(Some(tol))
    }
}

/// Scans `curves` once under the `BRep_TEdge` lock, matching `IsGeometric` and `Curve`.
fn inspect_edge_curves(
    curves: &[Handle<dyn BRepCurveRepresentation>],
    edge_location: &Location,
    edge_tol: f64,
) -> Result<Option<DirectEdge3D>, Failure> {
    let mut saw_first_c3d = false;
    let mut has_geometric = false;
    for rep in curves {
        let Some(r) = rep.get() else { continue };
        if saw_first_c3d || !r.is_curve3d() {
            has_geometric |= is_fallback_geometric(r);
            continue;
        }
        saw_first_c3d = true;
        if let Some(direct) = try_direct_curve3d(r, edge_location, edge_tol)? {
            return Ok(Some(direct));
        }
    }
    Ok(has_geometric.then_some((edge_tol, None)))
}

/// Whether a representation other than the first 3D curve makes the edge geometric.
fn is_fallback_geometric(r: &dyn BRepCurveRepresentation) -> bool {
    if r.is_curve3d() {
        return project_concrete::<BRepCurve3D>(r).is_some_and(|c| c.curve.read().is_some());
    }
    r.is_curve_on_surface()
}

/// Inspects the first `is_curve3d()` representation when it holds a non-null `BRep_Curve3D`.
fn try_direct_curve3d(
    r: &dyn BRepCurveRepresentation,
    edge_location: &Location,
    edge_tol: f64,
) -> Result<Option<DirectEdge3D>, Failure> {
    let Some(c3d) = project_concrete::<BRepCurve3D>(r) else {
        return Ok(None);
    };
    let curve = c3d.curve.read();
    if curve.is_null() {
        return Ok(None);
    }
    extract_c3d_payload(c3d, &curve, edge_location, edge_tol).map(Some)
}

/// Validates the curve range and extracts a located `Line3` when `curve` is `GeomLine`.
fn extract_c3d_payload(
    c3d: &BRepCurve3D,
    curve: &Handle<dyn GeomCurve>,
    edge_location: &Location,
    edge_tol: f64,
) -> Result<DirectEdge3D, Failure> {
    let (first, last) = c3d.gcurve.range();
    validate_curve_range(first, last)?;
    let Some(geom_line) = curve.downcast_ref::<GeomLine>() else {
        return Ok((edge_tol, None));
    };
    let rep_loc = c3d.gcurve.representation.location.read();
    let Some(lin) = locate_line(geom_line.lin(), edge_location, &rep_loc)? else {
        return Ok((edge_tol, None));
    };
    Ok((edge_tol, Some((lin, first, last))))
}

/// Matches `GeomAdaptor_Curve::Load(C, UFirst, ULast)` range validation.
#[inline]
fn validate_curve_range(u_first: f64, u_last: f64) -> Result<(), Failure> {
    if u_first <= u_last + precision::confusion() {
        return Ok(());
    }
    Err(Failure::with_message(
        "Standard_ConstructionError",
        &format!(
            "GeomAdaptor_Curve::Load: UFirst = {u_first} > ULast = {u_last}; \
             expected UFirst <= ULast + Precision::Confusion()"
        ),
    ))
}

/// Applies `edge_location * rep_location` to `lin` only for rigid unit-scale transforms,
/// preserving exact IEEE-754 bits on identity locations and declining scaled `.brep` locations.
#[inline]
fn locate_line(
    lin: Line3,
    edge_location: &Location,
    rep_location: &Location,
) -> Result<Option<Line3>, Failure> {
    if edge_location.is_identity() && rep_location.is_identity() {
        return Ok(Some(lin));
    }
    if rep_location.is_identity() {
        return Ok(transform_unit_line(lin, edge_location.transformation()));
    }
    if edge_location.is_identity() {
        return Ok(transform_unit_line(lin, rep_location.transformation()));
    }
    let composed = edge_location.multiplied(rep_location)?;
    if composed.is_identity() {
        return Ok(Some(lin));
    }
    Ok(transform_unit_line(lin, composed.transformation()))
}

#[inline]
fn transform_unit_line(lin: Line3, trsf: Transform3) -> Option<Line3> {
    if trsf.scale_factor() != 1.0 || trsf.is_negative() {
        return None;
    }
    Some(lin.transformed(trsf))
}
