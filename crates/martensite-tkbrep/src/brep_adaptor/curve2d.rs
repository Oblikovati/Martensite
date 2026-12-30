//! `BRepAdaptor_Curve2d`: the p-curve of an edge on a face seen as a 2D curve.
use super::forward::inherited_curve2d_members;
use crate::brep::BRepTool;
use crate::topods::{Edge, Face};
use crate::topods::{EdgeView, FaceView};
use martensite_tkernel::impl_transient;
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::standard::{Failure, Handle, SharedState};
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkg2d::geom2d::{
    Geom2dBSplineCurve, Geom2dBezierCurve, Geom2dCurveD1, Geom2dCurveD2, Geom2dCurveD3,
};
use martensite_tkg2d::geom2d_adaptor::Geom2dAdaptorCurve;
use martensite_tkg3d::geom::GeomSurface;
use martensite_tkmath::geom_abs::{CurveType, Shape};
use martensite_tkmath::gp::{Circle2, Ellipse2, Hyperbola2, Line2, Parabola2, Point2, Vector2};
use martensite_tkmath::toploc::Location;

/// The edge and the face of the adaptor.
#[derive(Clone, Default)]
struct EdgeOnFace {
    edge: Edge,
    face: Face,
}

/// The p-curve of an edge on a face seen as a 2D curve (`BRepAdaptor_Curve2d`).
///
/// The native class derives from `Geom2dAdaptor_Curve`; the Rust type embeds it as its
/// parent field and forwards every inherited member.
///
/// ```
/// use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve2d;
/// use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
/// let adaptor = BRepAdaptorCurve2d::default();
/// assert!(adaptor.edge().is_null());
/// ```
#[derive(Default)]
pub struct BRepAdaptorCurve2d {
    evaluator: Geom2dAdaptorCurve,
    shapes: SharedState<EdgeOnFace>,
}
impl_transient!(
    BRepAdaptorCurve2d,
    "BRepAdaptor_Curve2d",
    Geom2dAdaptorCurve,
    interfaces: [dyn Adaptor2dCurve2d]
);

impl BRepAdaptorCurve2d {
    /// `BRepAdaptor_Curve2d(E, F)`; `BRepAdaptorCurve2d::with_edge_on_face(&edge, &face)?`.
    pub fn with_edge_on_face(edge: &EdgeView<'_>, face: &FaceView<'_>) -> Result<Self, Failure> {
        let found = BRepTool::curve_on_face(edge, face)?;
        Self::from_edge_pcurve(edge, face, found)
    }

    /// Like `with_edge_on_face`, reusing a pre-resolved `(surface, location)` of `face`
    /// to avoid repeated face-surface lookups across all edges of the same face.
    /// `BRepAdaptorCurve2d::with_edge_on_face_surface(&edge, &face, &surface, &location)?`.
    pub fn with_edge_on_face_surface(
        edge: &EdgeView<'_>,
        face: &FaceView<'_>,
        surface: &Handle<dyn GeomSurface>,
        location: &Location,
    ) -> Result<Self, Failure> {
        let found = BRepTool::curve_on_surface(edge, surface, location)?;
        Self::from_edge_pcurve(edge, face, found)
    }

    /// Construct a 2D edge adaptor from a pre-resolved `EdgePCurve` on `face`.
    ///
    /// ```
    /// use martensite_tkbrep::brep::EdgePCurve;
    /// use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve2d;
    /// use martensite_tkbrep::topods::{Edge, Face};
    /// let adaptor = BRepAdaptorCurve2d::from_edge_pcurve(&Edge::default(), &Face::default(), EdgePCurve::default())?;
    /// assert!(adaptor.geom2d_adaptor().curve().is_null());
    /// # Ok::<(), martensite_tkernel::standard::Failure>(())
    /// ```
    pub fn from_edge_pcurve(
        edge: &EdgeView<'_>,
        face: &FaceView<'_>,
        found: crate::brep::EdgePCurve,
    ) -> Result<Self, Failure> {
        let evaluator = if !found.pcurve.is_null() {
            Geom2dAdaptorCurve::with_range(&found.pcurve, found.first, found.last)?
        } else {
            Geom2dAdaptorCurve::default()
        };
        Ok(Self {
            evaluator,
            shapes: SharedState::new(EdgeOnFace {
                edge: edge.to_edge(),
                face: face.to_face(),
            }),
        })
    }

    /// The p-curve evaluator. Example: `adaptor.geom2d_adaptor()`.
    pub fn geom2d_adaptor(&self) -> &Geom2dAdaptorCurve {
        &self.evaluator
    }

    /// `Initialize(E, F)`: stores the edge and the face, then loads the p-curve of the
    /// edge on the face on its range when there is one (a missing p-curve leaves the
    /// previous curve loaded); `adaptor.initialize(&edge, &face)?`.
    pub fn initialize(&self, edge: &EdgeView<'_>, face: &FaceView<'_>) -> Result<(), Failure> {
        *self.shapes.write() = EdgeOnFace {
            edge: edge.to_edge(),
            face: face.to_face(),
        };
        let found = BRepTool::curve_on_face(edge, face)?;
        if !found.pcurve.is_null() {
            self.evaluator
                .load_range(&found.pcurve, found.first, found.last)?;
        }
        Ok(())
    }

    /// `Edge()`; `adaptor.edge()`.
    pub fn edge(&self) -> Edge {
        self.shapes.read().edge.to_edge()
    }

    /// `Face()`; `adaptor.face()`.
    pub fn face(&self) -> Face {
        self.shapes.read().face.to_face()
    }
}

impl Adaptor2dCurve2d for BRepAdaptorCurve2d {
    /// `ShallowCopy()`: the curve, its kind and range copied (the caches rebuilt on
    /// demand), with the edge and the face.
    fn shallow_copy(&self) -> Result<Handle<dyn Adaptor2dCurve2d>, Failure> {
        let copy = Self {
            evaluator: self.evaluator.shallow_adaptor()?,
            shapes: SharedState::new(self.shapes.read().clone()),
        };
        Ok(Handle::new(copy).into_upcast())
    }

    inherited_curve2d_members!();
}
