//! Unrolled 0-ULP Horner evaluation for non-rational bicubic B-spline patches (#741).
use super::{Point3, SurfaceD2, Vector3, point, vector};

const ZERO_ROWS_12: [[f64; 12]; 4] = [[0.0; 12]; 4];

#[inline]
fn rows_4x12(coeffs: &[f64]) -> &[[f64; 12]; 4] {
    let (chunks, _) = coeffs.as_chunks::<12>();
    chunks.first_chunk::<4>().unwrap_or(&ZERO_ROWS_12)
}

#[inline]
fn split_4x3(t: &[f64; 12]) -> [[f64; 3]; 4] {
    [
        [t[0], t[1], t[2]],
        [t[3], t[4], t[5]],
        [t[6], t[7], t[8]],
        [t[9], t[10], t[11]],
    ]
}

#[inline]
fn horner_d0<const D: usize>(u: f64, rows: &[[f64; D]; 4]) -> [f64; D] {
    let mut val = rows[3];
    for row in [&rows[2], &rows[1], &rows[0]] {
        for i in 0..D {
            val[i] = val[i] * u + row[i];
        }
    }
    val
}

#[inline]
fn horner_d1<const D: usize>(u: f64, rows: &[[f64; D]; 4]) -> ([f64; D], [f64; D]) {
    let mut val = rows[3];
    let mut d1 = [0.0; D];
    for row in [&rows[2], &rows[1], &rows[0]] {
        for i in 0..D {
            let prev = val[i];
            d1[i] = d1[i] * u + prev;
            val[i] = prev * u + row[i];
        }
    }
    (val, d1)
}

#[inline]
fn horner_d2<const D: usize>(u: f64, rows: &[[f64; D]; 4]) -> ([f64; D], [f64; D], [f64; D]) {
    let mut val = rows[3];
    let mut d1 = [0.0; D];
    let mut d2 = [0.0; D];
    for row in [&rows[2], &rows[1], &rows[0]] {
        for i in 0..D {
            let (slope, prev) = (d1[i], val[i]);
            d2[i] = d2[i] * u + slope * 2.0;
            d1[i] = slope * u + prev;
            val[i] = prev * u + row[i];
        }
    }
    (val, d1, d2)
}

#[inline]
pub(super) fn d0_bicubic(coeffs: &[f64], local_u: f64, local_v: f64) -> Point3 {
    let t = horner_d0::<12>(local_v, rows_4x12(coeffs));
    let p = horner_d0::<3>(local_u, &split_4x3(&t));
    point(&p)
}

#[inline]
pub(super) fn d1_bicubic(coeffs: &[f64], local_u: f64, local_v: f64) -> (Point3, Vector3, Vector3) {
    let (t0, t1) = horner_d1::<12>(local_v, rows_4x12(coeffs));
    let (p, du) = horner_d1::<3>(local_u, &split_4x3(&t0));
    let dv = horner_d0::<3>(local_u, &split_4x3(&t1));
    (point(&p), vector(&du), vector(&dv))
}

#[inline]
pub(super) fn d2_bicubic(coeffs: &[f64], local_u: f64, local_v: f64) -> SurfaceD2 {
    let (t0, t1, t2) = horner_d2::<12>(local_v, rows_4x12(coeffs));
    let (p, vu, vuu) = horner_d2::<3>(local_u, &split_4x3(&t0));
    let (vv, vuv) = horner_d1::<3>(local_u, &split_4x3(&t1));
    let vvv = horner_d0::<3>(local_u, &split_4x3(&t2));
    SurfaceD2 {
        p: point(&p),
        vu: vector(&vu),
        vv: vector(&vv),
        vuu: vector(&vuu),
        vvv: vector(&vvv),
        vuv: vector(&vuv),
    }
}
