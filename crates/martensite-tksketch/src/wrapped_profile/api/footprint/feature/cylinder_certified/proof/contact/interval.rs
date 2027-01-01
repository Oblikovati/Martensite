// SPDX-License-Identifier: GPL-2.0-only
//! Directed intervals for literal decoded coefficients and positive denominators.
#[derive(Clone, Copy)]
pub(super) struct Range(pub(super) [f64; 2]);

impl Range {
    #[inline]
    pub(super) fn point(value: f64) -> Self {
        Self([value; 2])
    }

    #[inline]
    fn wide() -> Self {
        Self([f64::NEG_INFINITY, f64::INFINITY])
    }

    #[inline]
    pub(super) fn finite(self) -> bool {
        let [lo, hi] = self.0;
        lo.is_finite() && hi.is_finite() && lo <= hi
    }

    #[inline]
    fn rounded(lo: f64, hi: f64) -> Self {
        if lo.is_nan() || hi.is_nan() {
            return Self::wide();
        }
        Self([lo.next_down(), hi.next_up()])
    }

    #[inline]
    pub(super) fn difference(self, other: Self) -> Self {
        Self::rounded(self.0[0] - other.0[1], self.0[1] - other.0[0])
    }

    #[inline]
    pub(super) fn sum(self, other: Self) -> Self {
        Self::rounded(self.0[0] + other.0[0], self.0[1] + other.0[1])
    }

    #[inline]
    pub(super) fn scale(self, scalar: f64) -> Self {
        if !self.finite() || !scalar.is_finite() {
            return Self::wide();
        }
        if scalar >= 0. {
            Self::rounded(self.0[0] * scalar, self.0[1] * scalar)
        } else {
            Self::rounded(self.0[1] * scalar, self.0[0] * scalar)
        }
    }

    #[inline]
    pub(super) fn scale_nonneg(self, factor: f64) -> Self {
        if !self.finite() || !factor.is_finite() || factor < 0. {
            return Self::wide();
        }
        Self::rounded(self.0[0] * factor, self.0[1] * factor)
    }

    #[inline]
    pub(super) fn product(self, other: Self) -> Self {
        if !self.finite() || !other.finite() {
            return Self::wide();
        }
        let [a0, a1] = self.0;
        let [b0, b1] = other.0;
        let (p0, p1, p2, p3) = (a0 * b0, a0 * b1, a1 * b0, a1 * b1);
        Self::rounded(p0.min(p1).min(p2).min(p3), p0.max(p1).max(p2).max(p3))
    }

    #[inline]
    pub(super) fn divide(self, denominator: Self) -> Self {
        if !denominator.finite() || denominator.0[0] <= 0. {
            return Self::wide();
        }
        self.product(Self::rounded(1. / denominator.0[1], 1. / denominator.0[0]))
    }

    #[inline]
    pub(super) fn magnitude(self) -> f64 {
        self.0[0].abs().max(self.0[1].abs())
    }
}

pub(super) fn derivative<const N: usize>(controls: &[[Range; N]]) -> Vec<[Range; N]> {
    if controls.len() <= 1 {
        return vec![[Range::point(0.); N]];
    }
    controls
        .windows(2)
        .map(|pair| {
            std::array::from_fn(|i| {
                pair[1][i]
                    .difference(pair[0][i])
                    .scale((controls.len() - 1) as f64)
            })
        })
        .collect()
}

pub(super) fn hull<const N: usize>(controls: &[[Range; N]]) -> [Range; N] {
    controls
        .iter()
        .copied()
        .reduce(|a, b| {
            std::array::from_fn(|i| Range([a[i].0[0].min(b[i].0[0]), a[i].0[1].max(b[i].0[1])]))
        })
        .unwrap_or([Range::wide(); N])
}

pub(super) fn prefix<const N: usize>(
    mut controls: Vec<[Range; N]>,
    end: f64,
    reverse: bool,
) -> Vec<[Range; N]> {
    if reverse {
        controls.reverse();
    }
    let Some(&first) = controls.first() else {
        return controls;
    };
    let a = Range::point(1.).difference(Range::point(end));
    let b = Range::point(end);
    let mut left = vec![first];
    for count in (1..controls.len()).rev() {
        for i in 0..count {
            controls[i] = std::array::from_fn(|j| {
                controls[i][j].product(a).sum(controls[i + 1][j].product(b))
            });
        }
        left.push(controls[0]);
    }
    left
}

pub(super) fn add(a: f64, b: f64) -> f64 {
    (a + b).next_up()
}

pub(super) fn mul(a: f64, b: f64) -> f64 {
    (a * b).next_up()
}

pub(super) fn positive(number: f64) -> bool {
    number.is_finite() && number > 0.
}
