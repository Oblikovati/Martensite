//! The sections of the fillet functions under their section law (#698): the circular law
//! goes to `GeomFill::GetCircle`, the others to the law poles, from the same circle data.
use super::super::law_poles::{
    LawEnds, LawPoles, apex, from_origin, law_poles, write_d0, write_d1, write_d2,
};
use super::super::linalg::vget;
use super::super::package::live_surface;
use super::super::section_jet::VectorJet;
use super::super::section_law::SectionLaw;
use super::TwoSurfaceCore;
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::geom::GeomSurfaceD2;
use martensite_tkgeomalgo::geom_fill::{
    ArcPolesD1, ArcPolesD2, CircleD0, CircleD1, CircleD2, get_circle, get_circle_d1, get_circle_d2,
};
use martensite_tkmath::gp::{Point3, Vector3};

/// The ends of the circle `c` with zero derivatives.
fn ends_d0(c: &CircleD0) -> LawEnds {
    LawEnds {
        p1: VectorJet::constant(from_origin(c.pts1)),
        p2: VectorJet::constant(from_origin(c.pts2)),
        center: VectorJet::constant(from_origin(c.center)),
        curvature: [0., 0.],
    }
}

/// The ends of `c` with their first derivatives along the guide.
fn ends_d1(c: &CircleD1) -> LawEnds {
    let mut ends = ends_d0(&c.circle);
    (ends.p1.d1, ends.p2.d1, ends.center.d1) = (c.tang1, c.tang2, c.d_center);
    ends
}

/// The ends of `c` with their first two derivatives along the guide.
fn ends_d2(c: &CircleD2) -> LawEnds {
    let mut ends = ends_d1(&c.d1);
    (ends.p1.d2, ends.p2.d2, ends.center.d2) = (c.dtang1, c.dtang2, c.d2_center);
    ends
}

/// The normal curvature of a surface at a point in the tangent direction `direction`,
/// positive when the surface bends toward `toward` (along its normal); an error naming
/// the derivatives when the first fundamental form is singular.
///
/// `II(w) / I(w)` with `w = a D1U + b D1V` the tangent projection of `direction`.
pub(crate) fn normal_curvature(
    d: &GeomSurfaceD2,
    direction: Vector3,
    toward: Vector3,
) -> Result<f64, Failure> {
    let (g11, g12, g22) = (d.d1u.dot(d.d1u), d.d1u.dot(d.d1v), d.d1v.dot(d.d1v));
    let det = g11 * g22 - g12 * g12;
    if det == 0. {
        return Err(Failure::with_message(
            "Standard_DomainError",
            &format!(
                "normal_curvature: singular D1U {:?}, D1V {:?}, expected independent derivatives",
                d.d1u, d.d1v
            ),
        ));
    }
    let (b1, b2) = (direction.dot(d.d1u), direction.dot(d.d1v));
    let (a, b) = ((b1 * g22 - b2 * g12) / det, (g11 * b2 - g12 * b1) / det);
    let w = d.d1u * a + d.d1v * b;
    let second = d.d2u * (a * a) + d.d2uv * (2. * a * b) + d.d2v * (b * b);
    Ok(second.dot(toward.normalized()?) / w.square_magnitude())
}

/// The normal curvature across the border of `surface` at `(u, v)` for the section
/// that leaves `p` toward `apex` and bends toward `center`.
fn border_curvature(
    surface: &Handle<dyn Adaptor3dSurface>,
    (u, v): (f64, f64),
    [p, apex, center]: [Vector3; 3],
) -> Result<f64, Failure> {
    let d = live_surface(surface)?.d2(u, v)?;
    normal_curvature(&d, apex - p, center - p)
}

impl TwoSurfaceCore {
    /// The face curvatures a curvature-continuous section must meet at its ends; zero
    /// for the other laws, which are only tangent to the faces.
    fn face_curvatures(&self, ends: &LawEnds) -> Result<[f64; 2], Failure> {
        if self.law != SectionLaw::CurvatureContinuous {
            return Ok([0., 0.]);
        }
        let (t, c) = (apex(ends)?.v, ends.center.v);
        let x = &self.xval;
        let k1 = border_curvature(&self.surf1, (vget(x, 1)?, vget(x, 2)?), [ends.p1.v, t, c])?;
        let k2 = border_curvature(&self.surf2, (vget(x, 3)?, vget(x, 4)?), [ends.p2.v, t, c])?;
        Ok([k1, k2])
    }

    /// The poles of the law for `ends`, with the face curvatures filled in.
    fn law_section(&self, mut ends: LawEnds) -> Result<LawPoles, Failure> {
        ends.curvature = self.face_curvatures(&ends)?;
        law_poles(self.law, &ends)
    }

    /// `Section(P, Poles, Weigths)` of the circle `c` under the law of the function.
    pub(super) fn write_section_d0(
        &self,
        c: &CircleD0,
        poles: &mut Array1<'_, Point3>,
        weights: &mut Array1<'_, f64>,
    ) -> Result<(), Failure> {
        if self.law.is_circular() {
            return get_circle(self.tconv, c, poles, weights);
        }
        write_d0(&self.law_section(ends_d0(c))?, poles, weights)
    }

    /// The section of `c` and its first derivatives; true when they are computed.
    pub(super) fn write_section_d1(
        &self,
        c: &CircleD1,
        arc: ArcPolesD1<'_, '_>,
    ) -> Result<bool, Failure> {
        if self.law.is_circular() {
            return get_circle_d1(self.tconv, c, arc);
        }
        write_d1(&self.law_section(ends_d1(c))?, arc)
    }

    /// The section of `c` and its first two derivatives; true when they are computed.
    pub(super) fn write_section_d2(
        &self,
        c: &CircleD2,
        arc: ArcPolesD2<'_, '_>,
    ) -> Result<bool, Failure> {
        if self.law.is_circular() {
            return get_circle_d2(self.tconv, c, arc);
        }
        write_d2(&self.law_section(ends_d2(c))?, arc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cylinder `(5 cos u, 5 sin u, v)` at `u = 0`: curvature 1/5 across the rulings
    /// toward the axis, 0 along them (closed form).
    fn cylinder_at_zero() -> GeomSurfaceD2 {
        GeomSurfaceD2 {
            point: Point3::new(5., 0., 0.),
            d1u: Vector3::new(0., 5., 0.),
            d1v: Vector3::new(0., 0., 1.),
            d2u: Vector3::new(-5., 0., 0.),
            ..GeomSurfaceD2::default()
        }
    }

    #[test]
    fn normal_curvature_of_a_cylinder_follows_the_closed_form() {
        let d = cylinder_at_zero();
        let inward = Vector3::new(-1., 0., 0.);
        let across = normal_curvature(&d, Vector3::new(0., 3., 0.), inward).unwrap();
        let along = normal_curvature(&d, Vector3::new(0., 0., 2.), inward).unwrap();
        let outward = normal_curvature(&d, Vector3::new(0., 1., 0.), inward * -1.).unwrap();
        assert!((across - 0.2).abs() < 1e-15 && along == 0. && (outward + 0.2).abs() < 1e-15);
    }

    #[test]
    fn normal_curvature_names_a_singular_frame() {
        let mut d = cylinder_at_zero();
        d.d1v = d.d1u;
        assert!(normal_curvature(&d, Vector3::new(0., 1., 0.), Vector3::new(1., 0., 0.)).is_err());
    }
}
