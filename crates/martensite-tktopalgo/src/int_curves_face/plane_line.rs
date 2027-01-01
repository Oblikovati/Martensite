//! Stack-only analytic `Line3` against `Plane3` intersection for `IntCurvesFaceIntersector` (#742).
use super::intersector::IntCurvesFaceIntersector;
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkgeomalgo::int_curve_surface::inter_utils::{
    THE_TOLERANCE_ANGULAIRE, THE_TOLTANGENCY,
};
use martensite_tkgeomalgo::int_curve_surface::{IntersectionPoint, TransitionOnCurve};
use martensite_tkgeombase::int_ana::IntConicQuad;
use martensite_tkmath::gp::{Line3, Plane3, Vector3};
use martensite_tkmath::{elclib, elslib};

/// Immutable plane frame and restricted UV domain captured at `IntCurvesFaceIntersector::new`.
#[derive(Clone, Copy)]
pub(super) struct PlaneDomain {
    pub(super) plane: Plane3,
    pub(super) normal: Vector3,
    pub(super) norm: f64,
    pub(super) u0: f64,
    pub(super) u1: f64,
    pub(super) v0: f64,
    pub(super) v1: f64,
}

impl PlaneDomain {
    pub(super) fn from_surface(surface: &dyn Adaptor3dSurface) -> Result<Self, Failure> {
        let plane = surface.plane()?;
        let pos = plane.position();
        let normal = Vector3::from(pos.x_direction()).crossed(Vector3::from(pos.y_direction()));
        Ok(Self {
            plane,
            normal,
            norm: normal.magnitude(),
            u0: surface.first_u_parameter()?,
            u1: surface.last_u_parameter()?,
            v0: surface.first_v_parameter()?,
            v1: surface.last_v_parameter()?,
        })
    }
}

impl IntCurvesFaceIntersector {
    /// Analytic `Line3` vs `Plane3` intersection without dynamic curve or interval heap allocations.
    pub(super) fn perform_plane_line(
        &mut self,
        line: &Line3,
        domain: PlaneDomain,
        par_min: f64,
        par_max: f64,
    ) -> Result<(), Failure> {
        let int_ana =
            IntConicQuad::line_plane(*line, domain.plane, THE_TOLERANCE_ANGULAIRE, 0.0, 0.0)?;
        if !int_ana.is_done() {
            self.my_is_parallel = false;
            return Ok(());
        }
        if int_ana.is_in_quadric()? || int_ana.is_parallel()? {
            self.my_is_parallel = true;
            return Ok(());
        }
        let Some(point) = plane_hit_in_domain(line, &domain, &int_ana)? else {
            self.my_is_parallel = false;
            return Ok(());
        };
        self.classify_and_insert_points(std::slice::from_ref(&point), par_min, par_max)
    }
}

fn plane_hit_in_domain(
    line: &Line3,
    domain: &PlaneDomain,
    int_ana: &IntConicQuad,
) -> Result<Option<IntersectionPoint>, Failure> {
    if int_ana.nb_points()? < 1 {
        return Ok(None);
    }
    let w = int_ana.param_on_conic(1)?;
    let inf = precision::infinite();
    if (-inf - w) >= THE_TOLTANGENCY || (w - inf) >= THE_TOLTANGENCY {
        return Ok(None);
    }
    let (u, v) = elslib::plane_parameters(domain.plane.position(), int_ana.point(1)?);
    if (domain.u0 - u) >= THE_TOLTANGENCY
        || (u - domain.u1) >= THE_TOLTANGENCY
        || (domain.v0 - v) >= THE_TOLTANGENCY
        || (v - domain.v1) >= THE_TOLTANGENCY
    {
        return Ok(None);
    }
    let transition = plane_line_transition(domain, line)?;
    let pnt = elclib::line_value(w, line.position());
    Ok(Some(IntersectionPoint::new(pnt, u, v, w, transition)))
}

fn plane_line_transition(domain: &PlaneDomain, line: &Line3) -> Result<TransitionOnCurve, Failure> {
    let mut d1w = Vector3::from(line.direction());
    if !(domain.norm > THE_TOLERANCE_ANGULAIRE && d1w.square_magnitude() > THE_TOLERANCE_ANGULAIRE)
    {
        return Ok(TransitionOnCurve::Tangent);
    }
    d1w.normalize()?;
    let cos_dir = domain.normal.dot(d1w) / domain.norm;
    if -cos_dir > THE_TOLERANCE_ANGULAIRE {
        return Ok(TransitionOnCurve::In);
    }
    if cos_dir > THE_TOLERANCE_ANGULAIRE {
        return Ok(TransitionOnCurve::Out);
    }
    Ok(TransitionOnCurve::Tangent)
}
