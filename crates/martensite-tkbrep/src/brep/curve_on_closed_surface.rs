//! `BRep_CurveOnClosedSurface`: the two p-curves of a seam edge.
use super::curve_on_surface::{BRepCurveOnSurfaceSource, CurveOnSurfaceState};
use super::curve_representation::{BRepCurveRepresentation, CurveRepresentationBase};
use super::dump::{dump_base, dump_class_name, dump_field, dump_handle};
use super::errors::null_object;
use super::gcurve::{BRepGCurve, GCurveBase};
use martensite_tkernel::impl_transient;
use martensite_tkernel::precision;
use martensite_tkernel::standard::dump::{self, DumpStream};
use martensite_tkernel::standard::{Failure, Handle, SharedState};
use martensite_tkg2d::geom2d::Geom2dCurve;
use martensite_tkg3d::geom::GeomSurface;
use martensite_tkmath::geom_abs::Shape as Continuity;
use martensite_tkmath::gp::{Point2, Point3};
use martensite_tkmath::toploc::Location;
use std::io;

/// The private fields of `BRep_CurveOnClosedSurface`.
#[derive(Clone)]
pub(crate) struct ClosedSurfaceFields {
    pub(crate) pcurve2: Handle<dyn Geom2dCurve>,
    pub(crate) continuity: Continuity,
    pub(crate) uv21: Point2,
    pub(crate) uv22: Point2,
}

/// `BRep_CurveOnClosedSurface`: a curve on a closed surface with its second p-curve
/// and the continuity across the seam. Both p-curve interfaces share the original owner.
///
/// ```
/// use martensite_tkbrep::brep::{BRepCurveOnClosedSurface, BRepCurveRepresentation};
/// use martensite_tkernel::standard::Handle;
/// use martensite_tkg2d::geom2d::{Geom2dCurve, Geom2dLine};
/// use martensite_tkg3d::geom::{GeomPlane, GeomSurface};
/// use martensite_tkmath::geom_abs::Shape;
/// use martensite_tkmath::gp::{Axis2d, Axis3};
/// use martensite_tkmath::toploc::Location;
/// let line: Handle<dyn Geom2dCurve> = Handle::new(Geom2dLine::new(Axis2d::default())).into_upcast();
/// let plane: Handle<dyn GeomSurface> = Handle::new(GeomPlane::new(Axis3::default())).into_upcast();
/// let seam = BRepCurveOnClosedSurface::new(&line, &line, &plane, &Location::default(), Shape::C0).unwrap();
/// assert!(seam.is_curve_on_closed_surface() && seam.is_regularity());
/// ```
pub struct BRepCurveOnClosedSurface {
    pub(crate) first_curve: CurveOnSurfaceState,
    pub(crate) fields: SharedState<ClosedSurfaceFields>,
}
impl_transient!(BRepCurveOnClosedSurface, "BRep_CurveOnClosedSurface", dyn BRepCurveOnSurfaceSource,
    interfaces: [dyn BRepCurveRepresentation, dyn BRepGCurve, dyn BRepCurveOnSurfaceSource]);

impl BRepCurveOnClosedSurface {
    /// `BRep_CurveOnClosedSurface(PC1, PC2, S, L, C)`; a null first p-curve raises
    /// Standard_NullObject; `BRepCurveOnClosedSurface::new(&c1, &c2, &surface, &location, Shape::C0)?`.
    pub fn new(
        pcurve1: &Handle<dyn Geom2dCurve>,
        pcurve2: &Handle<dyn Geom2dCurve>,
        surface: &Handle<dyn GeomSurface>,
        location: &Location,
        continuity: Continuity,
    ) -> Result<Self, Failure> {
        let first_curve = CurveOnSurfaceState::new(pcurve1, surface, location)?;
        Ok(Self::from_components(
            first_curve,
            pcurve2.clone(),
            continuity,
        ))
    }

    fn from_components(
        first_curve: CurveOnSurfaceState,
        pcurve2: Handle<dyn Geom2dCurve>,
        continuity: Continuity,
    ) -> Self {
        Self {
            first_curve,
            fields: SharedState::new(ClosedSurfaceFields {
                pcurve2,
                continuity,
                uv21: Point2::default(),
                uv22: Point2::default(),
            }),
        }
    }

    fn copy_from_current_binding(&self) -> Result<Self, Failure> {
        let continuity = self.fields.read().continuity;
        let first_curve = self.first_curve.copy_from_current_binding()?;
        Ok(Self::from_components(
            first_curve,
            self.pcurve2()?,
            continuity,
        ))
    }

    /// The first p-curve interface. Example: `seam.as_curve_on_surface().uv_points()`.
    pub fn as_curve_on_surface(&self) -> &dyn BRepCurveOnSurfaceSource {
        self
    }

    /// `SetUVPoints(P1, P2)` of the first p-curve (inherited); `seam.set_uv_points(a, b)`.
    pub fn set_uv_points(&self, first: Point2, last: Point2) {
        self.first_curve.set_uv_points(first, last);
    }

    /// `UVPoints(P1, P2)` of the first p-curve (inherited); `seam.uv_points()`.
    pub fn uv_points(&self) -> (Point2, Point2) {
        self.first_curve.uv_points()
    }

    /// `SetUVPoints2(P1, P2)`; `seam.set_uv_points2(first, last)`.
    pub fn set_uv_points2(&self, first: Point2, last: Point2) {
        let mut fields = self.fields.write();
        fields.uv21 = first;
        fields.uv22 = last;
    }

    /// `UVPoints2(P1, P2)`; `let (first, last) = seam.uv_points2();`.
    pub fn uv_points2(&self) -> (Point2, Point2) {
        let fields = self.fields.read();
        (fields.uv21, fields.uv22)
    }

    #[inline]
    pub(crate) fn pcurve_if_on(
        &self,
        surface: &Handle<dyn GeomSurface>,
        location: &Location,
        reversed: bool,
    ) -> Option<(Handle<dyn Geom2dCurve>, f64, f64)> {
        if !reversed {
            return self.first_curve.pcurve_if_on(surface, location);
        }
        if !self.first_curve.is_on(surface, location) {
            return None;
        }
        let pcurve = self.fields.read().pcurve2.clone();
        let (first, last) = self.first_curve.gcurve.range();
        Some((pcurve, first, last))
    }

    /// The second p-curve's UV points at the finite range ends.
    fn update_uv_points2(&self) -> Result<(), Failure> {
        let first = self.first();
        if !precision::is_negative_infinite(first) {
            self.fields.write().uv21 = self.second_endpoint_uv(first)?;
        }
        let last = self.last();
        if !precision::is_positive_infinite(last) {
            self.fields.write().uv22 = self.second_endpoint_uv(last)?;
        }
        Ok(())
    }

    // Each callback can replace the binding used by the following endpoint.
    fn second_endpoint_uv(&self, parameter: f64) -> Result<Point2, Failure> {
        let pcurve = self.fields.read().pcurve2.clone();
        let curve = pcurve.get().ok_or_else(|| {
            null_object("BRep_CurveOnClosedSurface::Update: the second p-curve is null")
        })?;
        curve.d0(parameter)
    }
}

impl BRepCurveRepresentation for BRepCurveOnClosedSurface {
    fn curve_representation_base(&self) -> &CurveRepresentationBase {
        self.first_curve.gcurve.representation()
    }
    fn is_curve_on_surface(&self) -> bool {
        true
    }
    fn is_curve_on_surface_at(
        &self,
        surface: &Handle<dyn GeomSurface>,
        location: &Location,
    ) -> bool {
        self.first_curve.is_on(surface, location)
    }
    /// Returns true.
    fn is_curve_on_closed_surface(&self) -> bool {
        true
    }
    /// Returns true.
    fn is_regularity(&self) -> bool {
        true
    }
    /// Both surfaces and both locations are this representation's.
    fn is_regularity_between(
        &self,
        surface1: &Handle<dyn GeomSurface>,
        surface2: &Handle<dyn GeomSurface>,
        location1: &Location,
        location2: &Location,
    ) -> bool {
        let surface = self.first_curve.surface();
        let location = self.location();
        surface == *surface1
            && surface == *surface2
            && location == *location1
            && location == *location2
    }
    fn surface(&self) -> Result<Handle<dyn GeomSurface>, Failure> {
        Ok(self.first_curve.surface())
    }
    fn pcurve(&self) -> Result<Handle<dyn Geom2dCurve>, Failure> {
        Ok(self.first_curve.pcurve())
    }
    fn set_pcurve(&self, pcurve: &Handle<dyn Geom2dCurve>) -> Result<(), Failure> {
        self.first_curve.set_pcurve(pcurve);
        Ok(())
    }
    fn pcurve2(&self) -> Result<Handle<dyn Geom2dCurve>, Failure> {
        Ok(self.fields.read().pcurve2.clone())
    }
    fn set_pcurve2(&self, pcurve: &Handle<dyn Geom2dCurve>) -> Result<(), Failure> {
        self.fields.write().pcurve2 = pcurve.clone();
        Ok(())
    }
    /// Returns `Surface()`.
    fn surface2(&self) -> Result<Handle<dyn GeomSurface>, Failure> {
        Ok(self.first_curve.surface())
    }
    /// Returns `Location()`.
    fn location2(&self) -> Result<Location, Failure> {
        Ok(self.location())
    }
    fn continuity(&self) -> Result<Continuity, Failure> {
        Ok(self.fields.read().continuity)
    }
    fn set_continuity(&self, continuity: Continuity) -> Result<(), Failure> {
        self.fields.write().continuity = continuity;
        Ok(())
    }
    /// A new representation on the same data, then the range and both UV point pairs.
    fn copy(&self) -> Result<Handle<dyn BRepCurveRepresentation>, Failure> {
        let copy = self.copy_from_current_binding()?;
        let (first, last) = self.range();
        copy.set_range(first, last)?;
        let (uv1, uv2) = self.first_curve.uv_points();
        copy.set_uv_points(uv1, uv2);
        let (uv21, uv22) = self.uv_points2();
        copy.set_uv_points2(uv21, uv22);
        Ok(Handle::new(copy).into_upcast())
    }
    fn dump_json(&self, stream: &mut DumpStream, depth: i32) -> io::Result<()> {
        dump_class_name(stream, "BRep_CurveOnClosedSurface")?;
        dump_base(stream, depth, |nested, nested_depth| {
            self.first_curve.dump_body(nested, nested_depth)
        })?;
        let pcurve2 = self.fields.read().pcurve2.clone();
        dump_handle(stream, depth, "PCurve2", &pcurve2, |c, s, d| {
            c.dump_json(s, d)
        })?;
        // Extension dump callbacks may change the fields serialized afterward.
        let fields = self.fields.read().clone();
        dump::dump_integer(stream, "Continuity", fields.continuity as i32)?;
        dump_field(stream, depth, "UV21", |nested, _| {
            fields.uv21.dump_json(nested)
        })?;
        dump_field(stream, depth, "UV22", |nested, _| {
            fields.uv22.dump_json(nested)
        })
    }
}

impl BRepGCurve for BRepCurveOnClosedSurface {
    fn gcurve_base(&self) -> &GCurveBase {
        &self.first_curve.gcurve
    }
    fn d0(&self, u: f64) -> Result<Point3, Failure> {
        self.first_curve.d0(u)
    }
    /// The second p-curve's UV points, then `BRep_CurveOnSurface::Update`.
    fn update(&self) -> Result<(), Failure> {
        self.update_uv_points2()?;
        self.first_curve.update_uv_points()
    }
}

impl BRepCurveOnSurfaceSource for BRepCurveOnClosedSurface {
    fn curve_on_surface_state(&self) -> &CurveOnSurfaceState {
        &self.first_curve
    }
}
