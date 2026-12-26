//! The poles of a non-circular section law (#698) from the contact points and the center
//! of the rolling-ball section, with their derivatives along the guide.
//!
//! The apex `T` of the end tangents is the pole of the chord with respect to the circle,
//! `T = C + R^2 (M - C) / |M - C|^2` with `M` the middle of the chord, so it is a smooth
//! function of the contact points and the center, and its jet follows from theirs.
use super::section_jet::VectorJet;
use super::section_law::{ConicRho, SectionLaw, section_law_decline};
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::standard::Failure;
use martensite_tkg2d::geom2d::arrays::put;
use martensite_tkgeomalgo::geom_fill::{ArcPolesD1, ArcPolesD2};
use martensite_tkmath::gp::{Point3, Vector3};

/// The place of the inner poles of the curvature-continuous quartic on the end tangents,
/// as a fraction of the distance from the contact point to the apex. One half spaces the
/// control polygon evenly; see `docs/features/blend-section-laws`.
const QUARTIC_TANGENT_FRACTION: f64 = 0.5;

/// The quartic degree of the curvature-continuous section; its end curvature is
/// `(n - 1) / n * h / a^2` for a second pole at `a` and a third pole at `h` off the tangent.
const QUARTIC_DEGREE: f64 = 4.;

/// The contact points and the center of a section with their jets along the guide, and
/// the normal curvature of each face across the border (positive when the face bends
/// toward the center).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LawEnds {
    pub p1: VectorJet,
    pub p2: VectorJet,
    pub center: VectorJet,
    pub curvature: [f64; 2],
}

/// The poles of a section, their constant weights, and whether the pole jets carry exact
/// derivatives (false when a face curvature enters the poles, see `quartic_middle`).
#[derive(Clone, Debug, Default)]
pub(crate) struct LawPoles {
    pub poles: Vec<VectorJet>,
    pub weights: Vec<f64>,
    pub exact_derivatives: bool,
}

/// The Bezier degree of a non-circular law, None for the circular law (its counts come
/// from `BlendFunc::GetShape`); `law_degree(&SectionLaw::CurvatureContinuous) == Some(4)`.
pub(crate) fn law_degree(law: &SectionLaw) -> Option<i32> {
    match law {
        SectionLaw::Circular => None,
        SectionLaw::Conic(_) => Some(2),
        SectionLaw::CurvatureContinuous => Some(4),
        SectionLaw::CustomPlanar(profile) => Some(profile.degree() as i32),
    }
}

/// The weights of the poles of a non-circular law; constant along the guide, so they are
/// also the minimal weights of the approximation.
pub(crate) fn law_weights(law: &SectionLaw) -> Vec<f64> {
    match law {
        SectionLaw::Conic(rho) => vec![1., rho.apex_weight(), 1.],
        SectionLaw::CurvatureContinuous => vec![1.; 5],
        SectionLaw::CustomPlanar(profile) => profile.poles().iter().map(|p| p[2]).collect(),
        SectionLaw::Circular => Vec::new(),
    }
}

/// The apex weight `sin(phi / 2)` of the elliptic rational quadratic `[P1, T, P2]`,
/// where `phi` is the interior angle between `P1 - T` and `P2 - T` (at `90°`, `sqrt(2)/2`).
pub(crate) fn elliptic_apex_weight(p1: Vector3, t: Vector3, p2: Vector3) -> Result<f64, Failure> {
    let u = (p1 - t).normalized()?;
    let v = (p2 - t).normalized()?;
    let w = 0.5 * (u - v).magnitude();
    if !w.is_finite() || w <= f64::EPSILON {
        return Err(section_law_decline(&format!(
            "degenerate corner angle: elliptic apex weight = {w}, expected > 0"
        )));
    }
    Ok(w)
}

/// The jet of the apex of the end tangents; a decline when the faces are tangent (the
/// apex is at infinity); `apex(&ends)?.v`.
pub(crate) fn apex(ends: &LawEnds) -> Result<VectorJet, Failure> {
    let u = ends.p1.plus(ends.p2).scaled(0.5).minus(ends.center);
    let r = ends.p1.minus(ends.center);
    let (uu, rr) = (u.dot(u), r.dot(r));
    // tol:numerical: |M - C|^2 = R^2 cos^2(angle / 2) is not representable below this.
    if uu.v.is_nan() || uu.v <= rr.v * f64::EPSILON {
        return Err(section_law_decline(&format!(
            "apex of the section tangents at infinity: |M - C|^2 = {}, R^2 = {}, expected \
             faces that open below 180 degrees",
            uu.v, rr.v
        )));
    }
    Ok(ends.center.plus(u.scaled_by(rr.times(uu.recip()?))))
}

/// The poles of any section law from the corner tangent triangle `(P1, T, P2)`;
/// `SectionLaw::Circular` yields the rational quadratic elliptic arc of weight `sin(phi / 2)`.
pub(crate) fn law_poles_from_triangle(
    law: &SectionLaw,
    p1: VectorJet,
    t: VectorJet,
    p2: VectorJet,
) -> Result<LawPoles, Failure> {
    match law {
        SectionLaw::Circular => Ok(LawPoles {
            poles: vec![p1, t, p2],
            weights: vec![1., elliptic_apex_weight(p1.v, t.v, p2.v)?, 1.],
            exact_derivatives: true,
        }),
        SectionLaw::Conic(rho) => Ok(conic_poles(p1, t, p2, *rho)),
        SectionLaw::CurvatureContinuous => {
            let toward = |p: VectorJet| p.plus(t.minus(p).scaled(QUARTIC_TANGENT_FRACTION));
            Ok(LawPoles {
                poles: vec![p1, toward(p1), t, toward(p2), p2],
                weights: law_weights(law),
                exact_derivatives: true,
            })
        }
        SectionLaw::CustomPlanar(profile) => {
            let poles = profile
                .poles()
                .iter()
                .map(|&[xi, eta, _]| {
                    p1.scaled(1. - xi)
                        .plus(t.scaled(xi - eta))
                        .plus(p2.scaled(eta))
                })
                .collect();
            Ok(LawPoles {
                poles,
                weights: law_weights(law),
                exact_derivatives: true,
            })
        }
    }
}

/// The poles of the law; Standard_ProgramError for the circular law, which
/// `GeomFill::GetCircle` writes; `law_poles(&SectionLaw::CurvatureContinuous, &ends)?`.
pub(crate) fn law_poles(law: &SectionLaw, ends: &LawEnds) -> Result<LawPoles, Failure> {
    let t = apex(ends)?;
    match law {
        SectionLaw::Circular => Err(Failure::with_message(
            "Standard_ProgramError",
            "law_poles: the circular law is written by GeomFill::GetCircle",
        )),
        SectionLaw::Conic(_) | SectionLaw::CustomPlanar(_) => {
            law_poles_from_triangle(law, ends.p1, t, ends.p2)
        }
        SectionLaw::CurvatureContinuous => quartic_poles(ends, t),
    }
}

/// The rational quadratic conic `[P1, T, P2]` with the apex weight of `rho`.
fn conic_poles(p1: VectorJet, t: VectorJet, p2: VectorJet, rho: ConicRho) -> LawPoles {
    LawPoles {
        poles: vec![p1, t, p2],
        weights: law_weights(&SectionLaw::Conic(rho)),
        exact_derivatives: true,
    }
}

/// The quartic `[P1, P1 + f (T - P1), B2, P2 + f (T - P2), P2]`: the first three and the
/// last three poles fix the tangent and the curvature at each end.
fn quartic_poles(ends: &LawEnds, t: VectorJet) -> Result<LawPoles, Failure> {
    let toward = |p: VectorJet| p.plus(t.minus(p).scaled(QUARTIC_TANGENT_FRACTION));
    let flat = ends.curvature == [0., 0.];
    let middle = if flat { t } else { quartic_middle(ends, t.v)? };
    Ok(LawPoles {
        poles: vec![ends.p1, toward(ends.p1), middle, toward(ends.p2), ends.p2],
        weights: law_weights(&SectionLaw::CurvatureContinuous),
        exact_derivatives: flat,
    })
}

/// The middle pole of a quartic that meets curved faces: on the line parallel to each end
/// tangent at the offset `h = n / (n - 1) * kappa * a^2` toward the center. Its jet is
/// left at zero derivatives: they would need the third derivatives of the faces along
/// the guide, so the section reports its derivatives as unknown.
fn quartic_middle(ends: &LawEnds, t: Vector3) -> Result<VectorJet, Failure> {
    let ([p1, p2], c) = ([ends.p1.v, ends.p2.v], ends.center.v);
    let (d1, d2) = ((t - p1).normalized()?, (t - p2).normalized()?);
    let (m1, m2) = ((c - p1).normalized()?, (c - p2).normalized()?);
    let offset = |kappa: f64, p: Vector3| {
        let a = QUARTIC_TANGENT_FRACTION * (t - p).magnitude();
        QUARTIC_DEGREE / (QUARTIC_DEGREE - 1.) * kappa * a * a
    };
    let (h1, h2) = (offset(ends.curvature[0], p1), offset(ends.curvature[1], p2));
    // (B2 - P1).m1 = h1 and (B2 - P2).m2 = h2, with d1.m1 = d2.m2 = 0.
    let middle = t + d1 * (h2 / d1.dot(m2)) + d2 * (h1 / d2.dot(m1));
    Ok(VectorJet::constant(middle))
}

/// The point at the vector `v` from the origin.
fn point(v: Vector3) -> Point3 {
    Point3::new(v.x(), v.y(), v.z())
}

/// The vector from the origin to `p`.
pub(crate) fn from_origin(p: Point3) -> Vector3 {
    Vector3::new(p.x(), p.y(), p.z())
}

/// `Section(P, Poles, Weigths)` of the law: the poles and weights.
pub(crate) fn write_d0(
    lp: &LawPoles,
    poles: &mut Array1<'_, Point3>,
    weights: &mut Array1<'_, f64>,
) -> Result<(), Failure> {
    for (i, (pole, w)) in (poles.lower()..).zip(lp.poles.iter().zip(&lp.weights)) {
        put(poles, i, point(pole.v))?;
        put(weights, i, *w)?;
    }
    Ok(())
}

/// The section and its first derivatives; true when they are exact.
pub(crate) fn write_d1(lp: &LawPoles, arc: ArcPolesD1<'_, '_>) -> Result<bool, Failure> {
    write_d0(lp, arc.poles, arc.weights)?;
    for (i, pole) in (arc.d_poles.lower()..).zip(&lp.poles) {
        put(arc.d_poles, i, pole.d1)?;
        put(arc.d_weights, i, 0.)?;
    }
    Ok(lp.exact_derivatives)
}

/// The section and its first two derivatives; true when they are exact.
pub(crate) fn write_d2(lp: &LawPoles, arc: ArcPolesD2<'_, '_>) -> Result<bool, Failure> {
    let ArcPolesD2 {
        d1,
        d2_poles,
        d2_weights,
    } = arc;
    let exact = write_d1(lp, d1)?;
    for (i, pole) in (d2_poles.lower()..).zip(&lp.poles) {
        put(d2_poles, i, pole.d2)?;
        put(d2_weights, i, 0.)?;
    }
    Ok(exact)
}

#[cfg(test)]
#[path = "law_poles_tests.rs"]
mod tests;
