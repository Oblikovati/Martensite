//! Conservative UV-rectangle fast pre-classifier for `BRepExtrema_ExtPF` (#741).
use crate::brep_class::{BRepClassEdge, BRepClassFaceClassifier, BRepClassFaceExplorer};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{Face, Vertex};
use martensite_tkernel::standard::Handle;
use martensite_tkg2d::geom2d::{Geom2dCurve, Geom2dLine, Geom2dTrimmedCurve};
use martensite_tkg3d::geom::{GeomCylindricalSurface, GeomRectangularTrimmedSurface};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum, State};
use martensite_tkmath::gp::Point2;

const MIN_UV_BOX_SPAN: f64 = 1.0e-3;
const CORNER_MATCH_TOL: f64 = 1.0e-9;
const LINE_AXIS_TOL: f64 = 1.0e-12;
const LINE_DIR_TOL: f64 = 1.0e-13;
const MIN_CLASSIFY_MARGIN: f64 = 2.0e-5;

enum AxisSegment {
    Horizontal((f64, f64, f64)),
    Vertical((f64, f64, f64)),
}

/// Classifies `(u, v)` in O(1) when strictly inside or outside the verified UV rectangle
/// by more than the boundary/corner safety margin.
#[inline]
pub(super) fn preclassify_uv_box(
    uv_box: Option<[f64; 4]>,
    (u, v): (f64, f64),
    tol: f64,
) -> Option<State> {
    let [u1, u2, v1, v2] = uv_box?;
    if !u.is_finite() || !v.is_finite() || !tol.is_finite() {
        return None;
    }
    let in_margin = tol.max(MIN_CLASSIFY_MARGIN);
    if u > u1 + in_margin && u < u2 - in_margin && v > v1 + in_margin && v < v2 - in_margin {
        return Some(State::In);
    }
    let out_margin = (2.0 * tol + 1.0e-7).max(MIN_CLASSIFY_MARGIN);
    if u < u1 - out_margin || u > u2 + out_margin || v < v1 - out_margin || v > v2 + out_margin {
        return Some(State::Out);
    }
    None
}

/// Detects whether `face` is bounded by a single axis-aligned UV rectangle wire eligible
/// for conservative interior/exterior pre-classification.
pub(super) fn detect_uv_box(
    face: &Face,
    explorer: &mut BRepClassFaceExplorer,
    gap_tol: f64,
) -> Option<[f64; 4]> {
    if explorer.use_bnd_box() || !eligible_surface(face) || !eligible_topology(face, gap_tol) {
        return None;
    }
    let edges = single_wire_four_edges(explorer)?;
    let uv_box = rectangle_from_edges(&edges)?;
    verify_center_in(face, explorer, uv_box).then_some(uv_box)
}

fn eligible_surface(face: &Face) -> bool {
    let Ok((mut surface, _)) = BRepTool::surface_with_location(face) else {
        return false;
    };
    if surface.is_null() || surface.is_u_periodic() || surface.is_v_periodic() {
        return false;
    }
    while let Some(trimmed) = surface.downcast_ref::<GeomRectangularTrimmedSurface>() {
        surface = trimmed.basis_surface();
        if surface.is_null() || surface.is_u_periodic() || surface.is_v_periodic() {
            return false;
        }
    }
    surface.downcast_ref::<GeomCylindricalSurface>().is_none()
}

fn eligible_topology(face: &Face, gap_tol: f64) -> bool {
    let forward = Face::unchecked(face.oriented(Orientation::Forward));
    count_subshapes(&forward, ShapeEnum::Wire) == Some(1)
        && count_subshapes(&forward, ShapeEnum::Edge) == Some(4)
        && vertices_within_gap(&forward, gap_tol)
}

fn count_subshapes(face: &Face, kind: ShapeEnum) -> Option<usize> {
    let mut exp = Explorer::new(face, kind, ShapeEnum::Shape).ok()?;
    let mut count = 0_usize;
    while exp.more() {
        count += 1;
        exp.next().ok()?;
    }
    Some(count)
}

fn vertices_within_gap(face: &Face, gap_tol: f64) -> bool {
    let Ok(mut exp) = Explorer::new(face, ShapeEnum::Vertex, ShapeEnum::Shape) else {
        return false;
    };
    while exp.more() {
        if !vertex_within_gap(exp.current(), gap_tol) || exp.next().is_err() {
            return false;
        }
    }
    true
}

fn vertex_within_gap(shape: &martensite_tkbrep::topods::Shape, gap_tol: f64) -> bool {
    if !matches!(
        shape.orientation(),
        Orientation::Forward | Orientation::Reversed
    ) {
        return false;
    }
    let vertex = Vertex::unchecked(shape.clone());
    BRepTool::vertex_tolerance(&vertex).is_ok_and(|tol| tol <= gap_tol)
}

fn single_wire_four_edges(explorer: &mut BRepClassFaceExplorer) -> Option<Vec<BRepClassEdge>> {
    explorer.init_wires();
    if !explorer.more_wires() {
        return None;
    }
    let edges = collect_current_wire_edges(explorer)?;
    explorer.next_wire();
    (!explorer.more_wires() && edges.len() == 4).then_some(edges)
}

fn collect_current_wire_edges(explorer: &mut BRepClassFaceExplorer) -> Option<Vec<BRepClassEdge>> {
    let mut edges = Vec::with_capacity(4);
    explorer.init_edges();
    while explorer.more_edges() {
        if edges.len() >= 4 {
            return None;
        }
        let (edge, orient) = explorer.current_edge().ok()?;
        if !matches!(orient, Orientation::Forward | Orientation::Reversed) {
            return None;
        }
        edges.push(edge);
        explorer.next_edge();
    }
    Some(edges)
}

fn rectangle_from_edges(edges: &[BRepClassEdge]) -> Option<[f64; 4]> {
    let mut horiz = Vec::with_capacity(2);
    let mut vert = Vec::with_capacity(2);
    for edge in edges {
        match classify_line_edge(edge)? {
            AxisSegment::Horizontal(seg) => horiz.push(seg),
            AxisSegment::Vertical(seg) => vert.push(seg),
        }
    }
    if horiz.len() != 2 || vert.len() != 2 {
        return None;
    }
    match_closed_rectangle(&horiz, &vert)
}

fn classify_line_edge(edge: &BRepClassEdge) -> Option<AxisSegment> {
    if BRepTool::degenerated(edge.edge()).ok()? {
        return None;
    }
    let (first, last) = (edge.first_parameter(), edge.last_parameter());
    if !first.is_finite() || !last.is_finite() || last <= first {
        return None;
    }
    let line = unwrap_line_pcurve(edge.curve())?;
    let (p0, p1) = (line.value(first).ok()?, line.value(last).ok()?);
    axis_segment_from_endpoints(line.direction(), p0, p1)
}

fn unwrap_line_pcurve(curve: &Handle<dyn Geom2dCurve>) -> Option<Handle<Geom2dLine>> {
    let mut current = curve.clone();
    while let Some(trimmed) = current.downcast_ref::<Geom2dTrimmedCurve>() {
        current = trimmed.basis_curve();
    }
    let typed = current.downcast::<Geom2dLine>();
    (!typed.is_null()).then_some(typed)
}

fn axis_segment_from_endpoints(
    dir: martensite_tkmath::gp::Direction2,
    p0: Point2,
    p1: Point2,
) -> Option<AxisSegment> {
    if ![p0.x(), p0.y(), p1.x(), p1.y()]
        .iter()
        .all(|c| c.is_finite())
    {
        return None;
    }
    if dir.y().abs() <= LINE_DIR_TOL && (p1.y() - p0.y()).abs() <= LINE_AXIS_TOL {
        return Some(horizontal_segment(p0, p1));
    }
    if dir.x().abs() <= LINE_DIR_TOL && (p1.x() - p0.x()).abs() <= LINE_AXIS_TOL {
        return Some(vertical_segment(p0, p1));
    }
    None
}

fn horizontal_segment(p0: Point2, p1: Point2) -> AxisSegment {
    let v = 0.5 * (p0.y() + p1.y());
    AxisSegment::Horizontal((v, p0.x().min(p1.x()), p0.x().max(p1.x())))
}

fn vertical_segment(p0: Point2, p1: Point2) -> AxisSegment {
    let u = 0.5 * (p0.x() + p1.x());
    AxisSegment::Vertical((u, p0.y().min(p1.y()), p0.y().max(p1.y())))
}

fn match_closed_rectangle(horiz: &[(f64, f64, f64)], vert: &[(f64, f64, f64)]) -> Option<[f64; 4]> {
    let (u1, u2) = (vert[0].0.min(vert[1].0), vert[0].0.max(vert[1].0));
    let (v1, v2) = (horiz[0].0.min(horiz[1].0), horiz[0].0.max(horiz[1].0));
    if !(u2 - u1 > MIN_UV_BOX_SPAN && v2 - v1 > MIN_UV_BOX_SPAN) {
        return None;
    }
    let u_ok = span_matches((horiz[0].1, horiz[0].2), (u1, u2))
        && span_matches((horiz[1].1, horiz[1].2), (u1, u2));
    let v_ok = span_matches((vert[0].1, vert[0].2), (v1, v2))
        && span_matches((vert[1].1, vert[1].2), (v1, v2));
    (u_ok && v_ok).then_some([u1, u2, v1, v2])
}

#[inline]
fn span_matches((a0, a1): (f64, f64), (b0, b1): (f64, f64)) -> bool {
    (a0 - b0).abs() <= CORNER_MATCH_TOL && (a1 - b1).abs() <= CORNER_MATCH_TOL
}

fn verify_center_in(
    face: &Face,
    explorer: &mut BRepClassFaceExplorer,
    [u1, u2, v1, v2]: [f64; 4],
) -> bool {
    let Ok(face_tol) = BRepTool::face_tolerance(face) else {
        return false;
    };
    let center = Point2::new(0.5 * (u1 + u2), 0.5 * (v1 + v2));
    if !probes_unmoved(explorer, [center, Point2::new(u1, v1), Point2::new(u2, v2)]) {
        return false;
    }
    BRepClassFaceClassifier::with_explorer(explorer, &center, face_tol)
        .is_ok_and(|check| !check.rejected() && check.state() == State::In)
}

fn probes_unmoved(explorer: &mut BRepClassFaceExplorer, probes: [Point2; 3]) -> bool {
    for probe in probes {
        let mut pt = probe;
        if !explorer
            .check_point(&mut pt)
            .is_ok_and(|ok| ok && pt == probe)
        {
            return false;
        }
    }
    true
}
