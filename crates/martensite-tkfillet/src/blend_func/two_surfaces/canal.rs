//! 3D rolling-ball section geometry:
//! - Constant-radius rolling ball: great-circle plane normal `unit(u1 x u2)` oriented to
//!   match the reference guide normal, with exact analytical 1st and 2nd derivatives.
//! - Evolutive-radius rolling ball (canal surface / sphere envelope): characteristic circle
//!   `(M, rho, n_char, u1_char, u2_char)` and its exact analytical 1st derivatives.
use super::super::linalg::point_from;
use crate::chfi3d::CANAL_ENVELOPE_DECLINE;
use martensite_tkernel::standard::Failure;
use martensite_tkgeomalgo::geom_fill::{CircleD0, CircleD1};
use martensite_tkmath::gp::{Point3, Vector3};

/// A vector with its 1st and 2nd derivatives along the guide parameter.
#[derive(Clone, Copy, Debug)]
pub(super) struct VectorJet2 {
    pub v: Vector3,
    pub dv: Vector3,
    pub d2v: Vector3,
}

/// Below this magnitude `u1 x u2` or `C'(t)` is treated as degenerate.
const CROSS_EPS: f64 = 1.0e-12;

/// Upper bound on `|R'/|C'||`: at `|s| >= 1` no real sphere envelope exists.
const ENVELOPE_LIMIT: f64 = 1.0 - 1.0e-12;

/// Normalizes `fallback` (or `np_ref` when `fallback` is tiny) and aligns it with `np_ref`.
fn oriented_fallback(fallback: Vector3, np_ref: Vector3) -> Vector3 {
    let dir = if fallback.magnitude() >= CROSS_EPS {
        fallback
    } else {
        np_ref
    };
    let mag = dir.magnitude();
    let mut unit = if mag >= CROSS_EPS { dir / mag } else { np_ref };
    if unit.dot(np_ref) < 0.0 {
        unit.reverse();
    }
    unit
}

/// Constant-radius rolling-ball section normal `s * (u1 x u2) / |u1 x u2|`, oriented so
/// its dot product with `np_ref` is non-negative (falling back to `fallback` when collinear).
pub(super) fn oriented_const_normal_d0(
    u1: Vector3,
    u2: Vector3,
    np_ref: Vector3,
    fallback: Vector3,
) -> Vector3 {
    let w = u1.crossed(u2);
    let mag = w.magnitude();
    if mag < CROSS_EPS {
        return oriented_fallback(fallback, np_ref);
    }
    let sign = if w.dot(np_ref) >= 0.0 { 1.0 } else { -1.0 };
    (sign / mag) * w
}

/// Constant-radius rolling-ball section normal and its 1st derivative along the guide.
pub(super) fn oriented_const_normal_d1(
    u1: Vector3,
    du1: Vector3,
    u2: Vector3,
    du2: Vector3,
    np_ref: Vector3,
    fallback: Vector3,
) -> (Vector3, Vector3) {
    let w = u1.crossed(u2);
    let mag = w.magnitude();
    if mag < CROSS_EPS {
        return (oriented_fallback(fallback, np_ref), Vector3::default());
    }
    let sign = if w.dot(np_ref) >= 0.0 { 1.0 } else { -1.0 };
    let inv = 1.0 / mag;
    let inv3 = inv * inv * inv;
    let dw = du1.crossed(u2) + u1.crossed(du2);
    let a = w.dot(dw);
    let n = (sign * inv) * w;
    let mut dn = Vector3::default();
    dn.set_linear_form(sign * inv, dw, -sign * inv3 * a, w);
    (n, dn)
}

/// Constant-radius rolling-ball section normal and its 1st and 2nd derivatives along the guide.
pub(super) fn oriented_const_normal_d2(
    u1: VectorJet2,
    u2: VectorJet2,
    np_ref: Vector3,
    fallback: Vector3,
) -> (Vector3, Vector3, Vector3) {
    let w = u1.v.crossed(u2.v);
    let mag = w.magnitude();
    if mag < CROSS_EPS {
        return (
            oriented_fallback(fallback, np_ref),
            Vector3::default(),
            Vector3::default(),
        );
    }
    let sign = if w.dot(np_ref) >= 0.0 { 1.0 } else { -1.0 };
    let dw = u1.dv.crossed(u2.v) + u1.v.crossed(u2.dv);
    let d2w = u1.d2v.crossed(u2.v) + 2.0 * u1.dv.crossed(u2.dv) + u1.v.crossed(u2.d2v);
    unit_vector_d2(w, dw, d2w, sign / mag)
}

/// Evaluates `(n, n', n'')` for `n = sign * w / |w|` given `signed_inv = sign / |w|`.
fn unit_vector_d2(
    w: Vector3,
    dw: Vector3,
    d2w: Vector3,
    signed_inv: f64,
) -> (Vector3, Vector3, Vector3) {
    let inv2 = signed_inv * signed_inv;
    let signed_inv3 = signed_inv * inv2;
    let a = w.dot(dw);
    let b = dw.square_magnitude() + w.dot(d2w);
    let n = signed_inv * w;
    let mut dn = Vector3::default();
    dn.set_linear_form(signed_inv, dw, -signed_inv3 * a, w);
    let mut d2n = Vector3::default();
    d2n.set_linear_form_three(
        [
            signed_inv,
            -2.0 * signed_inv3 * a,
            signed_inv3 * (3.0 * inv2 * a * a - b),
        ],
        [d2w, dw, w],
    );
    (n, dn, d2n)
}

/// Inputs for the 0th-order characteristic circle of a rolling-ball canal surface.
#[derive(Clone, Copy, Debug)]
pub(super) struct CanalInputsD0 {
    pub pts1: Point3,
    pub pts2: Point3,
    pub center: Point3,
    pub d_center: Vector3,
    pub u1_ball: Vector3,
    pub u2_ball: Vector3,
    /// Non-negative sphere radius `|R|`.
    pub r: f64,
    /// Derivative of `|R|` along the guide (`sign(R) * R'`).
    pub dr: f64,
    /// Reference plane normal oriented for `choix`.
    pub np_ref: Vector3,
}

/// Inputs for the 1st-order characteristic circle of a rolling-ball canal surface.
#[derive(Clone, Copy, Debug)]
pub(super) struct CanalInputsD1 {
    pub d0: CanalInputsD0,
    pub d2_center: Vector3,
    pub du1_ball: Vector3,
    pub du2_ball: Vector3,
    /// Second derivative of `|R|` along the guide (`sign(R) * R''`).
    pub d2r: f64,
    pub tang1: Vector3,
    pub tang2: Vector3,
}

/// Shared kinematic quantities of the sphere envelope characteristic circle.
struct CanalKinematics {
    v: f64,
    t: Vector3,
    s: f64,
    c: f64,
    orient: f64,
    circle: CircleD0,
}

/// Validates ball-center speed `|C'|` and envelope ratio `s = R'/|C'|`, returning `(v, T, s)`.
fn validate_canal_speed(d_center: Vector3, dr: f64) -> Result<(f64, Vector3, f64), Failure> {
    let v = d_center.magnitude();
    if v < CROSS_EPS {
        return Err(Failure::with_message(
            CANAL_ENVELOPE_DECLINE,
            &format!("CanalCircle: zero ball center speed |C'| = {v}; expected |C'| > {CROSS_EPS}"),
        ));
    }
    let t = d_center / v;
    let s = dr / v;
    if s.abs() >= ENVELOPE_LIMIT {
        return Err(Failure::with_message(
            CANAL_ENVELOPE_DECLINE,
            &format!(
                "CanalCircle: |R'/|C'|| = {} >= {ENVELOPE_LIMIT} (envelope singular/supersonic); expected |R'/|C'|| < 1",
                s.abs()
            ),
        ));
    }
    Ok((v, t, s))
}

/// Orientation sign (`+1` or `-1`) aligning characteristic plane normal `T` with `np_ref`.
fn canal_orientation(t: Vector3, u1_char: Vector3, u2_char: Vector3, np_ref: Vector3) -> f64 {
    let dot_ref = t.dot(np_ref);
    if dot_ref.abs() >= CROSS_EPS {
        return if dot_ref >= 0.0 { 1.0 } else { -1.0 };
    }
    if u1_char.crossed(u2_char).dot(t) >= 0.0 {
        1.0
    } else {
        -1.0
    }
}

fn canal_kinematics(inp: &CanalInputsD0) -> Result<CanalKinematics, Failure> {
    let (v, t, s) = validate_canal_speed(inp.d_center, inp.dr)?;
    let c = (1.0 - s * s).sqrt();
    let m = point_from(inp.center.xyz() - (inp.r * s) * *t.xyz());
    let u1_char = (inp.u1_ball + s * t) / c;
    let u2_char = (inp.u2_ball + s * t) / c;
    let orient = canal_orientation(t, u1_char, u2_char, inp.np_ref);
    let circle = CircleD0 {
        ns1: u1_char,
        ns2: u2_char,
        nplan: orient * t,
        pts1: inp.pts1,
        pts2: inp.pts2,
        rayon: inp.r * c,
        center: m,
    };
    Ok(CanalKinematics {
        v,
        t,
        s,
        c,
        orient,
        circle,
    })
}

/// Computes the 0th-order characteristic circle of the sphere envelope `(C(t), R(t))`.
pub(super) fn canal_circle_d0(inp: &CanalInputsD0) -> Result<CircleD0, Failure> {
    Ok(canal_kinematics(inp)?.circle)
}

/// Derivative of the characteristic circle center `M = C - R * s * T`.
fn canal_center_d1(d0: &CanalInputsD0, k: &CanalKinematics, dt: Vector3, ds: f64) -> Vector3 {
    let mut dm = Vector3::default();
    dm.set_linear_form_three(
        [1.0, -(d0.dr * k.s + d0.r * ds), -(d0.r * k.s)],
        [d0.d_center, k.t, dt],
    );
    dm
}

/// Computes the characteristic circle and its exact 1st derivatives along the guide.
pub(super) fn canal_circle_d1(inp: &CanalInputsD1) -> Result<CircleD1, Failure> {
    let k = canal_kinematics(&inp.d0)?;
    let (r, dr, d2r) = (inp.d0.r, inp.d0.dr, inp.d2r);
    let dv = k.t.dot(inp.d2_center);
    let dt = (inp.d2_center - dv * k.t) / k.v;
    let ds = (d2r * k.v - dr * dv) / (k.v * k.v);
    let dc = -k.s * ds / k.c;
    let dm = canal_center_d1(&inp.d0, &k, dt, ds);
    let du1_char = (inp.du1_ball + ds * k.t + k.s * dt - dc * k.circle.ns1) / k.c;
    let du2_char = (inp.du2_ball + ds * k.t + k.s * dt - dc * k.circle.ns2) / k.c;
    Ok(CircleD1 {
        circle: k.circle,
        dn1w: du1_char,
        dn2w: du2_char,
        dnplan: k.orient * dt,
        tang1: inp.tang1,
        tang2: inp.tang2,
        d_rayon: dr * k.c + r * dc,
        d_center: dm,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn const_normal_derivatives_match_finite_differences() {
        let u1 = |t: f64| {
            Vector3::new(martensite_cmath::cos(t), martensite_cmath::sin(t), 0.2 * t)
                .normalized()
                .unwrap()
        };
        let u2 = |t: f64| {
            Vector3::new(
                -0.3 * t,
                martensite_cmath::cos(0.7 * t),
                martensite_cmath::sin(0.7 * t),
            )
            .normalized()
            .unwrap()
        };
        let t0 = 0.4;
        let h = 1.0e-5;
        let np_ref = Vector3::new(0.0, 0.0, 1.0);
        let du1 = (u1(t0 + h) - u1(t0 - h)) / (2.0 * h);
        let d2u1 = (u1(t0 + h) - 2.0 * u1(t0) + u1(t0 - h)) / (h * h);
        let du2 = (u2(t0 + h) - u2(t0 - h)) / (2.0 * h);
        let d2u2 = (u2(t0 + h) - 2.0 * u2(t0) + u2(t0 - h)) / (h * h);
        let (n, dn, d2n) = oriented_const_normal_d2(
            VectorJet2 {
                v: u1(t0),
                dv: du1,
                d2v: d2u1,
            },
            VectorJet2 {
                v: u2(t0),
                dv: du2,
                d2v: d2u2,
            },
            np_ref,
            np_ref,
        );
        let np = oriented_const_normal_d0(u1(t0 + h), u2(t0 + h), np_ref, np_ref);
        let nm = oriented_const_normal_d0(u1(t0 - h), u2(t0 - h), np_ref, np_ref);
        let dn_fd = (np - nm) / (2.0 * h);
        let d2n_fd = (np - 2.0 * n + nm) / (h * h);
        assert!((dn - dn_fd).magnitude() < 1e-7);
        assert!((d2n - d2n_fd).magnitude() < 1e-5);
    }

    #[test]
    fn canal_circle_matches_spherical_octant_closed_form() {
        // Spherical octant rolling ball: C(t) = (t/sqrt(2), t/sqrt(2), t), R(t) = t/sqrt(2).
        let inv_sqrt2 = 1.0 / 2.0_f64.sqrt();
        let t = 4.0;
        let r = t * inv_sqrt2;
        let dr = inv_sqrt2;
        let center = Point3::new(t * inv_sqrt2, t * inv_sqrt2, t);
        let d_center = Vector3::new(inv_sqrt2, inv_sqrt2, 1.0);
        let pts1 = Point3::new(0.0, t * inv_sqrt2, t);
        let pts2 = Point3::new(t * inv_sqrt2, 0.0, t);
        let inp = CanalInputsD0 {
            pts1,
            pts2,
            center,
            d_center,
            u1_ball: Vector3::new(-1.0, 0.0, 0.0),
            u2_ball: Vector3::new(0.0, -1.0, 0.0),
            r,
            dr,
            np_ref: Vector3::new(0.0, 0.0, 1.0),
        };
        let c = canal_circle_d0(&inp).unwrap();
        let expected_rho = 6.0_f64.sqrt() / 4.0 * t;
        assert!((c.rayon - expected_rho).abs() < 1e-12);
        assert!((c.ns1.dot(c.ns2) - (-1.0 / 3.0)).abs() < 1e-12);
        assert!((Vector3::between(c.center, pts1).magnitude() - c.rayon).abs() < 1e-12);
        assert!((Vector3::between(c.center, pts2).magnitude() - c.rayon).abs() < 1e-12);
        assert!(Vector3::between(c.center, pts1).dot(c.nplan).abs() < 1e-12);
        assert!(Vector3::between(c.center, pts2).dot(c.nplan).abs() < 1e-12);
    }

    #[test]
    fn canal_circle_d1_matches_finite_differences_on_curved_envelope() {
        // Curved ball center trajectory C(t) with non-constant R'(t) and R''(t).
        let center_fn = |t: f64| Point3::new(t + 0.1 * t * t, 0.2 * t * t, 0.05 * t * t * t);
        let dcenter_fn = |t: f64| Vector3::new(1.0 + 0.2 * t, 0.4 * t, 0.15 * t * t);
        let d2center_fn = |t: f64| Vector3::new(0.2, 0.4, 0.3 * t);
        let r_fn = |t: f64| 1.2 + 0.25 * t + 0.08 * t * t;
        let dr_fn = |t: f64| 0.25 + 0.16 * t;
        let d2r_fn = |_t: f64| 0.16;

        // Build two envelope contact points satisfying u_ball . T = -s at any t.
        let eval_d0 = |t: f64| {
            let dc = dcenter_fn(t);
            let v = dc.magnitude();
            let tv = dc / v;
            let s = dr_fn(t) / v;
            let c = (1.0 - s * s).sqrt();
            let e1 = Vector3::new(0.0, 0.0, 1.0);
            let a1 = (e1 - e1.dot(tv) * tv).normalized().unwrap();
            let a2 = tv.crossed(a1);
            let u1_ball = -s * tv + c * a1;
            let u2_ball = -s * tv + c * a2;
            let r = r_fn(t);
            let ctr = center_fn(t);
            let pts1 = point_from(ctr.xyz() + r * *u1_ball.xyz());
            let pts2 = point_from(ctr.xyz() + r * *u2_ball.xyz());
            (
                CanalInputsD0 {
                    pts1,
                    pts2,
                    center: ctr,
                    d_center: dc,
                    u1_ball,
                    u2_ball,
                    r,
                    dr: dr_fn(t),
                    np_ref: Vector3::new(1.0, 0.0, 0.0),
                },
                u1_ball,
                u2_ball,
                pts1,
                pts2,
            )
        };

        let t0 = 0.6;
        let h = 1.0e-5;
        let (d0, _, _, _, _) = eval_d0(t0);
        let (d0_p, u1_p, u2_p, p1_p, p2_p) = eval_d0(t0 + h);
        let (d0_m, u1_m, u2_m, p1_m, p2_m) = eval_d0(t0 - h);
        let d1_inp = CanalInputsD1 {
            d0,
            d2_center: d2center_fn(t0),
            du1_ball: (u1_p - u1_m) / (2.0 * h),
            du2_ball: (u2_p - u2_m) / (2.0 * h),
            d2r: d2r_fn(t0),
            tang1: Vector3::between(p1_m, p1_p) / (2.0 * h),
            tang2: Vector3::between(p2_m, p2_p) / (2.0 * h),
        };
        let c1 = canal_circle_d1(&d1_inp).unwrap();
        let cp = canal_circle_d0(&d0_p).unwrap();
        let cm = canal_circle_d0(&d0_m).unwrap();

        let dm_fd = Vector3::between(cm.center, cp.center) / (2.0 * h);
        let drho_fd = (cp.rayon - cm.rayon) / (2.0 * h);
        let dn_fd = (cp.nplan - cm.nplan) / (2.0 * h);
        let du1_fd = (cp.ns1 - cm.ns1) / (2.0 * h);
        let du2_fd = (cp.ns2 - cm.ns2) / (2.0 * h);

        assert!((c1.d_center - dm_fd).magnitude() < 1e-7);
        assert!((c1.d_rayon - drho_fd).abs() < 1e-7);
        assert!((c1.dnplan - dn_fd).magnitude() < 1e-7);
        assert!((c1.dn1w - du1_fd).magnitude() < 1e-7);
        assert!((c1.dn2w - du2_fd).magnitude() < 1e-7);
    }

    #[test]
    fn canal_circle_rejects_singular_and_zero_speed_envelope() {
        let supersonic = CanalInputsD0 {
            pts1: Point3::default(),
            pts2: Point3::default(),
            center: Point3::default(),
            d_center: Vector3::new(0.0, 0.0, 1.0),
            u1_ball: Vector3::new(1.0, 0.0, 0.0),
            u2_ball: Vector3::new(0.0, 1.0, 0.0),
            r: 1.0,
            dr: 1.0,
            np_ref: Vector3::new(0.0, 0.0, 1.0),
        };
        let err = canal_circle_d0(&supersonic).unwrap_err();
        assert_eq!(err.exception_type(), CANAL_ENVELOPE_DECLINE);

        let zero_speed = CanalInputsD0 {
            d_center: Vector3::default(),
            dr: 0.0,
            ..supersonic
        };
        let err = canal_circle_d0(&zero_speed).unwrap_err();
        assert_eq!(err.exception_type(), CANAL_ENVELOPE_DECLINE);
    }
}
