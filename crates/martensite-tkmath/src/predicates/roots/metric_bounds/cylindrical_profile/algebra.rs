// SPDX-License-Identifier: GPL-2.0-only
use super::*;
use crate::predicates::roots::certificate_arithmetic::{
    bounded_dyadic::MAX_BERNSTEIN_PRODUCT_DEGREE, bounded_failure::BoundedArithmeticFailure,
};

pub(super) use crate::predicates::roots::certificate_arithmetic::bernstein_curve::derivative;

pub(super) fn elevate(
    poles: &[Interval],
    degree: usize,
    arithmetic: &mut Arithmetic<'_>,
) -> Checked<Vec<Interval>> {
    let one = arithmetic.scalar(1.)?;
    let ones_len = admit_elevation(poles.len(), degree)?;
    if ones_len == 1 {
        return elevate_identity(poles, arithmetic);
    }
    if poles.len() == 1 && poles[0].is_inline_pair() {
        return elevate_constant(&poles[0], ones_len, arithmetic);
    }
    Ok(polynomial::product(
        poles,
        &vec![one; ones_len],
        arithmetic,
    )?)
}

fn admit_elevation(poles_len: usize, degree: usize) -> Checked<usize> {
    let ones_len = (degree + 2).saturating_sub(poles_len);
    let total = poles_len.saturating_add(ones_len);
    if poles_len == 0 || ones_len == 0 || total > MAX_BERNSTEIN_PRODUCT_DEGREE + 2 {
        return Err(BoundedArithmeticFailure::CoefficientCount {
            left: poles_len,
            right: ones_len,
        }
        .into());
    }
    Ok(ones_len)
}

fn elevate_identity(poles: &[Interval], arithmetic: &mut Arithmetic<'_>) -> Checked<Vec<Interval>> {
    for pole in poles {
        arithmetic.certificate_step()?;
        arithmetic.check_unit_product_bits(pole)?;
        arithmetic.certificate_step()?;
        arithmetic.certificate_step()?;
    }
    Ok(poles.to_vec())
}

fn elevate_constant(
    pole: &Interval,
    count: usize,
    arithmetic: &mut Arithmetic<'_>,
) -> Checked<Vec<Interval>> {
    for _ in 0..count {
        arithmetic.certificate_step()?;
        arithmetic.check_unit_product_bits(pole)?;
        arithmetic.certificate_step()?;
        arithmetic.certificate_step()?;
    }
    Ok(vec![pole.clone(); count])
}

pub(in crate::predicates::roots::metric_bounds) fn difference(
    a: &[Interval],
    b: &[Interval],
    arithmetic: &mut Arithmetic<'_>,
) -> Checked<Vec<Interval>> {
    let degree = a.len().max(b.len()) - 1;
    let a = elevate(a, degree, arithmetic)?;
    let b = elevate(b, degree, arithmetic)?;
    Ok(polynomial::difference(&a, &b, arithmetic)?)
}

pub(in crate::predicates::roots::metric_bounds) fn sum(
    a: &[Interval],
    b: &[Interval],
    arithmetic: &mut Arithmetic<'_>,
) -> Checked<Vec<Interval>> {
    let degree = a.len().max(b.len()) - 1;
    let a = elevate(a, degree, arithmetic)?;
    let b = elevate(b, degree, arithmetic)?;
    Ok(polynomial::sum(&a, &b, arithmetic)?)
}

pub(in crate::predicates::roots::metric_bounds) fn hull(poles: &[Interval]) -> Interval {
    Interval {
        lower: polynomial::lower(poles),
        upper: poles
            .iter()
            .fold(poles[0].upper.clone(), |a, b| a.max(b.upper.clone())),
    }
}

pub(in crate::predicates::roots::metric_bounds) fn point_upper(value: &Interval) -> Interval {
    Interval {
        lower: value.upper.clone(),
        upper: value.upper.clone(),
    }
}

pub(in crate::predicates::roots::metric_bounds) fn magnitude(poles: &[Interval]) -> Interval {
    let bound = polynomial::magnitude(poles);
    Interval {
        lower: bound.clone(),
        upper: bound,
    }
}

pub(super) fn widen(
    poles: &mut [Interval],
    error: &Interval,
    arithmetic: &mut Arithmetic<'_>,
) -> Checked<()> {
    let delta = Interval {
        lower: -error.upper.clone(),
        upper: error.upper.clone(),
    };
    for pole in poles {
        *pole = arithmetic.add(pole, &delta)?;
    }
    Ok(())
}

pub(in crate::predicates::roots::metric_bounds) fn remainder(
    amplitude: &Interval,
    order: u64,
    arithmetic: &mut Arithmetic<'_>,
) -> Checked<Interval> {
    let mut bound = arithmetic.scalar(1.)?;
    for k in 1..=order {
        bound = arithmetic.multiply(&bound, amplitude)?;
        bound = arithmetic.fraction(&bound, 1, k)?;
    }
    Ok(point_upper(&bound))
}
