//! `BRepCheck_Wire::Closed` (3d closure of the oriented edges) and `Closed2d` (closure
//! on a face, dpf 1997 and), with the distance helpers.
use super::errors::no_such_object;
use super::explore::{is_oriented, sub_shapes};
use super::result::{BRepCheckResult, SharedStatusList, add_status};
use super::status::BRepCheckStatus;
use super::wire::{BRepCheckWire, append_under_key, propagate};
use super::wire_simple_cycle::{count_oriented_wire_edges, detect_simple_wire_cycle};
use crate::brep_top_adaptor::FacePCurves;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::brep_tools::WireExplorer;
use martensite_tkbrep::topexp;
use martensite_tkbrep::topods::{Edge, Face, Shape, Vertex, Wire};
use martensite_tkbrep::toptools::{IndexedDataMapOfShapeListOfShape, MapOfShape, ShapeMapHasher};
use martensite_tkernel::ncollection::{DataMap, List};
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkg2d::geom2d::native::std_max;
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkmath::gp::{Point2, Point3};

/// `IsDistanceIn3DTolerance`: the two points are closer than `tol3d`.
pub(super) fn is_distance_in_3d_tolerance(first: &Point3, last: &Point3, tol3d: f64) -> bool {
    first.distance(last) < tol3d
}

/// `IsDistanceIn2DTolerance`: within 1% of the surface ranges, else within twice the
/// larger parametric resolution of `tol3d` (refined by the first derivatives at the
/// middle point).
pub(super) fn is_distance_in_2d_tolerance(
    surface: &BRepAdaptorSurface,
    point: &Point2,
    reference: &Point2,
    tol3d: f64,
) -> Result<bool, Failure> {
    let mut dumax: f64 = 0.01 * (surface.last_u_parameter()? - surface.first_u_parameter()?);
    let mut dvmax: f64 = 0.01 * (surface.last_v_parameter()? - surface.first_v_parameter()?);
    let dumin: f64 = (point.x() - reference.x()).abs();
    let dvmin: f64 = (point.y() - reference.y()).abs();
    if dumin < dumax && dvmin < dvmax {
        return Ok(true);
    }
    dumax = surface.u_resolution(tol3d)?;
    dvmax = surface.v_resolution(tol3d)?;
    let um: f64 = (point.x() + reference.x()) / 2.0;
    let vm: f64 = (point.y() + reference.y()) / 2.0;
    let d1 = surface.d1(um, vm)?;
    let mdu: f64 = d1.d1u.magnitude();
    if mdu > precision::confusion() {
        dumax = std_max(tol3d / mdu, dumax);
    }
    let mdv: f64 = d1.d1v.magnitude();
    if mdv > precision::confusion() {
        dvmax = std_max(tol3d / mdv, dvmax);
    }
    let tol2d: f64 = 2.0 * std_max(dumax, dvmax);
    Ok(std_max(dumin, dvmin) < tol2d)
}

/// `GetPnt2d`: the point of `vertex` on the pcurve of `edge` on `face`, when the vertex
/// is an end of the edge and the pcurve exists.
fn get_pnt2d(
    vertex: &Vertex,
    edge: &Edge,
    face: &Face,
    pcurves: Option<&mut FacePCurves>,
) -> Result<Option<Point2>, Failure> {
    let (first, last) = topexp::vertices(edge, false);
    if !vertex.is_same(&first) && !vertex.is_same(&last) {
        return Ok(None);
    }
    let found = FacePCurves::resolve(pcurves, edge, face)?;
    let Some(pcurve) = found.pcurve.get() else {
        return Ok(None);
    };
    let parameter: f64 = BRepTool::parameter(vertex, edge)?;
    Ok(Some(pcurve.value(parameter)?))
}

/// The seam edges of `face`: the oriented closed edges met twice.
fn seam_edges(face: &Face) -> Result<Vec<Edge>, Failure> {
    let mut seams: Vec<Edge> = Vec::new();
    let mut not_seams = MapOfShape::default();
    let mut closed_edges = MapOfShape::default();
    for shape in sub_shapes(face, ShapeEnum::Edge)? {
        let edge = Edge::unchecked(shape);
        if not_seams.contains(&edge) {
            continue;
        }
        if !is_oriented(&edge) || !BRepTool::is_closed_on_face(&edge, face)? {
            not_seams.add(edge.into_shape());
            continue;
        }
        if !closed_edges.add(edge.clone().into_shape()) {
            seams.push(edge);
        }
    }
    Ok(seams)
}

/// `IsClosed2dForPeriodicFace` (Sergey KHROMOV): on a face with seams, the 2d
/// distance of the wire ends at a seam vertex must be within 1% of the seam width (at
/// least the vertex resolution). The seam variable is reversed at each match, as
/// natively.
fn is_closed2d_for_periodic_face(
    face: &Face,
    (p1, p2): (&Point2, &Point2),
    vertex: &Vertex,
    mut pcurves: Option<&mut FacePCurves>,
) -> Result<bool, Failure> {
    if pcurves.as_deref().is_some_and(FacePCurves::is_planar)
        && BRepTool::triangulation(face, martensite_tkmath::poly::mesh_purpose::NONE)?
            .0
            .is_null()
    {
        return Ok(true);
    }
    let cached_seams;
    let owned_seams;
    let seams: &[Edge] = match pcurves.as_deref_mut() {
        Some(cache) => {
            cached_seams = cache.seam_edges(face, seam_edges)?;
            &cached_seams
        }
        None => {
            owned_seams = seam_edges(face)?;
            &owned_seams
        }
    };
    if seams.is_empty() {
        return Ok(true);
    }
    let owned_surface;
    let surface: &BRepAdaptorSurface = match pcurves.as_deref_mut() {
        Some(cache) => cache.unrestricted_surface(face)?,
        None => {
            owned_surface = BRepAdaptorSurface::with_face(face, false)?;
            &owned_surface
        }
    };
    let tol: f64 = BRepTool::vertex_tolerance(vertex)?;
    let (ures, vres) = (surface.u_resolution(tol)?, surface.v_resolution(tol)?);
    let vicinity: f64 = (ures * ures + vres * vres).sqrt();
    let dist: f64 = p1.distance(*p2);
    for original in seams {
        let mut seam = original.clone();
        for v in sub_shapes(original, ShapeEnum::Vertex)? {
            if !is_oriented(&v) || !v.is_same(vertex) {
                continue;
            }
            let Some(pnt1) = get_pnt2d(vertex, &seam, face, pcurves.as_deref_mut())? else {
                continue;
            };
            seam = Edge::unchecked(seam.reversed());
            let Some(pnt2) = get_pnt2d(vertex, &seam, face, pcurves.as_deref_mut())? else {
                continue;
            };
            let tol2d: f64 = std_max(pnt1.distance(pnt2) * 1.0e-2, vicinity);
            if dist > tol2d {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// The walk of the wire on a face by `BRepTools_WireExplorer`: the first edge and
/// vertex, the last edge, the number of edges, and the current vertex at the end.
struct Walk {
    first_edge: Edge,
    first_vertex: Vertex,
    last_edge: Edge,
    count: usize,
    end_vertex: Vertex,
}

impl Walk {
    fn of(
        wire: &Wire,
        face: &Face,
        single_edge: Option<&Edge>,
        has_valid_surface: bool,
    ) -> Result<Self, Failure> {
        if has_valid_surface {
            if let Some(edge) = single_edge
                && let Some(fast) = Self::single_edge_fast(edge)?
            {
                return Ok(fast);
            }
            if single_edge.is_none()
                && let Some(fast) = Self::simple_cycle_fast(wire)?
            {
                return Ok(fast);
            }
        }
        Self::with_wire_explorer(wire, face)
    }

    fn with_wire_explorer(wire: &Wire, face: &Face) -> Result<Self, Failure> {
        let mut explorer = WireExplorer::with_wire_on_face(wire, face)?;
        let first_edge = explorer.current().clone();
        let first_vertex = explorer.current_vertex().clone();
        let mut last_edge = Edge::default();
        let mut count: usize = 0;
        while explorer.more() {
            count += 1;
            last_edge = explorer.current().clone();
            explorer.next()?;
        }
        let end_vertex = explorer.current_vertex().clone();
        Ok(Self {
            first_edge,
            first_vertex,
            last_edge,
            count,
            end_vertex,
        })
    }

    /// Stack-only walk for $3 \le k \le 16$ direct oriented edges forming a simple
    /// head-to-tail cycle of pairwise-distinct non-null vertices.
    fn simple_cycle_fast(wire: &Wire) -> Result<Option<Self>, Failure> {
        let Some(cycle) = detect_simple_wire_cycle(wire)? else {
            return Ok(None);
        };
        Ok(Some(Self {
            first_edge: cycle.ordered_edges[0].clone(),
            first_vertex: cycle.first_vertex,
            last_edge: cycle.ordered_edges[cycle.count - 1].clone(),
            count: cycle.count,
            end_vertex: cycle.end_vertex,
        }))
    }

    /// Direct 1-edge walk bypassing `WireExplorer` map/surface setup when both endpoints
    /// exist and satisfy `wire_tolerance >= confusion()`.
    fn single_edge_fast(edge: &Edge) -> Result<Option<Self>, Failure> {
        let (first_vertex, end_vertex) = topexp::vertices(edge, true);
        if first_vertex.is_null() || end_vertex.is_null() {
            return Ok(None);
        }
        let vtol = BRepTool::vertex_tolerance(&first_vertex)?
            .max(BRepTool::vertex_tolerance(&end_vertex)?);
        if vtol < precision::confusion() {
            return Ok(None);
        }
        Ok(Some(Self {
            first_edge: edge.clone(),
            first_vertex,
            last_edge: edge.clone(),
            count: 1,
            end_vertex,
        }))
    }

    /// Whether the walk starts and ends on infinite edge ends (the wire is then closed).
    fn ends_infinite(&self) -> Result<bool, Failure> {
        let (f, l) = BRepTool::range(&self.first_edge)?;
        let first_infinite = match self.first_edge.orientation() {
            Orientation::Forward => precision::is_negative_infinite(f),
            Orientation::Reversed => precision::is_positive_infinite(l),
            _ => false,
        };
        let (f, l) = BRepTool::range(&self.last_edge)?;
        let last_infinite = match self.last_edge.orientation() {
            Orientation::Forward => precision::is_positive_infinite(l),
            Orientation::Reversed => precision::is_negative_infinite(f),
            _ => false,
        };
        Ok(first_infinite && last_infinite)
    }

    /// The 2d start of the first edge and end of the last edge on `face`.
    fn uv_ends(&self, face: &Face) -> Result<(Point2, Point2), Failure> {
        if self.count == 1 {
            let (a, b) = BRepTool::uv_points_on_face(&self.first_edge, face)?;
            if self.first_edge.orientation() == Orientation::Reversed {
                return Ok((b, a));
            }
            return Ok((a, b));
        }
        let (temp, mut last) = BRepTool::uv_points_on_face(&self.last_edge, face)?;
        if self.last_edge.orientation() == Orientation::Reversed {
            last = temp;
        }
        let (a, b) = BRepTool::uv_points_on_face(&self.first_edge, face)?;
        let first = if self.first_edge.orientation() == Orientation::Reversed {
            b
        } else {
            a
        };
        Ok((first, last))
    }
}

impl BRepCheckWire {
    /// `Closed(Update)`: `NotConnected` when the oriented edges are not connected,
    /// `RedundantEdge` for an edge met three times or twice with one orientation,
    /// `NotClosed` when an oriented vertex is met an odd number of times; the result
    /// is kept for later calls (and a defect of the minimum check is returned as is).
    /// With `update`, the status is recorded; `checker.closed(false)?`.
    pub fn closed(&self, update: bool) -> Result<BRepCheckStatus, Failure> {
        let list = self.base_own_list()?;
        let (cdone, cstat) = {
            let fields = self.fields.read();
            (fields.cdone, fields.cstat)
        };
        if cdone {
            record(&list, update, cstat);
            return Ok(cstat);
        }
        self.fields.write().cdone = true;
        // `itl.Value()` of the wire's own list: a defect of the minimum check is kept.
        let head: Option<BRepCheckStatus> = list.read().first().copied();
        let head =
            head.ok_or_else(|| no_such_object("BRepCheck_Wire::Closed: empty status list"))?;
        if head != BRepCheckStatus::NoError {
            self.fields.write().cstat = head;
            return Ok(head);
        }
        let status = self.compute_closed()?;
        self.fields.write().cstat = status;
        record(&list, update, status);
        Ok(status)
    }

    /// The checks of `Closed`, filling `myMapVE` with the oriented vertices.
    fn compute_closed(&self) -> Result<BRepCheckStatus, Failure> {
        let edges = sub_shapes(&self.wire(), ShapeEnum::Edge)?;
        let mut map_s = MapOfShape::default();
        let mut cradoc: DataMap<Shape, List<Shape>, ShapeMapHasher> = DataMap::default();
        let mut map_ve = IndexedDataMapOfShapeListOfShape::default();
        for edge in edges.iter().filter(|e| is_oriented(e)) {
            cradoc
                .try_emplaced(edge.clone(), List::default)
                .append(edge.clone());
            map_s.add(edge.clone());
            for vertex in sub_shapes(edge, ShapeEnum::Vertex)? {
                if is_oriented(&vertex) {
                    append_under_key(&mut map_ve, &vertex, edge)?;
                }
            }
        }
        let nb_ori: usize = map_s.extent();
        if nb_ori >= 2 {
            map_s.clear(false);
            let first = edges
                .iter()
                .find(|e| is_oriented(e))
                .expect("an oriented edge");
            propagate(&map_ve, first, &mut map_s)?;
        }
        let connected: bool = nb_ori == map_s.extent();
        let odd_vertex: bool = map_ve.iter().any(|edges| edges.extent() % 2 != 0);
        self.fields.write().map_ve = map_ve;
        if !connected {
            return Ok(BRepCheckStatus::NotConnected);
        }
        if cradoc.values().any(redundant_occurrences) {
            return Ok(BRepCheckStatus::RedundantEdge);
        }
        if odd_vertex {
            return Ok(BRepCheckStatus::NotClosed);
        }
        Ok(BRepCheckStatus::NoError)
    }

    /// `Closed2d(F, Update)`: `Closed` first, then the oriented edges must all be
    /// walked by `BRepTools_WireExplorer` on `face`, and the walk's 2d and 3d ends must
    /// meet within the vertex tolerances (a walk between two infinite ends is closed);
    /// `checker.closed2d(&face, false)?`.
    pub fn closed2d(&self, face: &Face, update: bool) -> Result<BRepCheckStatus, Failure> {
        self.closed2d_with_pcurves(face, update, None)
    }

    pub(super) fn closed2d_with_pcurves(
        &self,
        face: &Face,
        update: bool,
        pcurves: Option<&mut FacePCurves>,
    ) -> Result<BRepCheckStatus, Failure> {
        let list = self.base_own_list()?;
        let closed = self.closed(false)?;
        if closed != BRepCheckStatus::NoError {
            record(&list, update, closed);
            return Ok(closed);
        }
        let status = self.compute_closed2d(face, pcurves)?;
        record(&list, update, status);
        Ok(status)
    }

    fn compute_closed2d(
        &self,
        face: &Face,
        pcurves: Option<&mut FacePCurves>,
    ) -> Result<BRepCheckStatus, Failure> {
        let wire = self.wire();
        let (oriented, only_edge) = count_oriented_wire_edges(&wire)?;
        if oriented == 0 {
            return Ok(BRepCheckStatus::NoError);
        }
        let has_valid_surface = pcurves.is_some()
            || (!face.is_null() && !BRepTool::surface_with_location(face)?.0.is_null());
        let walk = Walk::of(&wire, face, only_edge.as_ref(), has_valid_surface)?;
        if walk.count != oriented {
            return Ok(BRepCheckStatus::NotClosed);
        }
        if walk.ends_infinite()? {
            return Ok(BRepCheckStatus::NoError);
        }
        if walk.first_vertex.is_null() {
            return Ok(BRepCheckStatus::NotClosed);
        }
        walk.check_end_closure(face, pcurves)
    }

    /// `myMap(myShape)`.
    pub(super) fn base_own_list(&self) -> Result<SharedStatusList, Failure> {
        self.result_base().own_list()
    }
}

impl Walk {
    fn check_end_closure(
        &self,
        face: &Face,
        mut pcurves: Option<&mut FacePCurves>,
    ) -> Result<BRepCheckStatus, Failure> {
        let ends_uv = self.uv_ends(face)?;
        let cache = pcurves.as_deref_mut();
        if !is_closed2d_for_periodic_face(
            face,
            (&ends_uv.0, &ends_uv.1),
            &self.first_vertex,
            cache,
        )? {
            return Ok(BRepCheckStatus::NotClosed);
        }
        let ok = self.ends_within_tolerances(face, &ends_uv, pcurves)?;
        Ok(if ok {
            BRepCheckStatus::NoError
        } else {
            BRepCheckStatus::NotClosed
        })
    }

    fn ends_within_tolerances(
        &self,
        face: &Face,
        (first, last): &(Point2, Point2),
        pcurves: Option<&mut FacePCurves>,
    ) -> Result<bool, Failure> {
        let tol3d = std_max(
            BRepTool::vertex_tolerance(&self.first_vertex)?,
            BRepTool::vertex_tolerance(&self.end_vertex)?,
        );
        let reference = BRepTool::pnt(&self.first_vertex)?;
        let end = BRepTool::pnt(&self.end_vertex)?;
        let owned;
        let surface = match pcurves {
            Some(cache) => cache.unrestricted_surface(face)?,
            None => {
                owned = BRepAdaptorSurface::with_face(face, false)?;
                &owned
            }
        };
        Ok(is_distance_in_2d_tolerance(surface, first, last, tol3d)?
            && is_distance_in_3d_tolerance(&reference, &end, tol3d))
    }
}

/// An edge met three times, or twice with the same orientation.
fn redundant_occurrences(occurrences: &List<Shape>) -> bool {
    if occurrences.extent() >= 3 {
        return true;
    }
    if occurrences.extent() != 2 {
        return false;
    }
    let first = occurrences.first().map(|s| s.orientation());
    let last = occurrences.last().map(|s| s.orientation());
    first == last
}

/// Records `status` in `list` when `update` is set.
pub(super) fn record(list: &SharedStatusList, update: bool, status: BRepCheckStatus) {
    if update {
        add_status(list, status);
    }
}
