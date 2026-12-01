//! `BRep_TVertex`: the vertex TShape with a point, a tolerance and point representations.
use super::dump::{dump_base, dump_class_name, dump_field};
use super::point_representation::BRepPointRepresentation;
use crate::topods::{self, TShape, TShapeBase, TVertexSource, dump_tshape};
use martensite_tkernel::impl_transient;
use martensite_tkernel::standard::dump::{self, DumpStream};
use martensite_tkernel::standard::real::real_epsilon;
use martensite_tkernel::standard::{Failure, Handle, SharedState};
use martensite_tkmath::gp::Point3;
use std::io;

/// The private fields of `BRep_TVertex`.
#[derive(Clone)]
pub(crate) struct TVertexFields {
    pub(crate) point: Point3,
    pub(crate) tolerance: f64,
    pub(crate) points: Vec<Handle<dyn BRepPointRepresentation>>,
}

/// `BRep_TVertex`: a vertex with its 3D point, its tolerance (`RealEpsilon()` when
/// new) and its parameters on curves and surfaces.
///
/// ```
/// use martensite_tkbrep::brep::BRepTVertex;
/// let vertex = BRepTVertex::new();
/// vertex.update_tolerance(1e-3);
/// vertex.update_tolerance(1e-5);
/// assert_eq!(vertex.tolerance(), 1e-3);
/// ```
pub struct BRepTVertex {
    tshape: TShapeBase,
    pub(crate) fields: SharedState<TVertexFields>,
}
impl_transient!(BRepTVertex, "BRep_TVertex", dyn TVertexSource, interfaces: [dyn TShape, dyn TVertexSource]);

impl BRepTVertex {
    /// `BRep_TVertex()`: the origin with the tolerance `RealEpsilon()`; `BRepTVertex::new()`.
    pub fn new() -> Self {
        Self {
            tshape: topods::TVertex::initial_base(),
            fields: SharedState::new(TVertexFields {
                point: Point3::default(),
                tolerance: real_epsilon(),
                points: Vec::new(),
            }),
        }
    }
    /// `Tolerance()`; `vertex.tolerance()`.
    pub fn tolerance(&self) -> f64 {
        self.fields.read().tolerance
    }
    /// `Tolerance(T)`; `vertex.set_tolerance(1e-7)`.
    pub fn set_tolerance(&self, tolerance: f64) {
        self.fields.write().tolerance = tolerance;
    }
    /// `UpdateTolerance(T)`: keeps the larger tolerance; `vertex.update_tolerance(1e-7)`.
    pub fn update_tolerance(&self, tolerance: f64) {
        let mut fields = self.fields.write();
        if tolerance > fields.tolerance {
            fields.tolerance = tolerance;
        }
    }
    /// `Pnt()`; `vertex.pnt()`.
    pub fn pnt(&self) -> Point3 {
        self.fields.read().point
    }
    /// `Pnt(P)`; `vertex.set_pnt(point)`.
    pub fn set_pnt(&self, point: Point3) {
        self.fields.write().point = point;
    }
    /// `Points()`: a copy of the list of point representations; `vertex.points()`.
    pub fn points(&self) -> Vec<Handle<dyn BRepPointRepresentation>> {
        self.fields.read().points.clone()
    }
    /// Borrows the stored point representations under a read lock without cloning the `Vec`;
    /// `vertex.with_points(|points| points.len())`.
    pub fn with_points<R>(
        &self,
        read: impl FnOnce(&[Handle<dyn BRepPointRepresentation>]) -> R,
    ) -> R {
        read(&self.fields.read().points)
    }
    /// `ChangePoints()`: lends the stored list to `edit`, which must not call this
    /// vertex; `vertex.change_points(|points| points.clear())`.
    pub fn change_points<R>(
        &self,
        edit: impl FnOnce(&mut Vec<Handle<dyn BRepPointRepresentation>>) -> R,
    ) -> R {
        edit(&mut self.fields.write().points)
    }
}

impl Default for BRepTVertex {
    fn default() -> Self {
        Self::new()
    }
}

impl TVertexSource for BRepTVertex {}

impl TShape for BRepTVertex {
    fn tshape_base(&self) -> &TShapeBase {
        &self.tshape
    }
    /// A new vertex with the same point and tolerance, without point representations.
    fn empty_copy(&self) -> Result<Handle<dyn TShape>, Failure> {
        let copy = Self::new();
        copy.set_pnt(self.pnt());
        copy.set_tolerance(self.tolerance());
        Ok(Handle::new(copy).into_upcast())
    }
    /// The class name, the `TopoDS_TShape` dump, the point, the tolerance and each
    /// point representation.
    fn dump_json(&self, output: &mut DumpStream, depth: i32) -> io::Result<()> {
        let address = std::ptr::from_ref(self).cast::<()>() as usize;
        dump_class_name(output, "BRep_TVertex")?;
        dump_base(output, depth, |nested, _| {
            dump_tshape(self.tshape_base(), address, nested)
        })?;
        let fields = self.fields.read().clone();
        dump_field(output, depth, "Pnt", |nested, _| {
            fields.point.dump_json(nested)
        })?;
        dump::dump_real(output, "Tolerance", fields.tolerance)?;
        for point in &fields.points {
            let Some(point) = point.get() else { continue };
            dump_field(output, depth, "PointRepresentation", |nested, d| {
                point.dump_json(nested, d)
            })?;
        }
        Ok(())
    }
}
