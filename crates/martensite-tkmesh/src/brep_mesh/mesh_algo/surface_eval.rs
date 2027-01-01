//! Cached lock-free direct surface point evaluator for batch node insertion and deflection checks.
use crate::imesh_data::FaceHandle;
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::geom_adaptor::DirectSurfaceEval;
use martensite_tkmath::gp::{Point2, Point3};

pub(super) struct FastSurfaceEval {
    direct: Option<DirectSurfaceEval>,
    surface: Handle<BRepAdaptorSurface>,
}

impl FastSurfaceEval {
    pub(super) fn from_face(face: &FaceHandle) -> Result<Self, Failure> {
        let surface = face.get_surface();
        let direct = surface
            .get()
            .and_then(|s| DirectSurfaceEval::from_adaptor(s));
        Ok(Self { direct, surface })
    }

    #[inline]
    pub(super) fn value(&self, point: Point2) -> Result<Point3, Failure> {
        self.d0(point.x(), point.y())
    }

    #[inline]
    pub(super) fn d0(&self, u: f64, v: f64) -> Result<Point3, Failure> {
        match &self.direct {
            Some(direct) => direct.d0(u, v),
            None => self.surface.d0(u, v),
        }
    }
}
