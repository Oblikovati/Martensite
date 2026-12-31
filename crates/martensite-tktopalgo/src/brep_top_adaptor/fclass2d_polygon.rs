//! The first polygon of a wire in `BRepTopAdaptor_FClass2d`: `NbSamples` (times 4)
//! points per edge along its pcurve, skipping the points whose 3d point repeats the
//! previous one, with the largest deflection of the middle point of each triple.
use super::face_pcurves::FacePCurves;
use super::fclass2d::BRepTopAdaptorFClass2d;
use martensite_tkbrep::brep::{BRepTool, EdgePCurve};
use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve2d;
use martensite_tkbrep::brep_tools::WireExplorer;
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{Edge, Face, Wire};
use martensite_tkernel::ncollection::LinearVector;
use martensite_tkernel::precision;
use martensite_tkernel::standard::real::next_after;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkg3d::geom::{GeomPlane, GeomRectangularTrimmedSurface, GeomSurface};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkgeomalgo::geom2d_int::Geom2dCurveTool;
use martensite_tkmath::gp::{Direction2, Line2, Plane3, Point2, Point3, Transform3, Vector2};
use martensite_tkmath::toploc::Location;
use martensite_tkmath::{elclib, elslib};

/// The polygon of one wire and the counters of its sampling.
pub(super) struct WirePolygon {
    pub(super) points: LinearVector<Point2>,
    pub(super) nbpnts: i32,
    pub(super) fleche_u: f64,
    pub(super) fleche_v: f64,
    pub(super) wire_is_not_empty: bool,
    /// `aNbE`: the edges of the wire counted by TopExp_Explorer.
    pub(super) nb_edges: i32,
    /// `NbEdges` after the WireExplorer walk: non-zero when the walk missed edges.
    pub(super) nb_edges_left: i32,
}

/// The state that runs along the edges of one wire.
struct EdgeWalk {
    firstpoint: i32,
    ancien_pnt3d: Point3,
    ancien_pnt3d_initialise: bool,
}

/// Direct 3D evaluator from already-computed 2D pcurve points on the face surface,
/// avoiding 3 heap `Handle` allocations per edge and duplicate pcurve evaluations.
struct SurfaceEval<'a> {
    surface: &'a Handle<dyn GeomSurface>,
    plane: Option<Plane3>,
    transform: Option<Transform3>,
}

impl<'a> SurfaceEval<'a> {
    fn new(surface: &'a Handle<dyn GeomSurface>, location: &Location) -> Self {
        let plane = extract_plane(surface);
        let transform = (!location.is_identity()).then(|| location.transformation());
        Self {
            surface,
            plane,
            transform,
        }
    }

    #[inline]
    fn point_at(&self, uv: Point2) -> Result<Point3, Failure> {
        let mut pt = match self.plane {
            Some(ref plane) => elslib::value(uv.x(), uv.y(), plane),
            None => self
                .surface
                .get()
                .ok_or_else(|| Failure::with_message("Standard_NullObject", "No surface"))?
                .value(uv.x(), uv.y())?,
        };
        if let Some(ref trsf) = self.transform {
            pt.transform(*trsf);
        }
        Ok(pt)
    }
}

fn extract_plane(surface: &Handle<dyn GeomSurface>) -> Option<Plane3> {
    if let Some(trimmed) = surface.downcast_ref::<GeomRectangularTrimmedSurface>() {
        return trimmed
            .basis_surface()
            .downcast_ref::<GeomPlane>()
            .map(GeomPlane::pln);
    }
    surface.downcast_ref::<GeomPlane>().map(GeomPlane::pln)
}

/// The pcurve adaptor of one edge and its sampling step.
struct EdgeSampling {
    curve2d: BRepAdaptorCurve2d,
    degenerated: bool,
    nbs: i32,
    u: f64,
    du: f64,
}

impl WirePolygon {
    /// The polygon of `wire`, None when an edge has no pcurve (the constructor then
    /// returns); the face bounds of `classifier` grow with the sampled points.
    pub(super) fn sample(
        classifier: &mut BRepTopAdaptorFClass2d,
        wire: &Wire,
        surface: &Handle<dyn GeomSurface>,
        location: &Location,
        mut pcurves: Option<&mut FacePCurves>,
    ) -> Result<Option<Self>, Failure> {
        let nb_edges: i32 = Explorer::new(wire, ShapeEnum::Edge, ShapeEnum::Shape)?.count() as i32;
        let mut polygon = Self::fallback(LinearVector::default(), 0.0, 0.0);
        (polygon.nb_edges, polygon.nb_edges_left) = (nb_edges, nb_edges);
        let mut walk = EdgeWalk {
            firstpoint: 1,
            ancien_pnt3d: Point3::new(0.0, 0.0, 0.0),
            ancien_pnt3d_initialise: false,
        };
        let eval = SurfaceEval::new(surface, location);
        let face: Face = classifier.face.clone();
        let mut explorer = WireExplorer::with_wire_on_face(wire, &face)?;
        while explorer.more() {
            polygon.nb_edges_left -= 1;
            let edge: Edge = explorer.current().clone();
            if !polygon.sample_edge(
                classifier,
                &mut walk,
                &edge,
                &eval,
                location,
                pcurves.as_deref_mut(),
            )? {
                return Ok(None);
            }
            explorer.next()?;
        }
        Ok(Some(polygon))
    }

    /// A polygon of the given points and deflections (the fallback of a bad wire).
    pub(super) fn fallback(points: LinearVector<Point2>, fleche_u: f64, fleche_v: f64) -> Self {
        Self {
            nbpnts: points.len() as i32,
            points,
            fleche_u,
            fleche_v,
            wire_is_not_empty: false,
            nb_edges: 0,
            nb_edges_left: 0,
        }
    }

    /// One FORWARD or REVERSED edge of the walk; false when it has no pcurve.
    fn sample_edge(
        &mut self,
        classifier: &mut BRepTopAdaptorFClass2d,
        walk: &mut EdgeWalk,
        edge: &Edge,
        eval: &SurfaceEval<'_>,
        location: &Location,
        pcurves: Option<&mut FacePCurves>,
    ) -> Result<bool, Failure> {
        let orientation: Orientation = edge.orientation();
        if orientation != Orientation::Forward && orientation != Orientation::Reversed {
            return Ok(true);
        }
        let face: Face = classifier.face.clone();
        let found = FacePCurves::resolve_on_surface(pcurves, edge, &face, eval.surface, location)?;
        if found.pcurve.is_null() {
            return Ok(false);
        }
        let (pfbid, plbid) = (found.first, found.last);
        if (plbid - pfbid).abs() < 1.0e-9 {
            return Ok(true);
        }
        let mut sampling = EdgeSampling::new(edge, &face, &found, eval, orientation)?;
        if walk.firstpoint == 2 {
            sampling.u += sampling.du;
        }
        let avant: i32 = self.nbpnts;
        for _ in walk.firstpoint..=sampling.nbs {
            self.add_sample(classifier, walk, &mut sampling, eval, avant)?;
        }
        if walk.firstpoint == 1 {
            walk.firstpoint = 2;
        }
        self.wire_is_not_empty = true;
        Ok(true)
    }

    /// One sample of the edge: grows the face bounds, keeps the point unless its 3d
    /// point repeats the previous one, and updates the deflections.
    fn add_sample(
        &mut self,
        classifier: &mut BRepTopAdaptorFClass2d,
        walk: &mut EdgeWalk,
        sampling: &mut EdgeSampling,
        eval: &SurfaceEval<'_>,
        avant: i32,
    ) -> Result<(), Failure> {
        let u: f64 = sampling.u;
        let p2d: Point2 = sampling.curve2d.value(u)?;
        grow_bounds(classifier, p2d);
        let mut dist3dptcourant_ancienpnt: f64 = 1e+20;
        let mut p3d = Point3::default();
        if !sampling.degenerated {
            p3d = eval.point_at(p2d)?;
            if self.nbpnts > 1 && walk.ancien_pnt3d_initialise {
                dist3dptcourant_ancienpnt = p3d.distance(&walk.ancien_pnt3d);
            }
        }
        let mut is_real_curve3d: bool = true;
        if dist3dptcourant_ancienpnt < precision::confusion() {
            let mid_2d = sampling.curve2d.value(u - sampling.du / 2.0)?;
            let mid_p3d: Point3 = eval.point_at(mid_2d)?;
            if p3d.distance(&mid_p3d) < precision::confusion() {
                is_real_curve3d = false;
            }
        }
        if is_real_curve3d {
            if !sampling.degenerated {
                walk.ancien_pnt3d = p3d;
                walk.ancien_pnt3d_initialise = true;
            }
            self.nbpnts += 1;
            self.points.append(p2d);
        }
        sampling.u += sampling.du;
        let ii: usize = self.nbpnts as usize;
        if self.nbpnts > avant + 4
            && self.points[ii - 3].square_distance(self.points[ii - 1]) != 0.0
        {
            let (du, dv) = triple_deflection(&self.points, ii)?;
            if du > self.fleche_u {
                self.fleche_u = du;
            }
            if dv > self.fleche_v {
                self.fleche_v = dv;
            }
        }
        Ok(())
    }
}

impl EdgeSampling {
    fn new(
        edge: &Edge,
        face: &Face,
        found: &EdgePCurve,
        eval: &SurfaceEval<'_>,
        orientation: Orientation,
    ) -> Result<Self, Failure> {
        let (pfbid, plbid) = (found.first, found.last);
        let (va, vb) = topexp::vertices(edge, false);
        let mut degenerated: bool = BRepTool::degenerated(edge)?
            || BRepTool::is_closed_on_face(edge, face)?
            || va.is_null()
            || vb.is_null();
        let curve2d = BRepAdaptorCurve2d::from_edge_pcurve(edge, face, found.clone())?;
        // Check cases when it was forgotten to code degenerated: PRO17410 (janv 99).
        if !degenerated {
            degenerated = is_degenerated(&curve2d, eval, pfbid, plbid)?;
        }
        let mut nbs: i32 = Geom2dCurveTool::nb_samples(&curve2d)?;
        if nbs > 2 {
            nbs *= 4;
        }
        let du: f64 = (plbid - pfbid) / (nbs - 1) as f64;
        let (u, du) = if orientation == Orientation::Forward {
            (pfbid, du)
        } else {
            (plbid, -du)
        };
        Ok(Self {
            curve2d,
            degenerated,
            nbs,
            u,
            du,
        })
    }
}

/// The largest bounds of the sampled points, from the running face bounds.
fn grow_bounds(classifier: &mut BRepTopAdaptorFClass2d, p2d: Point2) {
    if p2d.x() < classifier.umin {
        classifier.umin = p2d.x();
    }
    if p2d.x() > classifier.umax {
        classifier.umax = p2d.x();
    }
    if p2d.y() < classifier.vmin {
        classifier.vmin = p2d.y();
    }
    if p2d.y() > classifier.vmax {
        classifier.vmax = p2d.y();
    }
}

/// The distances in U and V from the middle point of the last three points
/// `points[ii-3..ii]` to the chord through the other two.
pub(super) fn triple_deflection(
    points: &LinearVector<Point2>,
    ii: usize,
) -> Result<(f64, f64), Failure> {
    let (first, middle, last) = (points[ii - 3], points[ii - 2], points[ii - 1]);
    let lin = Line2::new(
        first,
        Direction2::from_vector(Vector2::between(first, last))?,
    );
    let ul: f64 = elclib::parameter(&lin, middle)?;
    let pp: Point2 = elclib::value(ul, &lin);
    Ok(((pp.x() - middle.x()).abs(), (pp.y() - middle.y()).abs()))
}

/// `isDegenerated`: whether the 3d curve stays within Precision::Confusion() (in
/// square distance) of its start point at ten steps of its range; a reversed range
/// takes no step and is degenerated.
fn is_degenerated(
    curve2d: &BRepAdaptorCurve2d,
    eval: &SurfaceEval<'_>,
    start: f64,
    end: f64,
) -> Result<bool, Failure> {
    let parametric_step: f64 = (end - start) * 0.1;
    let start_point: Point3 = eval.point_at(curve2d.value(start)?)?;
    let mut current: f64 = start;
    while current < end {
        let current_point: Point3 = eval.point_at(curve2d.value(current)?)?;
        if start_point.square_distance(&current_point) > precision::confusion() {
            return Ok(false);
        }
        current = safe_increment(current, end, parametric_step);
    }
    Ok(true)
}

/// `safeIncrement`: `value + increment`, or the next double towards `direction` when
/// the sum rounds back to `value`.
fn safe_increment(value: f64, direction: f64, increment: f64) -> f64 {
    let next: f64 = value + increment;
    if next == value {
        return next_after(value, direction);
    }
    next
}
