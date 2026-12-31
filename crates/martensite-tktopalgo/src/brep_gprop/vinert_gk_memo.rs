//! Per-boundary-edge dyadic sample memoization for `BRepGProp_VinertGK` (#730).
//!
//! `GkRun::boundary_integrals` integrates up to 10 scalar volume/moment/inertia
//! components (`VALUE_TYPES`) over the exact same boundary curve `[t_min, t_max]` and
//! inner `[u_min, u_max]` intervals. Memoizing `d12d(t)` per outer `t`, exact 2-point
//! Gauss-Legendre inner U integrals on planar surfaces, all 10 `BRepGPropUFunction`
//! components per `(t, u)`, and `sincos(u)` across `v` samples on revolved quadrics
//! shares curve and surface evaluations while preserving adaptive convergence.
use super::domain::BRepGPropDomain;
use super::face::BRepGPropFace;
use super::ufunction::BRepGPropUFunction;
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkmath::elclib;
use martensite_tkmath::gp::{Line2, Point2, Point3, Vector2};
use martensite_tkmath::math::Function;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// `1 / sqrt(3)` node of the 2-point Gauss-Legendre rule on `[-1, 1]`, exact up to degree 3.
pub(super) const INV_SQRT_3: f64 = 0.577_350_269_189_625_7_f64;

/// `sqrt(3 / 5)` node and `(5/9, 8/9)` weights of the 3-point Gauss-Legendre rule on `[-1, 1]`,
/// exact up to degree 5 (covering degree-4 `(Plane, Line2)` outer T integrands).
const GL3_NODE: f64 = 0.774_596_669_241_483_4_f64;
const GL3_SIDE_WEIGHT: f64 = 5.0_f64 / 9.0_f64;
const GL3_MID_WEIGHT: f64 = 8.0_f64 / 9.0_f64;

#[derive(Default)]
struct BitKeyHasher(u64);

impl Hasher for BitKeyHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut word = 0_u64;
        for &b in bytes {
            word = word.rotate_left(8) ^ u64::from(b);
        }
        self.write_u64(word);
    }

    #[inline]
    fn write_u64(&mut self, value: u64) {
        let seed = self.0.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ value;
        let mixed = (seed ^ (seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        self.0 = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    }
}

type BitMap<V> = HashMap<u64, V, BuildHasherDefault<BitKeyHasher>>;
type PairMap<V> = HashMap<(u64, u64), V, BuildHasherDefault<BitKeyHasher>>;

/// Memoizes outer `d12d(t)`, planar inner U integrals, inner `sincos(u)`, and
/// 10-component `(t, u)` evaluations across the `VALUE_TYPES` passes of one edge.
#[derive(Default)]
pub(super) struct EdgeSampleMemo {
    t_samples: BitMap<(Point2, Vector2)>,
    planar_u_integrals: BitMap<[f64; 10]>,
    tu_values: PairMap<[f64; 10]>,
    u_trig: BitMap<(f64, f64)>,
}

impl EdgeSampleMemo {
    /// Clears cached entries while retaining allocated hash-table capacity for the next edge.
    pub(super) fn clear(&mut self) {
        self.t_samples.clear();
        self.planar_u_integrals.clear();
        self.tu_values.clear();
        self.u_trig.clear();
    }

    pub(super) fn outer_d12d(
        &mut self,
        t_bits: u64,
        eval: impl FnOnce() -> Result<(Point2, Vector2), Failure>,
    ) -> Result<(Point2, Vector2), Failure> {
        if let Some(&entry) = self.t_samples.get(&t_bits) {
            return Ok(entry);
        }
        let sample = eval()?;
        self.t_samples.insert(t_bits, sample);
        Ok(sample)
    }

    /// Exact 2-point Gauss-Legendre inner U integral on a plane (polynomial degree <= 3 in U).
    pub(super) fn planar_u_integral(
        &mut self,
        u_func: &BRepGPropUFunction,
        t_bits: u64,
        slot: usize,
        (u_min, u_max): (f64, f64),
    ) -> Result<f64, Failure> {
        if let Some(integrals) = self.planar_u_integrals.get(&t_bits) {
            return Ok(integrals[slot]);
        }
        let (um, ur) = (0.5 * (u_max + u_min), 0.5 * (u_max - u_min));
        let du = ur * INV_SQRT_3;
        let left = u_func.all_values(um - du, None)?;
        let right = u_func.all_values(um + du, None)?;
        let integrals = std::array::from_fn(|k| ur * (left[k] + right[k]));
        self.planar_u_integrals.insert(t_bits, integrals);
        Ok(integrals[slot])
    }

    fn inner_value(
        &mut self,
        u_func: &BRepGPropUFunction,
        t_bits: u64,
        slot: usize,
        u: f64,
    ) -> Result<f64, Failure> {
        let key = (t_bits, u.to_bits());
        if let Some(values) = self.tu_values.get(&key) {
            return Ok(values[slot]);
        }
        let u_sincos = if u_func.uses_u_sincos() {
            Some(
                *self
                    .u_trig
                    .entry(key.1)
                    .or_insert_with(|| martensite_cmath::sincos(u)),
            )
        } else {
            None
        };
        let values = u_func.all_values(u, u_sincos)?;
        self.tu_values.insert(key, values);
        Ok(values[slot])
    }
}

/// `math::Function` adapter reading/populating `EdgeSampleMemo` for component `slot`.
pub(super) struct MemoizedUFunction<'a> {
    pub(super) u_func: &'a mut BRepGPropUFunction,
    pub(super) memo: &'a mut EdgeSampleMemo,
    pub(super) t_bits: u64,
    pub(super) slot: usize,
}

impl Function for MemoizedUFunction<'_> {
    #[inline]
    fn value(&mut self, x: f64, result: &mut f64) -> bool {
        match self
            .memo
            .inner_value(self.u_func, self.t_bits, self.slot, x)
        {
            Ok(val) => {
                *result = val;
                true
            }
            Err(failure) => {
                self.u_func.store_failure(failure);
                false
            }
        }
    }
}

pub(super) struct PlanarLineInput<'a> {
    pub(super) surface: &'a BRepGPropFace,
    pub(super) location: Point3,
    pub(super) by_point: bool,
    pub(super) coeffs: &'a [f64],
    pub(super) flags: [bool; 10],
    pub(super) u_min: f64,
    pub(super) range: (f64, f64),
    pub(super) min_span: f64,
}

#[inline]
fn outer_coeff(slot: usize, dv: f64, by_point: bool) -> f64 {
    if !by_point {
        return dv;
    }
    match slot {
        0 => dv / 3.0,
        1..=3 => dv * 0.25,
        _ => dv * 0.2,
    }
}

fn active_planar_line(input: &PlanarLineInput<'_>) -> Option<Option<(Line2, f64, f64)>> {
    let (t_min, t_max) = input.range;
    let finite = input.u_min.is_finite() && t_min.is_finite() && t_max.is_finite();
    if !input.surface.is_cached_plane() || !finite {
        return None;
    }
    let line = input.surface.cached_line2d()?;
    if t_max - t_min < input.min_span {
        return Some(None);
    }
    let (p0, p1) = (elclib::value(t_min, &line), elclib::value(t_max, &line));
    if ![p0.x(), p0.y(), p1.x(), p1.y()]
        .into_iter()
        .all(f64::is_finite)
    {
        return None;
    }
    Some(clamp_line_above_u_min(
        line,
        (t_min, t_max),
        (p0.x(), p1.x()),
        input.u_min,
    ))
}

fn clamp_line_above_u_min(
    line: Line2,
    (t_min, t_max): (f64, f64),
    (u0, u1): (f64, f64),
    u_min: f64,
) -> Option<(Line2, f64, f64)> {
    if u0 <= u_min && u1 <= u_min {
        return None;
    }
    if u0 >= u_min && u1 >= u_min {
        return (t_max > t_min).then_some((line, t_min, t_max));
    }
    let du = line.direction().x();
    if du.abs() <= f64::EPSILON {
        return None;
    }
    let t_cross = (t_min + (u_min - u0) / du).clamp(t_min, t_max);
    let (a, b) = if u0 < u_min {
        (t_cross, t_max)
    } else {
        (t_min, t_cross)
    };
    (b > a).then_some((line, a, b))
}

fn planar_u_at_t(
    u_func: &mut BRepGPropUFunction,
    line: &Line2,
    u_min: f64,
    t: f64,
) -> Result<[f64; 10], Failure> {
    let p2d = elclib::value(t, line);
    if p2d.x() <= u_min {
        return Ok([0.0; 10]);
    }
    u_func.set_v_param(p2d.y());
    let (um, ur) = (0.5 * (p2d.x() + u_min), 0.5 * (p2d.x() - u_min));
    let du = ur * INV_SQRT_3;
    let left = u_func.all_values(um - du, None)?;
    let right = u_func.all_values(um + du, None)?;
    Ok(std::array::from_fn(|k| ur * (left[k] + right[k])))
}

fn accumulate_planar_line(
    input: &PlanarLineInput<'_>,
    (line, t0, t1): (&Line2, f64, f64),
    dv: f64,
    values: &mut [f64; 10],
) -> Result<(), Failure> {
    let (tm, tr) = (0.5 * (t1 + t0), 0.5 * (t1 - t0));
    let dt = tr * GL3_NODE;
    let mut u_func =
        BRepGPropUFunction::new(input.surface, input.location, input.by_point, input.coeffs);
    let minus = planar_u_at_t(&mut u_func, line, input.u_min, tm - dt)?;
    let mid = planar_u_at_t(&mut u_func, line, input.u_min, tm)?;
    let plus = planar_u_at_t(&mut u_func, line, input.u_min, tm + dt)?;
    for (k, slot) in values
        .iter_mut()
        .enumerate()
        .filter(|&(k, _)| input.flags[k])
    {
        let coeff = outer_coeff(k, dv, input.by_point);
        if coeff.abs() > precision::angular() {
            let quad = (plus[k] + minus[k]) * GL3_SIDE_WEIGHT + mid[k] * GL3_MID_WEIGHT;
            *slot += (tr * coeff) * quad;
        }
    }
    Ok(())
}

/// Evaluates all requested `VALUE_TYPES` integrals on a `(Plane, Line2)` boundary edge via
/// exact 3-point × 2-point Gauss-Legendre quadrature (degree 5 in `t`, degree 3 in `u`).
pub(super) fn try_planar_line_boundary(
    input: &PlanarLineInput<'_>,
    values: &mut [f64; 10],
) -> Result<bool, Failure> {
    let Some(maybe_line) = active_planar_line(input) else {
        return Ok(false);
    };
    let Some((line, t0, t1)) = maybe_line else {
        return Ok(true);
    };
    let dv = line.direction().y();
    let has_active = (0..10)
        .any(|k| input.flags[k] && outer_coeff(k, dv, input.by_point).abs() > precision::angular());
    if has_active {
        accumulate_planar_line(input, (&line, t0, t1), dv, values)?;
    }
    Ok(true)
}

/// Tightens the `Bnd_Box2d` gap-padded `u_min` on closed planar domains whose edges are all
/// elementary lines or circles, avoiding dummy `-tol` strip cancellation on vertical left edges.
pub(super) fn tight_planar_u_min(
    surface: &mut BRepGPropFace,
    domain: Option<&mut BRepGPropDomain>,
    fallback: f64,
) -> Result<f64, Failure> {
    if !surface.is_cached_plane() {
        return Ok(fallback);
    }
    let Some(domain) = domain else {
        return Ok(fallback);
    };
    scan_domain_u_min(surface, domain, fallback)
}

fn scan_domain_u_min(
    surface: &mut BRepGPropFace,
    domain: &mut BRepGPropDomain,
    fallback: f64,
) -> Result<f64, Failure> {
    let (mut min_u, mut dv_sum) = (f64::INFINITY, 0.0);
    domain.init()?;
    while domain.more() {
        if !surface.load_edge(&domain.value()?)? {
            return Ok(fallback);
        }
        let (t0, t1) = (surface.first_parameter()?, surface.last_parameter()?);
        let Some([u0, _, _, _]) = surface.curve_uv_envelope(&[t0, t1]) else {
            return Ok(fallback);
        };
        dv_sum += surface.value2d(t1)?.y() - surface.value2d(t0)?.y();
        min_u = min_u.min(u0);
        domain.next()?;
    }
    let valid = min_u.is_finite() && dv_sum.abs() <= 1.0e-9 && min_u > fallback;
    Ok(if valid { min_u } else { fallback })
}
