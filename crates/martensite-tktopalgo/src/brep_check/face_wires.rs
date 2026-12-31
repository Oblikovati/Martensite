//! `BRepCheck_Face::IntersectWires`: two wires of a face must not intersect in 2d,
//! except at their common vertices (the non-manifold case).
use super::errors::no_such_object;
use super::explore::sub_shapes;
use super::face::BRepCheckFace;
use super::status::BRepCheckStatus;
use super::wire_closed::record;
use crate::brep_top_adaptor::FacePCurves;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topods::{Edge, Face, Shape, Vertex};
use martensite_tkbrep::toptools::MapOfShape;
use martensite_tkernel::ncollection::List;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkg2d::geom2d::Geom2dCurve;
use martensite_tkg2d::geom2d_adaptor::Geom2dAdaptorCurve;
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkgeomalgo::geom2d_int::GInter;
use martensite_tkgeomalgo::int_res2d::Domain;
use martensite_tkgeombase::bnd_lib::Add2dCurve;
use martensite_tkmath::bnd::BoundingBox2;
use martensite_tkmath::gp::Point3;

/// `Inter2dTol`: the tolerance of the 2d intersections of two wires.
const INTER2D_TOL: f64 = 1.0e-10;

struct PreparedEdge {
    edge: Edge,
    pcurve: Handle<dyn Geom2dCurve>,
    range: (f64, f64),
    bounds: BoundingBox2,
}

struct PreparedWire {
    wire: Shape,
    bounds: BoundingBox2,
    edges: Vec<PreparedEdge>,
}

type LoadedPCurve = (Handle<dyn Geom2dCurve>, (f64, f64));

/// `C.Load(pcurve)` of `edge` on `face`, and its range clamped to the curve bounds
/// ("to avoid exception in Segment if C1 is BSpline - IFV"); Standard_NullObject for an
/// edge without pcurve.
fn load_pcurve(
    adaptor: &Geom2dAdaptorCurve,
    edge: &Edge,
    face: &Face,
    pcurves: Option<&mut FacePCurves>,
) -> Result<LoadedPCurve, Failure> {
    let found = FacePCurves::resolve(pcurves, edge, face)?;
    adaptor.load(&found.pcurve)?;
    let (mut first, mut last) = (found.first, found.last);
    if adaptor.first_parameter()? > first {
        first = adaptor.first_parameter()?;
    }
    if adaptor.last_parameter()? < last {
        last = adaptor.last_parameter()?;
    }
    Ok((found.pcurve, (first, last)))
}

/// Precomputes every wire's edges, pcurves, clamped ranges, and 2d boxes once.
fn prepare_wires(
    face: &Face,
    mut pcurves: Option<&mut FacePCurves>,
) -> Result<Vec<PreparedWire>, Failure> {
    let raw_wires = sub_shapes(face, ShapeEnum::Wire)?;
    let mut prepared = Vec::with_capacity(raw_wires.len());
    let adaptor = Geom2dAdaptorCurve::default();
    for wire in raw_wires {
        let raw_edges = sub_shapes(&wire, ShapeEnum::Edge)?;
        let mut wire_box = BoundingBox2::default();
        let mut edges = Vec::with_capacity(raw_edges.len());
        for shape in raw_edges {
            let edge = Edge::unchecked(shape);
            let (pcurve, range) = load_pcurve(&adaptor, &edge, face, pcurves.as_deref_mut())?;
            let mut edge_box = BoundingBox2::default();
            Add2dCurve::add_adaptor_range(&adaptor, range.0, range.1, 0.0, &mut edge_box)?;
            wire_box.add_box(&edge_box);
            edges.push(PreparedEdge {
                edge,
                pcurve,
                range,
                bounds: edge_box,
            });
        }
        prepared.push(PreparedWire {
            wire,
            bounds: wire_box,
            edges,
        });
    }
    Ok(prepared)
}

fn validate_single_wire_pcurves(
    face: &Face,
    mut pcurves: Option<&mut FacePCurves>,
) -> Result<(), Failure> {
    let adaptor = Geom2dAdaptorCurve::default();
    for wire in sub_shapes(face, ShapeEnum::Wire)? {
        for shape in sub_shapes(&wire, ShapeEnum::Edge)? {
            let found =
                FacePCurves::resolve(pcurves.as_deref_mut(), &Edge::unchecked(shape), face)?;
            adaptor.load(&found.pcurve)?;
        }
    }
    Ok(())
}

fn boxes_may_overlap(a: &BoundingBox2, b: &BoundingBox2) -> bool {
    a.is_void() || b.is_void() || !a.is_out_box(b)
}

/// Fast check before building `BRepAdaptorSurface` or `CommonPoints`: returns true only
/// when at least one distinct `(edge1, edge2)` pair has overlapping 2d bounding boxes.
fn wires_have_overlapping_edges(w1: &PreparedWire, w2: &PreparedWire) -> bool {
    if !boxes_may_overlap(&w1.bounds, &w2.bounds) {
        return false;
    }
    for e1 in &w1.edges {
        if !boxes_may_overlap(&e1.bounds, &w2.bounds) {
            continue;
        }
        for e2 in &w2.edges {
            if !e1.edge.is_same(&e2.edge) && boxes_may_overlap(&e1.bounds, &e2.bounds) {
                return true;
            }
        }
    }
    false
}

/// The common vertices of two wires and their points on the surface.
struct CommonPoints {
    vertices: Vec<Vertex>,
    points: Vec<Point3>,
}

impl CommonPoints {
    fn of(
        wire1: &Shape,
        wire2: &Shape,
        face: &Face,
        surface: &BRepAdaptorSurface,
    ) -> Result<Self, Failure> {
        let mut map_w1 = MapOfShape::default();
        for vertex in sub_shapes(wire1, ShapeEnum::Vertex)? {
            map_w1.add(vertex);
        }
        let mut vertices = Vec::new();
        for vertex in sub_shapes(wire2, ShapeEnum::Vertex)? {
            if map_w1.contains(&vertex) {
                vertices.push(Vertex::unchecked(vertex));
            }
        }
        let mut points = Vec::with_capacity(vertices.len());
        for vertex in &vertices {
            let uv = BRepTool::parameters(vertex, face)?;
            points.push(surface.value(uv.x(), uv.y())?);
        }
        Ok(Self { vertices, points })
    }

    fn holds(&self, point: &Point3) -> Result<bool, Failure> {
        for (vertex, common) in self.vertices.iter().zip(&self.points) {
            let tolv: f64 = BRepTool::vertex_tolerance(vertex)? + 1.0e-8;
            if point.square_distance(common) <= tolv * tolv {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn holds_either(&self, first: &Point3, last: &Point3) -> Result<bool, Failure> {
        for (vertex, common) in self.vertices.iter().zip(&self.points) {
            let tolv: f64 = BRepTool::vertex_tolerance(vertex)?;
            if first.is_equal(common, tolv) || last.is_equal(common, tolv) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

struct WirePair<'a> {
    face: &'a Face,
    surface: &'a BRepAdaptorSurface,
    wire1: &'a PreparedWire,
    wire2: &'a PreparedWire,
    common: Option<CommonPoints>,
}

impl WirePair<'_> {
    fn common_points(&mut self) -> Result<&CommonPoints, Failure> {
        if self.common.is_none() {
            self.common = Some(CommonPoints::of(
                &self.wire1.wire,
                &self.wire2.wire,
                self.face,
                self.surface,
            )?);
        }
        self.common
            .as_ref()
            .ok_or_else(|| no_such_object("BRepCheck_Face::IntersectWires: missing common points"))
    }

    fn intersect(&mut self) -> Result<bool, Failure> {
        if self.wire1.edges.is_empty() || self.wire2.edges.is_empty() {
            return Ok(false);
        }
        let (c1, c2) = (Geom2dAdaptorCurve::default(), Geom2dAdaptorCurve::default());
        let mut inter = GInter::new();
        for e1 in &self.wire1.edges {
            if !boxes_may_overlap(&e1.bounds, &self.wire2.bounds) {
                continue;
            }
            let mut c1_loaded = false;
            let mut d1_cached: Option<Domain> = None;
            for e2 in &self.wire2.edges {
                if e1.edge.is_same(&e2.edge) || !boxes_may_overlap(&e1.bounds, &e2.bounds) {
                    continue;
                }
                if !c1_loaded {
                    c1.load(&e1.pcurve)?;
                    c1_loaded = true;
                }
                let d1 = match d1_cached.as_ref() {
                    Some(dom) => dom,
                    None => d1_cached.insert(edge_domain(self.face, &e1.edge, e1.range)?),
                };
                c2.load(&e2.pcurve)?;
                let d2 = edge_domain(self.face, &e2.edge, e2.range)?;
                inter.perform(&c1, d1, &c2, &d2, INTER2D_TOL, INTER2D_TOL)?;
                if let Some(found) = self.verdict(&inter)? {
                    return Ok(found);
                }
            }
        }
        Ok(false)
    }

    fn verdict(&mut self, inter: &GInter) -> Result<Option<bool>, Failure> {
        if !inter.is_done() {
            return Ok(Some(true));
        }
        let nb_segments = inter.nb_segments()?;
        if nb_segments > 0 {
            return self.segments_verdict(inter, nb_segments);
        }
        let nb_points = inter.nb_points()?;
        if nb_points == 0 {
            return Ok(None);
        }
        self.points_verdict(inter, nb_points)
    }

    fn segments_verdict(
        &mut self,
        inter: &GInter,
        nb_segments: i32,
    ) -> Result<Option<bool>, Failure> {
        if self.common_points()?.points.is_empty() {
            return Ok(Some(true));
        }
        let surface = self.surface;
        let mut coincident = 0;
        for i in 1..=nb_segments {
            let segment = inter.segment(i)?;
            if !segment.has_first_point() || !segment.has_last_point() {
                return Ok(Some(true));
            }
            let first = segment.first_point()?.value();
            let last = segment.last_point()?.value();
            let first3d = surface.value(first.x(), first.y())?;
            let last3d = surface.value(last.x(), last.y())?;
            if self.common_points()?.holds_either(&first3d, &last3d)? {
                coincident += 1;
            }
        }
        Ok(Some(coincident != nb_segments))
    }

    fn points_verdict(&mut self, inter: &GInter, nb_points: i32) -> Result<Option<bool>, Failure> {
        if self.common_points()?.points.is_empty() {
            return Ok(Some(true));
        }
        let surface = self.surface;
        let mut coincident = 0;
        for i in 1..=nb_points {
            let uv = inter.point(i)?.value();
            let point = surface.value(uv.x(), uv.y())?;
            if self.common_points()?.holds(&point)? {
                coincident += 1;
            }
        }
        Ok(Some(coincident != nb_points))
    }
}

fn edge_domain(face: &Face, edge: &Edge, (first, last): (f64, f64)) -> Result<Domain, Failure> {
    let (pfirst, plast) = BRepTool::uv_points_on_face(edge, face)?;
    let mut domain = Domain::new();
    domain.set_values(pfirst, first, INTER2D_TOL, plast, last, INTER2D_TOL);
    Ok(domain)
}

impl BRepCheckFace {
    /// `IntersectWires(Update)`: `RedundantWire` for a wire met twice, else
    /// `IntersectingWires` when two wires whose boxes meet intersect outside their
    /// common vertices; the result is kept for later calls (the wire map is not reset,
    /// so a second computation finds every wire again, as natively);
    /// `checker.intersect_wires(false)?`.
    pub fn intersect_wires(&self, update: bool) -> Result<BRepCheckStatus, Failure> {
        self.intersect_wires_with_pcurves(update, None)
    }

    pub(super) fn intersect_wires_with_pcurves(
        &self,
        update: bool,
        pcurves: Option<&mut FacePCurves>,
    ) -> Result<BRepCheckStatus, Failure> {
        let list = self.own_list()?;
        let (done, result) = {
            let fields = self.fields.read();
            (fields.intdone, fields.intres)
        };
        if done {
            record(&list, update, result);
            return Ok(result);
        }
        {
            let mut fields = self.fields.write();
            fields.intdone = true;
            fields.intres = BRepCheckStatus::NoError;
        }
        let status = self.compute_intersect_wires(pcurves)?;
        self.fields.write().intres = status;
        record(&list, update, status);
        Ok(status)
    }

    fn compute_intersect_wires(
        &self,
        pcurves: Option<&mut FacePCurves>,
    ) -> Result<BRepCheckStatus, Failure> {
        let face = self.face();
        {
            let mut fields = self.fields.write();
            for wire in sub_shapes(&face.oriented(Orientation::Forward), ShapeEnum::Wire)? {
                if !fields.map_imb.try_bind(wire, List::default()) {
                    // The same wire is met twice.
                    return Ok(BRepCheckStatus::RedundantWire);
                }
            }
        }
        let nb_wire = self.fields.read().map_imb.extent();
        if nb_wire <= 1 {
            validate_single_wire_pcurves(&face, pcurves)?;
            return Ok(BRepCheckStatus::NoError);
        }
        let wires = prepare_wires(&face, pcurves)?;
        let limit = nb_wire.min(wires.len());
        let mut surface: Option<BRepAdaptorSurface> = None;
        for i in 0..limit.saturating_sub(1) {
            for j in (i + 1)..limit {
                if !wires_have_overlapping_edges(&wires[i], &wires[j]) {
                    continue;
                }
                let surf = match surface.as_ref() {
                    Some(s) => s,
                    None => surface.insert(BRepAdaptorSurface::with_face(&face, false)?),
                };
                let mut pair = WirePair {
                    face: &face,
                    surface: surf,
                    wire1: &wires[i],
                    wire2: &wires[j],
                    common: None,
                };
                if pair.intersect()? {
                    return Ok(BRepCheckStatus::IntersectingWires);
                }
            }
        }
        Ok(BRepCheckStatus::NoError)
    }
}
