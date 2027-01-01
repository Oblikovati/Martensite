//! `BRepAdaptor_Curve`: an edge seen as a 3D curve.
use super::forward::inherited_curve_members;
use crate::brep::BRepTool;
use crate::topods::Edge;
use crate::topods::{EdgeView, FaceView};
use martensite_tkernel::impl_transient;
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::standard::{Failure, Handle, SharedState};
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkg2d::geom2d::Geom2dCurve;
use martensite_tkg2d::geom2d_adaptor::Geom2dAdaptorCurve;
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dCurveOnSurface, Adaptor3dSurface};
use martensite_tkg3d::geom::{
    GeomBSplineCurve, GeomBezierCurve, GeomCurveD1, GeomCurveD2, GeomCurveD3, GeomOffsetCurve,
    GeomSurface,
};
use martensite_tkg3d::geom_adaptor::{
    GeomAdaptorSurface, GeomAdaptorTransformedCurve, GeomTransformedCurveSource,
};
use martensite_tkmath::geom_abs::{CurveType, Shape};
use martensite_tkmath::gp::{
    Circle3, Ellipse3, Hyperbola3, Line3, Parabola3, Point3, Transform3, Vector3,
};

/// An edge seen as a 3D curve (`BRepAdaptor_Curve`): its 3D curve, or its first curve
/// on a surface when it has none, or its curve on a given face, transformed by the
/// edge location.
///
/// The native class derives from `GeomAdaptor_TransformedCurve`; the Rust type embeds
/// a transformed evaluator and forwards inherited evaluations to it. The
/// members take `&self`, the edge is kept behind a lock.
///
/// ```
/// use martensite_tkbrep::brep::BRepBuilder;
/// use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve;
/// use martensite_tkbrep::topods::Edge;
/// use martensite_tkernel::standard::Handle;
/// use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
/// use martensite_tkg3d::geom::{GeomCurve, GeomLine};
/// use martensite_tkmath::gp::{Axis1, Point3};
/// let line: Handle<dyn GeomCurve> = Handle::new(GeomLine::new(Axis1::default())).into_upcast();
/// let mut edge = Edge::default();
/// let builder = BRepBuilder::default();
/// builder.make_edge_with_curve(&mut edge, &line, 1e-7)?;
/// builder.range(&edge, 0.0, 2.0, false)?;
/// let curve = BRepAdaptorCurve::with_edge(&edge)?;
/// assert_eq!(curve.value(2.0)?, Point3::new(0.0, 0.0, 2.0));
/// # Ok::<(), martensite_tkernel::standard::Failure>(())
/// ```
#[derive(Default)]
pub struct BRepAdaptorCurve {
    evaluator: GeomAdaptorTransformedCurve,
    edge: SharedState<Edge>,
}
impl Clone for BRepAdaptorCurve {
    /// Copies edge/adaptor values while retaining nested owners; `let copied = source.clone();`.
    fn clone(&self) -> Self {
        self.copy_with(self.evaluator.clone())
    }
}

impl_transient!(
    BRepAdaptorCurve,
    "BRepAdaptor_Curve",
    GeomAdaptorTransformedCurve,
    interfaces: [dyn Adaptor3dCurve, dyn GeomTransformedCurveSource]
);

impl BRepAdaptorCurve {
    /// `BRepAdaptor_Curve(E)`: the 3D curve of `edge`, or its first curve on a surface;
    /// Standard_NullObject when it has neither; `BRepAdaptorCurve::with_edge(&edge)?`.
    pub fn with_edge(edge: &EdgeView<'_>) -> Result<Self, Failure> {
        let adaptor = Self::default();
        adaptor.initialize(edge)?;
        Ok(adaptor)
    }

    /// `BRepAdaptor_Curve(E, F)`: the curve on `face` of `edge`;
    /// `BRepAdaptorCurve::with_edge_on_face(&edge, &face)?`.
    pub fn with_edge_on_face(edge: &EdgeView<'_>, face: &FaceView<'_>) -> Result<Self, Failure> {
        let adaptor = Self::default();
        adaptor.initialize_on_face(edge, face)?;
        Ok(adaptor)
    }

    /// Build a 3D curve-on-surface adaptor from an already resolved `EdgePCurve` and face surface.
    ///
    /// ```
    /// use martensite_tkbrep::brep::{BRepBuilder, BRepTool};
    /// use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve;
    /// use martensite_tkbrep::topods::{Edge, Face};
    /// use martensite_tkernel::standard::Handle;
    /// use martensite_tkg3d::geom::{GeomCurve, GeomLine, GeomPlane};
    /// use martensite_tkmath::gp::{Axis1, Direction3, Point3};
    /// let builder = BRepBuilder::default();
    /// let plane = GeomPlane::from_point(Point3::default(), Direction3::new(0.0, 0.0, 1.0)?)?;
    /// let mut face = Face::default();
    /// builder.make_face_on_surface(&mut face, &Handle::new(plane).into_upcast(), 1e-7)?;
    /// let line: Handle<dyn GeomCurve> = Handle::new(GeomLine::new(Axis1::default())).into_upcast();
    /// let mut edge = Edge::default();
    /// builder.make_edge_with_curve(&mut edge, &line, 1e-7)?;
    /// builder.range(&edge, 0.0, 1.0, false)?;
    /// let (surface, loc) = BRepTool::surface_with_location(&face)?;
    /// let pcurve = BRepTool::curve_on_face(&edge, &face)?;
    /// let adaptor = BRepAdaptorCurve::from_edge_pcurve_on_surface(&edge, &pcurve, &surface, &loc)?;
    /// assert!(!adaptor.edge().is_null());
    /// # Ok::<(), martensite_tkernel::standard::Failure>(())
    /// ```
    pub fn from_edge_pcurve_on_surface(
        edge: &EdgeView<'_>,
        found: &crate::brep::EdgePCurve,
        surface: &Handle<dyn GeomSurface>,
        location: &martensite_tkmath::toploc::Location,
    ) -> Result<Self, Failure> {
        let adaptor = Self::default();
        adaptor.evaluator.load_curve_on_surface(&Handle::default());
        *adaptor.edge.write() = edge.to_edge();
        let con_surf = curve_on_surface(&found.pcurve, surface, found.first, found.last)?;
        adaptor.evaluator.load_curve_on_surface(&con_surf);
        adaptor.evaluator.set_trsf(location.transformation());
        Ok(adaptor)
    }

    /// The transformed evaluator. Example: `adaptor.transformed_curve()`.
    pub fn transformed_curve(&self) -> &GeomAdaptorTransformedCurve {
        &self.evaluator
    }

    /// `Reset()`: unloads the curve, the curve on surface, the edge and the
    /// transformation; `adaptor.reset()`.
    pub fn reset(&self) {
        if let Some(curve) = self.evaluator.change_curve().get() {
            curve.reset();
        }
        self.evaluator.load_curve_on_surface(&Handle::default());
        *self.edge.write() = Edge::default();
        self.evaluator.set_trsf(Transform3::default());
    }

    /// `Initialize(E)`: loads the 3D curve of `edge` on its range, else its first curve on
    /// a surface; Standard_NullObject ("No geometry") when it has neither, after the
    /// edge is stored and the curve on surface dropped; `adaptor.initialize(&edge)?`.
    pub fn initialize(&self, edge: &EdgeView<'_>) -> Result<(), Failure> {
        self.evaluator.load_curve_on_surface(&Handle::default());
        *self.edge.write() = edge.to_edge();
        let found = BRepTool::curve_with_location(edge)?;
        let location = if found.curve.is_null() {
            self.load_first_curve_on_surface(edge)?
        } else {
            self.evaluator
                .load_range(&found.curve, found.first, found.last)?;
            found.location
        };
        self.evaluator.set_trsf(location.transformation());
        Ok(())
    }

    /// The first curve on a surface of `edge`, loaded as the curve on surface; returns
    /// its location.
    fn load_first_curve_on_surface(
        &self,
        edge: &EdgeView<'_>,
    ) -> Result<martensite_tkmath::toploc::Location, Failure> {
        let found = BRepTool::first_curve_on_surface(edge)?;
        if found.pcurve.is_null() {
            return Err(Failure::with_type(
                "Standard_NullObject",
                "BRepAdaptor_Curve::No geometry",
                "",
            ));
        }
        let con_surf = curve_on_surface(&found.pcurve, &found.surface, found.first, found.last)?;
        self.evaluator.load_curve_on_surface(&con_surf);
        Ok(found.location)
    }

    /// `Initialize(E, F)`: loads the curve on `face` of `edge` (its p-curve on the face's
    /// surface), transformed by the face location; `adaptor.initialize_on_face(&e, &f)?`.
    pub fn initialize_on_face(
        &self,
        edge: &EdgeView<'_>,
        face: &FaceView<'_>,
    ) -> Result<(), Failure> {
        self.evaluator.load_curve_on_surface(&Handle::default());
        *self.edge.write() = edge.to_edge();
        let (surface, location) = BRepTool::surface_with_location(face)?;
        let found = BRepTool::curve_on_face(edge, face)?;
        let con_surf = curve_on_surface(&found.pcurve, &surface, found.first, found.last)?;
        self.evaluator.load_curve_on_surface(&con_surf);
        self.evaluator.set_trsf(location.transformation());
        Ok(())
    }

    /// `Edge()`; `adaptor.edge()`.
    pub fn edge(&self) -> Edge {
        self.edge.read().clone()
    }

    /// `Tolerance()`: the tolerance of the edge; `adaptor.tolerance()?`.
    pub fn tolerance(&self) -> Result<f64, Failure> {
        BRepTool::edge_tolerance(&self.edge())
    }

    /// The native copy constructor: the parent adaptor copied (the 3D adaptor by value,
    /// the curve on surface shared), and the edge.
    fn copy_with(&self, evaluator: GeomAdaptorTransformedCurve) -> Self {
        Self {
            evaluator,
            edge: SharedState::new(self.edge()),
        }
    }
}

/// `new Adaptor3d_CurveOnSurface()` loaded with the p-curve on `[first, last]` and the
/// untrimmed surface, as the two `Initialize` members build it.
fn curve_on_surface(
    pcurve: &Handle<dyn Geom2dCurve>,
    surface: &Handle<dyn GeomSurface>,
    first: f64,
    last: f64,
) -> Result<Handle<Adaptor3dCurveOnSurface>, Failure> {
    let adapted_surface = GeomAdaptorSurface::default();
    adapted_surface.load(surface)?;
    let adapted_curve = Geom2dAdaptorCurve::default();
    adapted_curve.load_range(pcurve, first, last)?;
    let con_surf = Adaptor3dCurveOnSurface::default();
    let curve: Handle<dyn Adaptor2dCurve2d> = Handle::new(adapted_curve).into_upcast();
    let surface: Handle<dyn Adaptor3dSurface> = Handle::new(adapted_surface).into_upcast();
    con_surf.load(&curve, &surface)?;
    Ok(Handle::new(con_surf))
}

impl Adaptor3dCurve for BRepAdaptorCurve {
    /// `ShallowCopy()`: shallow copies of the 3D adaptor and of the curve on surface,
    /// the transformation and the edge.
    fn shallow_copy(&self) -> Result<Handle<dyn Adaptor3dCurve>, Failure> {
        Ok(Handle::new(self.copy_with(self.evaluator.shallow_adaptor()?)).into_upcast())
    }

    /// `Trim(First, Last, Tol)`: a copy of this adaptor (edge and transformation kept)
    /// whose 3D curve is reloaded on `[first, last]`, or whose curve on surface is
    /// trimmed.
    fn trim(
        &self,
        first: f64,
        last: f64,
        tolerance: f64,
    ) -> Result<Handle<dyn Adaptor3dCurve>, Failure> {
        let parent = GeomAdaptorTransformedCurve::default();
        if self.evaluator.is_3d_curve() {
            parent.load_range(&self.evaluator.geom_curve(), first, last)?;
        } else {
            let trimmed = self
                .evaluator
                .curve_on_surface()?
                .trim(first, last, tolerance)?;
            parent.load_curve_on_surface(&trimmed.cast());
        }
        parent.set_trsf(self.evaluator.trsf());
        Ok(Handle::new(self.copy_with(parent)).into_upcast())
    }

    inherited_curve_members!();
}

impl GeomTransformedCurveSource for BRepAdaptorCurve {
    fn transformed_curve(&self) -> &GeomAdaptorTransformedCurve {
        BRepAdaptorCurve::transformed_curve(self)
    }
}

#[cfg(test)]
mod initialization_failure_tests;
