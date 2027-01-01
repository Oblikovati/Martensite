//! Cached lock-free analytic surface point evaluator for batch node insertion and deflection checks.
use crate::imesh_data::FaceHandle;
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkmath::elslib;
use martensite_tkmath::geom_abs::SurfaceType;
use martensite_tkmath::gp::{Cone3, Cylinder3, Plane3, Point2, Point3, Sphere3, Torus3};

enum AnalyticSurface {
    Plane(Plane3),
    Cylinder(Cylinder3),
    Cone(Cone3),
    Sphere(Sphere3),
    Torus(Torus3),
    Other,
}

pub(super) struct FastSurfaceEval {
    analytic: AnalyticSurface,
    surface: Handle<BRepAdaptorSurface>,
}

impl FastSurfaceEval {
    pub(super) fn from_face(face: &FaceHandle) -> Result<Self, Failure> {
        let surface = face.get_surface();
        let is_identity = face
            .get_face()
            .map(|topo| topo.location().is_identity())
            .unwrap_or(false);
        let analytic = if is_identity {
            extract_analytic(&surface)?
        } else {
            AnalyticSurface::Other
        };
        Ok(Self { analytic, surface })
    }

    #[inline]
    pub(super) fn value(&self, point: Point2) -> Result<Point3, Failure> {
        self.d0(point.x(), point.y())
    }

    #[inline]
    pub(super) fn d0(&self, u: f64, v: f64) -> Result<Point3, Failure> {
        Ok(match &self.analytic {
            AnalyticSurface::Plane(plane) => elslib::value(u, v, plane),
            AnalyticSurface::Cylinder(cylinder) => elslib::value(u, v, cylinder),
            AnalyticSurface::Cone(cone) => elslib::value(u, v, cone),
            AnalyticSurface::Sphere(sphere) => elslib::value(u, v, sphere),
            AnalyticSurface::Torus(torus) => elslib::value(u, v, torus),
            AnalyticSurface::Other => self.surface.d0(u, v)?,
        })
    }
}

fn extract_analytic(surface: &Handle<BRepAdaptorSurface>) -> Result<AnalyticSurface, Failure> {
    let Some(surf) = surface.get() else {
        return Ok(AnalyticSurface::Other);
    };
    Ok(match surf.get_type()? {
        SurfaceType::Plane => AnalyticSurface::Plane(surf.plane()?),
        SurfaceType::Cylinder => AnalyticSurface::Cylinder(surf.cylinder()?),
        SurfaceType::Cone => AnalyticSurface::Cone(surf.cone()?),
        SurfaceType::Sphere => AnalyticSurface::Sphere(surf.sphere()?),
        SurfaceType::Torus => AnalyticSurface::Torus(surf.torus()?),
        _ => AnalyticSurface::Other,
    })
}
