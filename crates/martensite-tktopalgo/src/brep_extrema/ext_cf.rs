//! `BRepExtrema_ExtCF`: the extrema between an edge and a face.
use super::extrema_capture::sequence_value;
use crate::brep_top_adaptor::BRepTopAdaptorFClass2d;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::{BRepAdaptorCurve, BRepAdaptorSurface};
use martensite_tkbrep::brep_tools;
use martensite_tkbrep::topods::{Edge, Face};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::top_abs::State;
use martensite_tkgeombase::extrema::{ExtCS, POnCurv, POnSurf};
use martensite_tkmath::geom_abs::SurfaceType;
use martensite_tkmath::gp::{Point2, Point3};

/// `BRepExtrema_ExtCF`: `Extrema_ExtCS` between
/// the curve of an edge over its range and the surface of a face over its UV bounds;
/// the extrema whose surface point `BRepTopAdaptor_FClass2d` finds IN or ON the face
/// are kept (only the square distance in the parallel case).
///
/// The persistent `Extrema_ExtCS` member retains its surface adaptor owner directly
/// without replaying historical calls.
///
/// ```
/// use martensite_tktopalgo::brep_extrema::BRepExtremaExtCF;
/// let ext = BRepExtremaExtCF::new();
/// assert!(!ext.is_done());
/// assert_eq!(ext.nb_ext(), 0);
/// ```
#[derive(Clone)]
pub struct BRepExtremaExtCF {
    my_ext_cs: ExtCS<'static>,
    my_sq_dist: Vec<f64>,
    my_points_on_s: Vec<POnSurf>,
    my_points_on_c: Vec<POnCurv>,
    my_hs: Handle<BRepAdaptorSurface>,
}

impl Default for BRepExtremaExtCF {
    fn default() -> Self {
        Self::new()
    }
}

impl BRepExtremaExtCF {
    /// `BRepExtrema_ExtCF()`: no face; `BRepExtremaExtCF::new()`.
    pub fn new() -> Self {
        Self {
            my_ext_cs: ExtCS::new(),
            my_sq_dist: Vec::new(),
            my_points_on_s: Vec::new(),
            my_points_on_c: Vec::new(),
            my_hs: Handle::default(),
        }
    }

    /// `BRepExtrema_ExtCF(E, F)`: `Initialize(E, F)` then `Perform(E, F)`;
    /// `BRepExtremaExtCF::with_edge_face(&edge, &face)?`.
    pub fn with_edge_face(edge: &Edge, face: &Face) -> Result<Self, Failure> {
        let mut ext: Self = Self::new();
        let surf = BRepAdaptorSurface::with_face(face, true)?;
        if surf.get_type()? == SurfaceType::OtherSurface || !BRepTool::is_geometric_edge(edge)? {
            return Ok(ext);
        }
        let curve = BRepAdaptorCurve::with_edge(edge)?;
        ext.initialize_loaded(edge, face, surf, &curve)?;
        ext.perform_loaded(edge, face, &curve)?;
        Ok(ext)
    }

    /// `Initialize(E, F)`: `Extrema_ExtCS` on the restricted surface of the face over
    /// its UV bounds, with the curve resolution of min(edge tolerance, Confusion) and
    /// the smaller surface resolution of min(face tolerance, Confusion), both at least
    /// PConfusion; nothing changes for a non-geometric surface or edge;
    /// `ext.initialize(&edge, &face)?`.
    pub fn initialize(&mut self, edge: &Edge, face: &Face) -> Result<(), Failure> {
        let surf = BRepAdaptorSurface::with_face(face, true)?;
        if surf.get_type()? == SurfaceType::OtherSurface || !BRepTool::is_geometric_edge(edge)? {
            return Ok(());
        }
        let curve = BRepAdaptorCurve::with_edge(edge)?;
        self.initialize_loaded(edge, face, surf, &curve)
    }

    fn initialize_loaded(
        &mut self,
        edge: &Edge,
        face: &Face,
        surf: BRepAdaptorSurface,
        curve: &BRepAdaptorCurve,
    ) -> Result<(), Failure> {
        self.my_hs = Handle::new(surf);
        let tol_s: f64 = face_param_tolerance(face, &self.my_hs)?;
        let tol_c: f64 = edge_param_tolerance(edge, curve)?;
        let (u1, u2, v1, v2) = brep_tools::uv_bounds(face)?;
        let surface: Handle<dyn Adaptor3dSurface> = self.my_hs.clone().cast();
        self.my_ext_cs
            .initialize_range_shared(&surface, (u1, u2), (v1, v2), (tol_c, tol_s))
    }

    /// `Perform(E, F)`: the extrema between `edge` (over its range) and the initialized
    /// surface; `face` only classifies the extrema points; `ext.perform(&edge, &face)?`.
    pub fn perform(&mut self, edge: &Edge, face: &Face) -> Result<(), Failure> {
        self.my_sq_dist.clear();
        self.my_points_on_s.clear();
        self.my_points_on_c.clear();
        if self.my_hs.is_null() {
            return Ok(());
        }
        let curve = BRepAdaptorCurve::with_edge(edge)?;
        self.perform_loaded(edge, face, &curve)
    }

    fn perform_loaded(
        &mut self,
        edge: &Edge,
        face: &Face,
        curve: &BRepAdaptorCurve,
    ) -> Result<(), Failure> {
        let range: (f64, f64) = BRepTool::range(edge)?;
        self.my_ext_cs.perform(curve, range.0, range.1)?;
        if !self.my_ext_cs.is_done() {
            return Ok(());
        }
        if self.my_ext_cs.is_parallel()? {
            let square_distance: f64 = self.my_ext_cs.square_distance(1)?;
            self.my_sq_dist.push(square_distance);
            return Ok(());
        }
        self.keep_classified(face)
    }

    /// The exploration of the extrema: those whose surface point is ON or IN `face`
    /// (classified in its UV space without periodic adjustment).
    fn keep_classified(&mut self, face: &Face) -> Result<(), Failure> {
        let tol: f64 = BRepTool::face_tolerance(face)?;
        let classifier = BRepTopAdaptorFClass2d::new(face, tol)?;
        // The surface of a periodic face gives its points within the period.
        let is_adjust_periodic: bool = false;
        for i in 1..=self.my_ext_cs.nb_ext()? {
            let (p1, p2) = self.my_ext_cs.points(i)?;
            let (u, v) = p2.parameter();
            let state: State = classifier.perform(Point2::new(u, v), is_adjust_periodic)?;
            if matches!(state, State::On | State::In) {
                self.my_sq_dist.push(self.my_ext_cs.square_distance(i)?);
                self.my_points_on_c.push(p1);
                self.my_points_on_s.push(p2);
            }
        }
        Ok(())
    }

    /// `IsDone()`: the state of the `Extrema_ExtCS` member; `ext.is_done()`.
    pub fn is_done(&self) -> bool {
        self.my_ext_cs.is_done()
    }

    /// `NbExt()`: the number of kept square distances; `ext.nb_ext()`.
    pub fn nb_ext(&self) -> i32 {
        self.my_sq_dist.len() as i32
    }

    /// `SquareDistance(N)`: the `N`-th kept square distance; `ext.square_distance(1)?`.
    pub fn square_distance(&self, n: i32) -> Result<f64, Failure> {
        sequence_value("BRepExtrema_ExtCF::mySqDist", &self.my_sq_dist, n)
    }

    /// `IsParallel()`: the parallel flag of the `Extrema_ExtCS` member
    /// (StdFail_NotDone when not done); `ext.is_parallel()?`.
    pub fn is_parallel(&self) -> Result<bool, Failure> {
        self.my_ext_cs.is_parallel()
    }

    /// `ParameterOnEdge(N)`: the edge parameter of the `N`-th kept extremum;
    /// `ext.parameter_on_edge(1)?`.
    pub fn parameter_on_edge(&self, n: i32) -> Result<f64, Failure> {
        Ok(sequence_value("BRepExtrema_ExtCF::myPointsOnC", &self.my_points_on_c, n)?.parameter())
    }

    /// `ParameterOnFace(N, U, V)`: the face parameters of the `N`-th kept extremum;
    /// `let (u, v) = ext.parameter_on_face(1)?;`.
    pub fn parameter_on_face(&self, n: i32) -> Result<(f64, f64), Failure> {
        Ok(sequence_value("BRepExtrema_ExtCF::myPointsOnS", &self.my_points_on_s, n)?.parameter())
    }

    /// `PointOnEdge(N)`: the edge point of the `N`-th kept extremum;
    /// `ext.point_on_edge(1)?`.
    pub fn point_on_edge(&self, n: i32) -> Result<Point3, Failure> {
        Ok(*sequence_value("BRepExtrema_ExtCF::myPointsOnC", &self.my_points_on_c, n)?.value())
    }

    /// `PointOnFace(N)`: the face point of the `N`-th kept extremum;
    /// `ext.point_on_face(1)?`.
    pub fn point_on_face(&self, n: i32) -> Result<Point3, Failure> {
        Ok(*sequence_value("BRepExtrema_ExtCF::myPointsOnS", &self.my_points_on_s, n)?.value())
    }
}

fn face_param_tolerance(face: &Face, surface: &BRepAdaptorSurface) -> Result<f64, Failure> {
    let tol_s: f64 = BRepTool::face_tolerance(face)?.min(precision::confusion());
    let res: f64 = surface
        .u_resolution(tol_s)?
        .min(surface.v_resolution(tol_s)?);
    Ok(res.max(precision::p_confusion()))
}

fn edge_param_tolerance(edge: &Edge, curve: &BRepAdaptorCurve) -> Result<f64, Failure> {
    let tol_c: f64 = BRepTool::edge_tolerance(edge)?.min(precision::confusion());
    Ok(curve.resolution(tol_c)?.max(precision::p_confusion()))
}
