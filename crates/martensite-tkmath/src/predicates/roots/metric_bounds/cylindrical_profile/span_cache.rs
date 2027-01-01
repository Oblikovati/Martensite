// SPDX-License-Identifier: GPL-2.0-only
//! Operation-local exact-bit and reversed-bit caches with step-for-step work replay.
use super::*;
use crate::predicates::roots::certificate_arithmetic::{
    bernstein_curve::capture_planar, bounded_failure::BoundedArithmeticFailure,
    dyadic_int::DyadicInt,
};
use crate::predicates::roots::metric_bounds::MetricBezier;
use std::collections::BTreeMap;

type RawChecked<T> = Result<T, BoundedArithmeticFailure>;
type IntervalPair = [DyadicInt; 2];
type IntervalSeqKey = Vec<IntervalPair>;
type Homogeneous = [Vec<Interval>; 4];
type TrigEntry = ([Vec<Interval>; 2], u32);
type ResidualEntry = (Interval, u32);
type TrigKey = (u16, IntervalSeqKey);
type XyResidualKey = (u16, u64, Vec<u64>, IntervalSeqKey);
type HeightResidualKey = (u16, Vec<u64>, IntervalSeqKey);

pub(super) struct ResidualInput<'a> {
    pub(super) bits: u16,
    pub(super) curve: MetricBezier<'a, 3>,
    pub(super) stored: &'a Homogeneous,
    pub(super) weight: &'a Interval,
}

struct UvEntry {
    angles: Vec<Interval>,
    height: Vec<Interval>,
    steps: u32,
}

struct CurveEntry {
    stored: Homogeneous,
    weight: Interval,
    steps: u32,
    theta_num: Option<(Vec<Interval>, u32)>,
    z_num: Option<(Vec<Interval>, u32)>,
}

#[derive(Default)]
pub(super) struct SpanCache {
    uv: BTreeMap<(u16, Vec<[u64; 2]>), UvEntry>,
    curves: BTreeMap<(u16, Vec<u64>), CurveEntry>,
    xy_squared: BTreeMap<(u16, Vec<u64>), (Vec<Interval>, u32)>,
    weight_squared: BTreeMap<(u16, Vec<u64>), (Vec<Interval>, u32)>,
    trig: BTreeMap<TrigKey, TrigEntry>,
    xy_residual: BTreeMap<XyResidualKey, ResidualEntry>,
    height_residual: BTreeMap<HeightResidualKey, ResidualEntry>,
}

impl SpanCache {
    pub(super) fn capture_uv(
        &mut self,
        bits: u16,
        pcurve: &[[f64; 2]],
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<[Vec<Interval>; 2]> {
        let key = (bits, uv_bits(pcurve));
        if let Some(entry) = self.uv.get(&key) {
            replay_steps(entry.steps, arithmetic)?;
            return Ok([entry.angles.clone(), entry.height.clone()]);
        }
        let ([angles, height], steps) = measure(arithmetic, |a| Ok(capture_planar(pcurve, a)?))?;
        let out = [angles.clone(), height.clone()];
        self.uv.insert(
            key,
            UvEntry {
                angles,
                height,
                steps,
            },
        );
        Ok(out)
    }

    pub(super) fn capture_authored(
        &mut self,
        bits: u16,
        query: CylindricalProfileQuery<'_>,
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<[Vec<Interval>; 2]> {
        if is_unit_cap_chart(query)
            && let Some(entry) = self.uv.get(&(bits, uv_bits(query.authored)))
        {
            for angle in &entry.angles {
                arithmetic.check_unit_product_bits(angle)?;
            }
            replay_steps(entry.steps + 2 + 2 * entry.angles.len() as u32, arithmetic)?;
            return Ok([entry.angles.clone(), entry.height.clone()]);
        }
        source::authored(query, arithmetic)
    }

    pub(super) fn capture_curve(
        &mut self,
        bits: u16,
        curve: MetricBezier<'_, 3>,
        arithmetic: &mut Arithmetic<'_>,
    ) -> RawChecked<(Homogeneous, Interval)> {
        let key = (bits, curve_full_bits(curve));
        if let Some(entry) = self.curves.get(&key) {
            replay_steps_raw(entry.steps, arithmetic)?;
            return Ok((entry.stored.clone(), entry.weight.clone()));
        }
        let (stored, steps) = measure_raw(arithmetic, |a| {
            super::super::cylindrical_storage::capture(curve, a)
        })?;
        let weight = proof::minimum_weight(&stored);
        self.insert_curve(key, stored.clone(), weight.clone(), steps);
        Ok((stored, weight))
    }

    fn insert_curve(
        &mut self,
        key: (u16, Vec<u64>),
        stored: Homogeneous,
        weight: Interval,
        steps: u32,
    ) {
        self.curves.insert(
            key,
            CurveEntry {
                stored,
                weight,
                steps,
                theta_num: None,
                z_num: None,
            },
        );
    }

    pub(super) fn storage_xy_squared(
        &mut self,
        bits: u16,
        curve: MetricBezier<'_, 3>,
        stored: &Homogeneous,
        arithmetic: &mut Arithmetic<'_>,
    ) -> RawChecked<Vec<Interval>> {
        let fwd = (bits, curve_xyw_bits(curve, false));
        let rev = (bits, curve_xyw_bits(curve, true));
        if let Some(cached) = lookup_reversible_raw(&self.xy_squared, &fwd, &rev, arithmetic)? {
            return Ok(cached);
        }
        let (sum, steps) = measure_raw(arithmetic, |a| compute_xy_squared(stored, a))?;
        self.xy_squared.insert(fwd, (sum.clone(), steps));
        Ok(sum)
    }

    pub(super) fn profile_norm(
        &mut self,
        bits: u16,
        curve: MetricBezier<'_, 3>,
        stored: &Homogeneous,
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<(Vec<Interval>, DyadicInt)> {
        let xy_sq = self.storage_xy_squared(bits, curve, stored, arithmetic)?;
        replay_steps(2 * (1 + 3 * xy_sq.len() as u32), arithmetic)?;
        let lower = polynomial::lower(&xy_sq);
        Ok((xy_sq, lower))
    }

    pub(super) fn weight_squared(
        &mut self,
        bits: u16,
        curve: MetricBezier<'_, 3>,
        weights: &[Interval],
        arithmetic: &mut Arithmetic<'_>,
    ) -> RawChecked<Vec<Interval>> {
        let fwd = (bits, weight_bits(curve, false));
        let rev = (bits, weight_bits(curve, true));
        if let Some(cached) = lookup_reversible_raw(&self.weight_squared, &fwd, &rev, arithmetic)? {
            return Ok(cached);
        }
        let (ww, steps) = measure_raw(arithmetic, |a| polynomial::product(weights, weights, a))?;
        self.weight_squared.insert(fwd, (ww.clone(), steps));
        Ok(ww)
    }

    pub(super) fn enclose_trig(
        &mut self,
        bits: u16,
        angles: &[Interval],
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<[Vec<Interval>; 2]> {
        let fwd = (bits, interval_key(angles, false));
        if let Some((trig, steps)) = self.trig.get(&fwd) {
            replay_steps(*steps, arithmetic)?;
            return Ok(trig.clone());
        }
        let rev = (bits, interval_key(angles, true));
        if let Some((trig, steps)) = self.trig.get(&rev) {
            replay_steps(*steps, arithmetic)?;
            return Ok([reverse_intervals(&trig[0]), reverse_intervals(&trig[1])]);
        }
        let (trig, steps) = measure(arithmetic, |a| trigonometric::enclose(angles, a))?;
        self.trig.insert(fwd, (trig.clone(), steps));
        Ok(trig)
    }

    pub(super) fn xy_residual(
        &mut self,
        ctx: ResidualInput<'_>,
        (radius_bits, radius): (u64, &Interval),
        angles: &[Interval],
        trig: &[Vec<Interval>; 2],
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<Interval> {
        let fwd = xy_res_key(ctx.bits, radius_bits, ctx.curve, angles, false);
        let rev = xy_res_key(ctx.bits, radius_bits, ctx.curve, angles, true);
        if let Some((res, steps)) = self
            .xy_residual
            .get(&fwd)
            .or_else(|| self.xy_residual.get(&rev))
            .cloned()
        {
            replay_steps(steps, arithmetic)?;
            return Ok(res);
        }
        let (res, steps) = measure(arithmetic, |a| {
            proof::xy_residual(radius, ctx.stored, trig, ctx.weight, a)
        })?;
        self.xy_residual.insert(fwd, (res.clone(), steps));
        Ok(res)
    }

    pub(super) fn height_residual(
        &mut self,
        ctx: ResidualInput<'_>,
        height: &[Interval],
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<Interval> {
        let key = (
            ctx.bits,
            curve_zw_bits(ctx.curve, false),
            interval_key(height, false),
        );
        if let Some((res, steps)) = self.height_residual.get(&key) {
            replay_steps(*steps, arithmetic)?;
            return Ok(res.clone());
        }
        let (res, steps) = measure(arithmetic, |a| {
            proof::height_residual(height, ctx.stored, ctx.weight, a)
        })?;
        self.height_residual.insert(key, (res.clone(), steps));
        Ok(res)
    }

    pub(super) fn theta_numerator(
        &mut self,
        bits: u16,
        curve: MetricBezier<'_, 3>,
        stored: &Homogeneous,
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<Vec<Interval>> {
        self.cached_derivative((bits, curve), [1, 0], stored, arithmetic)
    }

    pub(super) fn z_numerator(
        &mut self,
        bits: u16,
        curve: MetricBezier<'_, 3>,
        stored: &Homogeneous,
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<Vec<Interval>> {
        self.cached_derivative((bits, curve), [2, 3], stored, arithmetic)
    }

    fn cached_derivative(
        &mut self,
        (bits, curve): (u16, MetricBezier<'_, 3>),
        axes: [usize; 2],
        stored: &Homogeneous,
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<Vec<Interval>> {
        let key = (bits, curve_full_bits(curve));
        if let Some((poles, steps)) = self.curves.get(&key).and_then(|c| c.slot(axes).clone()) {
            replay_steps(steps, arithmetic)?;
            return Ok(poles);
        }
        let (poles, steps) = measure(arithmetic, |a| {
            proof::rational_derivative(&stored[axes[0]], &stored[axes[1]], a)
        })?;
        if let Some(entry) = self.curves.get_mut(&key) {
            *entry.slot_mut(axes) = Some((poles.clone(), steps));
        }
        Ok(poles)
    }
}

impl CurveEntry {
    fn slot(&self, axes: [usize; 2]) -> &Option<(Vec<Interval>, u32)> {
        if axes[0] == 1 {
            &self.theta_num
        } else {
            &self.z_num
        }
    }

    fn slot_mut(&mut self, axes: [usize; 2]) -> &mut Option<(Vec<Interval>, u32)> {
        if axes[0] == 1 {
            &mut self.theta_num
        } else {
            &mut self.z_num
        }
    }
}

fn compute_xy_squared(
    stored: &Homogeneous,
    arithmetic: &mut Arithmetic<'_>,
) -> RawChecked<Vec<Interval>> {
    let xx = polynomial::product(&stored[0], &stored[0], arithmetic)?;
    let yy = polynomial::product(&stored[1], &stored[1], arithmetic)?;
    polynomial::sum(&xx, &yy, arithmetic)
}

fn lookup_reversible_raw<K: Ord>(
    map: &BTreeMap<K, (Vec<Interval>, u32)>,
    fwd: &K,
    rev: &K,
    arithmetic: &mut Arithmetic<'_>,
) -> RawChecked<Option<Vec<Interval>>> {
    if let Some((poles, steps)) = map.get(fwd) {
        replay_steps_raw(*steps, arithmetic)?;
        return Ok(Some(poles.clone()));
    }
    if let Some((poles, steps)) = map.get(rev) {
        replay_steps_raw(*steps, arithmetic)?;
        return Ok(Some(reverse_intervals(poles)));
    }
    Ok(None)
}

fn measure<T>(
    arithmetic: &mut Arithmetic<'_>,
    run: impl FnOnce(&mut Arithmetic<'_>) -> Checked<T>,
) -> Checked<(T, u32)> {
    let start = arithmetic.operations();
    let value = run(arithmetic)?;
    Ok((value, arithmetic.operations() - start))
}

fn measure_raw<T>(
    arithmetic: &mut Arithmetic<'_>,
    run: impl FnOnce(&mut Arithmetic<'_>) -> RawChecked<T>,
) -> RawChecked<(T, u32)> {
    let start = arithmetic.operations();
    let value = run(arithmetic)?;
    Ok((value, arithmetic.operations() - start))
}

fn xy_res_key(
    bits: u16,
    radius_bits: u64,
    curve: MetricBezier<'_, 3>,
    angles: &[Interval],
    rev: bool,
) -> (u16, u64, Vec<u64>, IntervalSeqKey) {
    (
        bits,
        radius_bits,
        curve_xyw_bits(curve, rev),
        interval_key(angles, rev),
    )
}

fn is_unit_cap_chart(query: CylindricalProfileQuery<'_>) -> bool {
    query.interval.level() == 0
        && query.interval.index() == 0
        && query.support_radius.to_bits() == 1.0_f64.to_bits()
        && query.angular_origin == 0.0
}

fn replay_steps(count: u32, arithmetic: &mut Arithmetic<'_>) -> Checked<()> {
    replay_steps_raw(count, arithmetic).map_err(Into::into)
}

fn replay_steps_raw(count: u32, arithmetic: &mut Arithmetic<'_>) -> RawChecked<()> {
    for _ in 0..count {
        arithmetic.certificate_step()?;
    }
    Ok(())
}

fn uv_bits(pcurve: &[[f64; 2]]) -> Vec<[u64; 2]> {
    pcurve.iter().map(|p| p.map(f64::to_bits)).collect()
}

fn reverse_intervals(values: &[Interval]) -> Vec<Interval> {
    values.iter().rev().cloned().collect()
}

fn interval_key(values: &[Interval], reversed: bool) -> IntervalSeqKey {
    if reversed {
        return values
            .iter()
            .rev()
            .map(|v| [v.lower.clone(), v.upper.clone()])
            .collect();
    }
    values
        .iter()
        .map(|v| [v.lower.clone(), v.upper.clone()])
        .collect()
}

fn curve_full_bits(curve: MetricBezier<'_, 3>) -> Vec<u64> {
    let mut out = Vec::with_capacity(2 + curve.poles.len() * 4);
    out.push(curve.poles.len() as u64);
    out.extend(curve.poles.iter().flatten().map(|v| v.to_bits()));
    append_weights(&mut out, curve.weights, false);
    out
}

fn curve_xyw_bits(curve: MetricBezier<'_, 3>, reversed: bool) -> Vec<u64> {
    let mut out = Vec::with_capacity(2 + curve.poles.len() * 3);
    out.push(curve.poles.len() as u64);
    if reversed {
        out.extend(
            curve
                .poles
                .iter()
                .rev()
                .flat_map(|p| [p[0].to_bits(), p[1].to_bits()]),
        );
    } else {
        out.extend(
            curve
                .poles
                .iter()
                .flat_map(|p| [p[0].to_bits(), p[1].to_bits()]),
        );
    }
    append_weights(&mut out, curve.weights, reversed);
    out
}

fn curve_zw_bits(curve: MetricBezier<'_, 3>, reversed: bool) -> Vec<u64> {
    let mut out = Vec::with_capacity(2 + curve.poles.len() * 2);
    out.push(curve.poles.len() as u64);
    if reversed {
        out.extend(curve.poles.iter().rev().map(|p| p[2].to_bits()));
    } else {
        out.extend(curve.poles.iter().map(|p| p[2].to_bits()));
    }
    append_weights(&mut out, curve.weights, reversed);
    out
}

fn weight_bits(curve: MetricBezier<'_, 3>, reversed: bool) -> Vec<u64> {
    let mut out = Vec::with_capacity(2 + curve.poles.len());
    out.push(curve.poles.len() as u64);
    append_weights(&mut out, curve.weights, reversed);
    out
}

fn append_weights(out: &mut Vec<u64>, weights: Option<&[f64]>, reversed: bool) {
    out.push(weights.map_or(u64::MAX, |w| w.len() as u64));
    let Some(weights) = weights else {
        return;
    };
    if reversed {
        out.extend(weights.iter().rev().map(|w| w.to_bits()));
    } else {
        out.extend(weights.iter().map(|w| w.to_bits()));
    }
}
