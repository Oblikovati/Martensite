//! Second-order jets along the guide: a value with its first and second derivatives, so
//! the poles of a section law and their derivatives come from one formula (#698).
use martensite_tkernel::standard::Failure;
use martensite_tkmath::gp::Vector3;

/// A scalar with its first two derivatives along the guide.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ScalarJet {
    pub v: f64,
    pub d1: f64,
    pub d2: f64,
}

impl ScalarJet {
    /// The product rule; `a.times(b).v == a.v * b.v`.
    pub(crate) fn times(self, o: Self) -> Self {
        Self {
            v: self.v * o.v,
            d1: self.d1 * o.v + self.v * o.d1,
            d2: self.d2 * o.v + 2. * self.d1 * o.d1 + self.v * o.d2,
        }
    }

    /// `1 / self`; a decline-free error naming the value when it is zero.
    pub(crate) fn recip(self) -> Result<Self, Failure> {
        if self.v == 0. {
            return Err(Failure::with_message(
                "Standard_DivideByZero",
                &format!("ScalarJet::recip of {self:?}, expected a non-zero value"),
            ));
        }
        let r = 1. / self.v;
        Ok(Self {
            v: r,
            d1: -self.d1 * r * r,
            d2: (2. * self.d1 * self.d1 * r - self.d2) * r * r,
        })
    }
}

/// A vector with its first two derivatives along the guide.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct VectorJet {
    pub v: Vector3,
    pub d1: Vector3,
    pub d2: Vector3,
}

impl VectorJet {
    /// A jet of zero derivatives; `VectorJet::constant(v).d1 == Vector3::default()`.
    pub(crate) fn constant(v: Vector3) -> Self {
        Self {
            v,
            ..Self::default()
        }
    }

    /// `self + o`, term by term.
    pub(crate) fn plus(self, o: Self) -> Self {
        Self {
            v: self.v + o.v,
            d1: self.d1 + o.d1,
            d2: self.d2 + o.d2,
        }
    }

    /// `self - o`, term by term.
    pub(crate) fn minus(self, o: Self) -> Self {
        self.plus(o.scaled(-1.))
    }

    /// `k * self` for a constant `k`.
    pub(crate) fn scaled(self, k: f64) -> Self {
        Self {
            v: self.v * k,
            d1: self.d1 * k,
            d2: self.d2 * k,
        }
    }

    /// `s * self` for a scalar jet `s`, by the product rule.
    pub(crate) fn scaled_by(self, s: ScalarJet) -> Self {
        Self {
            v: self.v * s.v,
            d1: self.d1 * s.v + self.v * s.d1,
            d2: self.d2 * s.v + self.d1 * (2. * s.d1) + self.v * s.d2,
        }
    }

    /// `self . o`, by the product rule.
    pub(crate) fn dot(self, o: Self) -> ScalarJet {
        ScalarJet {
            v: self.v.dot(o.v),
            d1: self.d1.dot(o.v) + self.v.dot(o.d1),
            d2: self.d2.dot(o.v) + 2. * self.d1.dot(o.d1) + self.v.dot(o.d2),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `(t, t^2, t^3)` at `t`: an independent closed form for the product rules.
    fn curve(t: f64) -> VectorJet {
        VectorJet {
            v: Vector3::new(t, t * t, t * t * t),
            d1: Vector3::new(1., 2. * t, 3. * t * t),
            d2: Vector3::new(0., 2., 6. * t),
        }
    }

    #[test]
    fn dot_follows_the_derivatives_of_the_closed_form() {
        // |c|^2 = t^2 + t^4 + t^6.
        let t = 0.7;
        let j = curve(t).dot(curve(t));
        let expected = [
            t * t + martensite_cmath::powi(t, 4) + martensite_cmath::powi(t, 6),
            2. * t + 4. * martensite_cmath::powi(t, 3) + 6. * martensite_cmath::powi(t, 5),
            2. + 12. * t * t + 30. * martensite_cmath::powi(t, 4),
        ];
        for (got, want) in [j.v, j.d1, j.d2].into_iter().zip(expected) {
            assert!((got - want).abs() < 1e-12, "{got} {want}");
        }
    }

    #[test]
    fn recip_and_scaled_by_follow_the_closed_form() {
        // s = 1 / (1 + t^2); s * c, second component t^2 / (1 + t^2).
        let t = 0.3;
        let q = ScalarJet {
            v: 1. + t * t,
            d1: 2. * t,
            d2: 2.,
        };
        let y = curve(t)
            .scaled_by(q.recip().unwrap())
            .minus(VectorJet::constant(Vector3::default()));
        let den = 1. + t * t;
        let expected = [
            t * t / den,
            2. * t / (den * den),
            (2. - 6. * t * t) / martensite_cmath::powi(den, 3),
        ];
        for (got, want) in [y.v.y(), y.d1.y(), y.d2.y()].into_iter().zip(expected) {
            assert!((got - want).abs() < 1e-12, "{got} {want}");
        }
        assert!(ScalarJet::default().recip().is_err());
        assert_eq!(
            q.times(ScalarJet {
                v: 1.,
                d1: 0.,
                d2: 0.
            }),
            q
        );
    }
}
