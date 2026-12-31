//! Wire polygon classification with the Boolean toolkit's distinct sampling and tolerances.
use martensite_tkbrep::{
    brep::BRepTool,
    brep_adaptor::{BRepAdaptorCurve2d, BRepAdaptorSurface},
    brep_tools::WireExplorer,
    topexp::{self, Explorer},
    topods::{Edge, Face, Wire},
};
use martensite_tkernel::{ncollection::Array1, precision, standard::Failure};
use martensite_tkg2d::{
    adaptor2d::Adaptor2dCurve2d,
    geom2d::native::{std_max, std_min},
};
use martensite_tkg3d::{
    adaptor3d::Adaptor3dSurface,
    top_abs::{Orientation, ShapeEnum, State},
};
use martensite_tkmath::{
    cslib::{Class2d, Class2dResult},
    gp::{Point2, Point3},
};
use martensite_tktopalgo::brep_class::{BRepClassFaceClassifier, BRepClassFaceExplorer};
use std::sync::Mutex;

mod build;
mod classify;
mod edge;
mod polygon;
mod refine;

/// `IntToolsFClass2d`; `FClass2d::new(&face, 1e-7)?`.
#[derive(Default)]
pub struct FClass2d {
    classifiers: Vec<Class2d>,
    orientations: Vec<i32>,
    tolerance: f64,
    face: Face,
    bounds: [f64; 4],
    is_hole: bool,
    periodic: [bool; 2],
    period: [f64; 2],
    uv_resolution: [f64; 2],
    explorer: Mutex<Option<BRepClassFaceExplorer>>,
}

impl FClass2d {
    /// Samples the face's wires; `FClass2d::new(&face, 1e-7)?`.
    pub fn new(face: &Face, tolerance: f64) -> Result<Self, Failure> {
        let mut classifier = Self::default();
        classifier.init(face, tolerance)?;
        Ok(classifier)
    }

    /// Appends native wire classifiers on reinitialization; `classifier.init(&face, 1e-7)?`.
    pub fn init(&mut self, face: &Face, tolerance: f64) -> Result<(), Failure> {
        self.is_hole = true;
        self.tolerance = tolerance;
        self.face = Face::unchecked(face.oriented(Orientation::Forward));
        let surface = BRepAdaptorSurface::with_face(face, false)?;
        let u_per = surface.is_u_periodic()?;
        let v_per = surface.is_v_periodic()?;
        self.periodic = [u_per, v_per];
        self.period = [
            if u_per { surface.u_period()? } else { 0.0 },
            if v_per { surface.v_period()? } else { 0.0 },
        ];
        self.uv_resolution = [
            surface.u_resolution(tolerance)?,
            surface.v_resolution(tolerance)?,
        ];
        self.bounds = [f64::MAX, -f64::MAX, f64::MAX, -f64::MAX];
        // Pinned Init does not clear TabClass, TabOrien, or the cached exact explorer.
        self.sample_wires()
    }

    /// Lightweight hole check for a single-wire draft face without constructing `Class2d`
    /// or inserting into `Context::classifiers` (#730).
    pub(crate) fn is_single_wire_hole(face: &Face, tolerance: f64) -> Result<bool, Failure> {
        if let Some(fast) = build::fast_planar_circle_is_hole(face)? {
            return Ok(fast);
        }
        let mut probe = Self {
            is_hole: true,
            tolerance,
            face: Face::unchecked(face.oriented(Orientation::Forward)),
            bounds: [f64::MAX, -f64::MAX, f64::MAX, -f64::MAX],
            ..Self::default()
        };
        let _ = BRepAdaptorSurface::with_face(face, false)?;
        probe.sample_wires_role_only()?;
        Ok(probe.is_hole)
    }

    /// Reads the last nondegenerate wire's orientation; `classifier.is_hole()`.
    pub fn is_hole(&self) -> bool {
        self.is_hole
    }

    /// Classifies beyond the lower corner, or IN for an unbounded empty face; `classifier.perform_infinite_point()?`.
    pub fn perform_infinite_point(&self) -> Result<State, Failure> {
        let [u0, u1, v0, v1] = self.bounds;
        if u0 == f64::MAX || v0 == f64::MAX || u1 == -f64::MAX || v1 == -f64::MAX {
            return Ok(State::In);
        }
        self.perform(Point2::new(u0 - (u1 - u0), v0 - (v1 - v0)), false)
    }

    /// Classifies a UV point, optionally checking periodic copies; `classifier.perform(point, true)?`.
    pub fn perform(&self, point: Point2, recadre: bool) -> Result<State, Failure> {
        self.classify(point, recadre, None)
    }

    /// Tests tolerance offsets around the restriction; `classifier.test_on_restriction(point, 1e-7, true)?`.
    pub fn test_on_restriction(
        &self,
        point: Point2,
        tolerance: f64,
        recadre: bool,
    ) -> Result<State, Failure> {
        self.classify(point, recadre, Some(tolerance))
    }
}

fn boundary_edge(edge: &Edge) -> bool {
    matches!(
        edge.orientation(),
        Orientation::Forward | Orientation::Reversed
    )
}
