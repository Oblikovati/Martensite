//! Per-boundary-edge dyadic sample memoization for `BRepGProp_VinertGK` (#730).
//!
//! `GkRun::boundary_integrals` integrates up to 10 scalar volume/moment/inertia
//! components (`VALUE_TYPES`) over the exact same boundary curve `[t_min, t_max]` and
//! inner `[u_min, u_max]` intervals. Memoizing `d12d(t)` per outer `t`, exact 2-point
//! Gauss-Legendre inner U integrals on planar surfaces, all 10 `BRepGPropUFunction`
//! components per `(t, u)`, and `sincos(u)` across `v` samples on revolved quadrics
//! shares curve and surface evaluations while preserving adaptive convergence.
use super::ufunction::BRepGPropUFunction;
use martensite_tkernel::standard::Failure;
use martensite_tkmath::gp::{Point2, Vector2};
use martensite_tkmath::math::Function;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// `1 / sqrt(3)` node of the 2-point Gauss-Legendre rule on `[-1, 1]`, exact up to degree 3.
pub(super) const INV_SQRT_3: f64 = 0.577_350_269_189_625_7_f64;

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
