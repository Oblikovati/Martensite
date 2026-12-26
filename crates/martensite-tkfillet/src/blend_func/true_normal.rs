//! Exact 3D surface unit normal `N = -nsurf / |nsurf|` and its surface derivatives up to
//! second order, used by rolling-ball blend modes (unlike [`super::normal_terms::Projection`],
//! which projects the normal into the guide's normal plane).
use super::normal_terms::{Projection, inverse_norm};
use martensite_tkmath::gp::Vector3;

/// The unprojected 3D unit normal `-nsurf / |nsurf|` of a surface.
///
/// The leading minus sign matches [`Projection::unit_normal`] when the surface normal is
/// already orthogonal to the guide tangent (`nplan . nsurf == 0`). Because the normal does
/// not depend on the guide plane, all guide partial derivatives are identically zero.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TrueNormal {
    pub nsurf: Vector3,
    pub invnorm: f64,
}

impl TrueNormal {
    /// Constructs a `TrueNormal` from the raw cross-product normal `nsurf = D1U ^ D1V`.
    pub(crate) fn new(nsurf: Vector3) -> Self {
        Self {
            nsurf,
            invnorm: inverse_norm(nsurf.magnitude()),
        }
    }

    /// The unit normal `-nsurf * invnorm`.
    pub(crate) fn unit_normal(&self) -> Vector3 {
        -self.invnorm * self.nsurf
    }

    /// First derivative along a surface parameter with normal derivative `dns`:
    /// `invnorm^3 * (nsurf . dns) * nsurf - invnorm * dns`.
    pub(crate) fn first_derivative(&self, dns: Vector3) -> Vector3 {
        let a = self.nsurf.dot(dns);
        let inv3 = self.invnorm * self.invnorm * self.invnorm;
        let mut out = Vector3::default();
        out.set_linear_form(inv3 * a, self.nsurf, -self.invnorm, dns);
        out
    }

    /// Pure second derivative along a surface parameter with normal derivatives `dns`, `d2ns`:
    /// `invnorm^3 * (|dns|^2 + nsurf . d2ns - 3 * invnorm^2 * (nsurf . dns)^2) * nsurf
    ///  + 2 * invnorm^3 * (nsurf . dns) * dns - invnorm * d2ns`.
    pub(crate) fn second_derivative(&self, dns: Vector3, d2ns: Vector3) -> Vector3 {
        let a = self.nsurf.dot(dns);
        let b = dns.square_magnitude() + self.nsurf.dot(d2ns);
        let inv2 = self.invnorm * self.invnorm;
        let inv3 = inv2 * self.invnorm;
        let mut out = Vector3::default();
        out.set_linear_form_three(
            [
                inv3 * (b - 3.0 * inv2 * a * a),
                2.0 * inv3 * a,
                -self.invnorm,
            ],
            [self.nsurf, dns, d2ns],
        );
        out
    }

    /// Mixed second derivative along both surface parameters `u` and `v`:
    /// `invnorm^3 * (dnsu . dnsv + nsurf . d2nsuv - 3 * invnorm^2 * (nsurf . dnsu) * (nsurf . dnsv)) * nsurf
    ///  + invnorm^3 * (nsurf . dnsu) * dnsv + invnorm^3 * (nsurf . dnsv) * dnsu - invnorm * d2nsuv`.
    pub(crate) fn cross_derivative(
        &self,
        dnsu: Vector3,
        dnsv: Vector3,
        d2nsuv: Vector3,
    ) -> Vector3 {
        let au = self.nsurf.dot(dnsu);
        let av = self.nsurf.dot(dnsv);
        let buv = dnsu.dot(dnsv) + self.nsurf.dot(d2nsuv);
        let inv2 = self.invnorm * self.invnorm;
        let inv3 = inv2 * self.invnorm;
        let mut out = Vector3::default();
        out.set_linear_form_three(
            [inv3 * (buv - 3.0 * inv2 * au * av), inv3 * au, inv3 * av],
            [self.nsurf, dnsv, dnsu],
        );
        out -= self.invnorm * d2nsuv;
        out
    }
}

/// Dispatch between the guide-projected normal ([`Projection`]) and the exact 3D surface
/// normal ([`TrueNormal`]) inside the two-surface blend equations.
#[derive(Clone, Copy, Debug)]
pub(crate) enum SurfaceNormal {
    Projected(Projection),
    True(TrueNormal),
}

impl SurfaceNormal {
    pub(crate) fn unit_normal(&self) -> Vector3 {
        match self {
            Self::Projected(p) => p.unit_normal(),
            Self::True(t) => t.unit_normal(),
        }
    }

    pub(crate) fn first_derivative(&self, dns: Vector3) -> Vector3 {
        match self {
            Self::Projected(p) => p.first_derivative(dns),
            Self::True(t) => t.first_derivative(dns),
        }
    }

    pub(crate) fn guide_derivative(&self, dnplan: Vector3) -> Vector3 {
        match self {
            Self::Projected(p) => p.guide_derivative(dnplan),
            Self::True(_) => Vector3::default(),
        }
    }

    pub(crate) fn second_derivative(&self, dns: Vector3, d2ns: Vector3) -> Vector3 {
        match self {
            Self::Projected(p) => p.second_derivative(dns, d2ns),
            Self::True(t) => t.second_derivative(dns, d2ns),
        }
    }

    pub(crate) fn cross_derivative(
        &self,
        dnsu: Vector3,
        dnsv: Vector3,
        d2nsuv: Vector3,
    ) -> Vector3 {
        match self {
            Self::Projected(p) => p.cross_derivative(dnsu, dnsv, d2nsuv),
            Self::True(t) => t.cross_derivative(dnsu, dnsv, d2nsuv),
        }
    }

    pub(crate) fn guide_cross_derivative(
        &self,
        dnplan: Vector3,
        dns: Vector3,
        swapped: bool,
    ) -> Vector3 {
        match self {
            Self::Projected(p) => p.guide_cross_derivative(dnplan, dns, swapped),
            Self::True(_) => Vector3::default(),
        }
    }

    pub(crate) fn guide_second_derivative(&self, dnplan: Vector3, d2nplan: Vector3) -> Vector3 {
        match self {
            Self::Projected(p) => p.guide_second_derivative(dnplan, d2nplan),
            Self::True(_) => Vector3::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Smooth non-unit vector field `n(u, v) = (u^2 + 1, u*v + 2, v^2 - u + 3)`.
    fn field(u: f64, v: f64) -> Vector3 {
        Vector3::new(u * u + 1.0, u * v + 2.0, v * v - u + 3.0)
    }

    fn field_du(u: f64, v: f64) -> Vector3 {
        Vector3::new(2.0 * u, v, -1.0)
    }

    fn field_dv(u: f64, v: f64) -> Vector3 {
        Vector3::new(0.0, u, 2.0 * v)
    }

    fn field_d2u() -> Vector3 {
        Vector3::new(2.0, 0.0, 0.0)
    }

    fn field_d2v() -> Vector3 {
        Vector3::new(0.0, 0.0, 2.0)
    }

    fn field_d2uv() -> Vector3 {
        Vector3::new(0.0, 1.0, 0.0)
    }

    #[test]
    fn analytical_derivatives_match_central_finite_differences() {
        let (u, v) = (0.7, -0.4);
        let h = 1.0e-5;
        let tn = TrueNormal::new(field(u, v));
        let n0 = tn.unit_normal();
        assert!((n0.magnitude() - 1.0).abs() < 1e-14);

        let du = tn.first_derivative(field_du(u, v));
        let du_fd = (TrueNormal::new(field(u + h, v)).unit_normal()
            - TrueNormal::new(field(u - h, v)).unit_normal())
            / (2.0 * h);
        assert!(
            (du - du_fd).magnitude() < 1e-9,
            "du mismatch: {du:?} vs {du_fd:?}"
        );

        let dv = tn.first_derivative(field_dv(u, v));
        let dv_fd = (TrueNormal::new(field(u, v + h)).unit_normal()
            - TrueNormal::new(field(u, v - h)).unit_normal())
            / (2.0 * h);
        assert!(
            (dv - dv_fd).magnitude() < 1e-9,
            "dv mismatch: {dv:?} vs {dv_fd:?}"
        );

        let h2 = 1.0e-4;
        let d2u = tn.second_derivative(field_du(u, v), field_d2u());
        let d2u_fd = (TrueNormal::new(field(u + h2, v)).unit_normal() - 2.0 * n0
            + TrueNormal::new(field(u - h2, v)).unit_normal())
            / (h2 * h2);
        assert!(
            (d2u - d2u_fd).magnitude() < 1e-7,
            "d2u mismatch: {d2u:?} vs {d2u_fd:?}"
        );

        let d2v = tn.second_derivative(field_dv(u, v), field_d2v());
        let d2v_fd = (TrueNormal::new(field(u, v + h2)).unit_normal() - 2.0 * n0
            + TrueNormal::new(field(u, v - h2)).unit_normal())
            / (h2 * h2);
        assert!(
            (d2v - d2v_fd).magnitude() < 1e-7,
            "d2v mismatch: {d2v:?} vs {d2v_fd:?}"
        );

        let d2uv = tn.cross_derivative(field_du(u, v), field_dv(u, v), field_d2uv());
        let d2uv_fd = (TrueNormal::new(field(u + h2, v + h2)).unit_normal()
            - TrueNormal::new(field(u + h2, v - h2)).unit_normal()
            - TrueNormal::new(field(u - h2, v + h2)).unit_normal()
            + TrueNormal::new(field(u - h2, v - h2)).unit_normal())
            / (4.0 * h2 * h2);
        assert!(
            (d2uv - d2uv_fd).magnitude() < 1e-7,
            "d2uv mismatch: {d2uv:?} vs {d2uv_fd:?}"
        );
    }

    #[test]
    fn true_normal_has_zero_guide_derivatives() {
        let sn = SurfaceNormal::True(TrueNormal::new(Vector3::new(1.0, 2.0, 3.0)));
        let any = Vector3::new(0.3, -0.5, 0.8);
        assert_eq!(sn.guide_derivative(any).magnitude(), 0.0);
        assert_eq!(sn.guide_cross_derivative(any, any, false).magnitude(), 0.0);
        assert_eq!(sn.guide_second_derivative(any, any).magnitude(), 0.0);
    }
}
