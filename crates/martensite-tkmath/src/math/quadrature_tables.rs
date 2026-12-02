//! Gauss/Kronrod decimal tables, with computed fallback.
use super::{GaussPointsAndWeights, KronrodPointsAndWeights, Vector};
mod gauss;
mod kronrod;
/// Largest tabulated Gauss order; `gauss_points_max()` is 61.
pub fn gauss_points_max() -> i32 {
    61
}
/// Largest tabulated Kronrod order; `kronrod_points_max()` is 123.
pub fn kronrod_points_max() -> i32 {
    123
}
/// Closed-form table offset `sum_{i=1}^{order-1} ((i + 1) >> 1)` for `order >= 1`.
#[inline]
fn gauss_table_start(order: i32) -> usize {
    if order <= 1 {
        return 0;
    }
    let k: usize = (order - 1) as usize;
    let half: usize = k >> 1;
    half * (half + 1) + if k & 1 == 1 { half + 1 } else { 0 }
}

/// Fills stack buffers with the positive-first half of Gauss nodes and weights
/// (`points[0..half]`, `weights[0..half]`) for `1 <= order <= 61`.
#[inline]
pub(super) fn fill_gauss_half_tables(order: i32, points: &mut [f64; 61], weights: &mut [f64; 61]) {
    let start: usize = gauss_table_start(order);
    let half: usize = ((order + 1) >> 1) as usize;
    for i in 0..half {
        let idx: usize = start + i + 1;
        points[i] = gauss::point(idx);
        weights[i] = gauss::weight(idx);
    }
}

/// Copies positive-first Gauss nodes; `gauss_points(5,&mut points)`.
pub fn gauss_points(order: i32, points: &mut Vector<'_>) {
    let start: usize = gauss_table_start(order);
    let half: i32 = (order + 1) >> 1;
    for i in 1..=half {
        points[i] = gauss::point(start + i as usize);
        if i + half <= order {
            points[i + half] = -points[i];
        }
    }
}
/// Copies Gauss weights; `gauss_weights(5,&mut weights)`.
pub fn gauss_weights(order: i32, weights: &mut Vector<'_>) {
    let start: usize = gauss_table_start(order);
    let half: i32 = (order + 1) >> 1;
    for i in 1..=half {
        weights[i] = gauss::weight(start + i as usize);
        if i + half <= order {
            weights[i + half] = weights[i];
        }
    }
}
/// Returns ordered Gauss nodes with validation; `ordered_gauss_points_and_weights(n,&mut p,&mut w)`.
pub fn ordered_gauss_points_and_weights(
    order: i32,
    points: &mut Vector<'_>,
    weights: &mut Vector<'_>,
) -> bool {
    if order < 1 || points.length() != order || weights.length() != order {
        return false;
    }
    if order > 61 {
        let Ok(computed) = GaussPointsAndWeights::new(order) else {
            return false;
        };
        if !computed.is_done() {
            return false;
        }
        points.initialized(&computed.points()).unwrap();
        weights.initialized(&computed.weights()).unwrap();
        return true;
    }
    let n = order as usize;
    let start: usize = 1 + (n / 2) * n.div_ceil(2);
    copy_table(order, start, points, weights, gauss::point, gauss::weight);
    true
}
/// Returns ordered Kronrod nodes, computing orders above 123; `kronrod_points_and_weights(n,&mut p,&mut w)`.
pub fn kronrod_points_and_weights(
    order: i32,
    points: &mut Vector<'_>,
    weights: &mut Vector<'_>,
) -> bool {
    if order < 3 || order % 2 == 0 || points.length() != order || weights.length() != order {
        return false;
    }
    if order > 123 {
        let Ok(computed) = KronrodPointsAndWeights::new((order - 1) / 2) else {
            return false;
        };
        if !computed.is_done() {
            return false;
        }
        points.initialized(&computed.points()).unwrap();
        weights.initialized(&computed.weights()).unwrap();
        return true;
    }
    let k = (order as usize) / 2;
    let start: usize = k * (k + 1) / 2 - 1;
    copy_table(
        order,
        start,
        points,
        weights,
        kronrod::point,
        kronrod::weight,
    );
    true
}
/// Fills the first-half Kronrod nodes (`kp[..half]`), first-half Kronrod weights
/// (`kw[..half]`), and first-half Gauss weights (`gw[..half / 2]`) directly from the
/// static tables for odd `3 <= order <= 123`, where `half = (order + 1) / 2`.
#[inline]
pub(super) fn fill_kronrod_half_tables(
    order: i32,
    gw: &mut [f64],
    kp: &mut [f64],
    kw: &mut [f64],
) -> bool {
    if !(3..=123).contains(&order) || order % 2 == 0 {
        return false;
    }
    let k = (order as usize) / 2;
    let k_start = k * (k + 1) / 2 - 1;
    for i in 0..k {
        kp[i] = -kronrod::point(k_start + i);
        kw[i] = kronrod::weight(k_start + i);
    }
    kp[k] = kronrod::point(k_start + k);
    kw[k] = kronrod::weight(k_start + k);
    let g_start = 1 + (k / 2) * k.div_ceil(2);
    let g_half = k / 2;
    for (i, slot) in gw.iter_mut().take(g_half).enumerate() {
        *slot = gauss::weight(g_start + i);
    }
    if k % 2 == 1 {
        gw[g_half] = gauss::weight(g_start + g_half);
    }
    true
}

fn copy_table(
    order: i32,
    start: usize,
    points: &mut Vector<'_>,
    weights: &mut Vector<'_>,
    point: fn(usize) -> f64,
    weight: fn(usize) -> f64,
) {
    let n = order as usize;
    let half = n / 2;
    let p = points.values_mut();
    let w = weights.values_mut();
    for i in 0..half {
        let pt = point(start + i);
        let wt = weight(start + i);
        p[i] = -pt;
        p[n - 1 - i] = pt;
        w[i] = wt;
        w[n - 1 - i] = wt;
    }
    if n % 2 == 1 {
        p[half] = point(start + half);
        w[half] = weight(start + half);
    }
}
