//! 0-ULP bit-exactness and live-mutation tests for `DirectSurfaceEval` (#741).
use super::DirectSurfaceEval;
use crate::adaptor3d::Adaptor3dSurface;
use crate::geom::GeomBSplineSurface;
use crate::geom_adaptor::{GeomAdaptorSurface, GeomAdaptorTransformedSurface};
use martensite_cmath::{cos, sin};
use martensite_tkernel::ncollection::{Array1, Array2};
use martensite_tkernel::standard::Handle;
use martensite_tkmath::gp::{Point3, Transform3, Vector3};

fn sample_rational_bicubic() -> Handle<GeomBSplineSurface> {
    let (poles, weights) = sample_poles_and_weights();
    let (k, m) = (
        Array1::from_shared(&[0.0, 1.0, 2.5, 4.0], 1),
        Array1::from_shared(&[4, 1, 1, 4], 1),
    );
    let surf = GeomBSplineSurface::with_weights(
        &poles,
        &weights,
        (&k, &m),
        (&k, &m),
        (3, 3),
        (false, false),
    )
    .unwrap();
    Handle::new(surf)
}

fn sample_poles_and_weights() -> (Array2<'static, Point3>, Array2<'static, f64>) {
    let mut poles = Array2::with_bounds(1, 6, 1, 6).unwrap();
    let mut weights = Array2::with_bounds(1, 6, 1, 6).unwrap();
    for index in 0..36 {
        let (u, v) = (index / 6 + 1, index % 6 + 1);
        let (fu, fv) = (f64::from(u), f64::from(v));
        poles
            .set_value(u, v, Point3::new(fu, fv, sin(0.7 * fu) * cos(0.5 * fv)))
            .unwrap();
        weights
            .set_value(u, v, 1.0 + 0.05 * f64::from((u + v) % 3))
            .unwrap();
    }
    (poles, weights)
}

fn assert_point_bits_eq(a: Point3, b: Point3) {
    assert_eq!(a.x().to_bits(), b.x().to_bits());
    assert_eq!(a.y().to_bits(), b.y().to_bits());
    assert_eq!(a.z().to_bits(), b.z().to_bits());
}

fn assert_vec_bits_eq(a: Vector3, b: Vector3) {
    assert_eq!(a.x().to_bits(), b.x().to_bits());
    assert_eq!(a.y().to_bits(), b.y().to_bits());
    assert_eq!(a.z().to_bits(), b.z().to_bits());
}

fn check_zero_ulp_at(adaptor: &dyn Adaptor3dSurface, direct: &DirectSurfaceEval, u: f64, v: f64) {
    assert_point_bits_eq(adaptor.eval_d0(u, v).unwrap(), direct.d0(u, v).unwrap());
    let (a1, b1) = (adaptor.eval_d1(u, v).unwrap(), direct.d1(u, v).unwrap());
    assert_point_bits_eq(a1.point, b1.point);
    assert_vec_bits_eq(a1.d1u, b1.d1u);
    assert_vec_bits_eq(a1.d1v, b1.d1v);
    let (a2, b2) = (adaptor.eval_d2(u, v).unwrap(), direct.d2(u, v).unwrap());
    assert_point_bits_eq(a2.point, b2.point);
    for (av, bv) in [
        (a2.d1u, b2.d1u),
        (a2.d1v, b2.d1v),
        (a2.d2u, b2.d2u),
        (a2.d2v, b2.d2v),
        (a2.d2uv, b2.d2uv),
    ] {
        assert_vec_bits_eq(av, bv);
    }
}

#[test]
fn direct_surface_eval_matches_bspline_and_transformed_adaptor_at_zero_ulp() {
    let surface = sample_rational_bicubic();
    let range = ((0.0, 4.0, 0.0, 4.0), (1.0e-7, 1.0e-7));
    let mut trsf = Transform3::default();
    trsf.set_translation(Vector3::new(3.5, -2.25, 1.75));
    let adaptor =
        GeomAdaptorTransformedSurface::with_range(&surface.clone().cast(), range, trsf).unwrap();
    let direct = DirectSurfaceEval::from_adaptor(&adaptor).unwrap();
    assert!(direct.matches_adaptor(&adaptor));
    let probes = [0.0, 5.0e-8, 0.37, 1.0, 1.83, 2.5, 3.41, 4.0 - 5.0e-8, 4.0];
    for u in probes {
        for v in probes {
            check_zero_ulp_at(&adaptor, &direct, u, v);
        }
    }
}

#[test]
fn direct_surface_eval_detects_live_pole_mutation() {
    let surface = sample_rational_bicubic();
    let adaptor = GeomAdaptorSurface::with_surface(&surface.clone().cast()).unwrap();
    let direct = DirectSurfaceEval::from_adaptor(&adaptor).unwrap();
    assert!(direct.matches_adaptor(&adaptor));
    surface
        .get()
        .unwrap()
        .set_pole(3, 3, Point3::new(3.0, 3.0, 5.0))
        .unwrap();
    assert!(!direct.matches_adaptor(&adaptor));
    let refreshed = DirectSurfaceEval::from_adaptor(&adaptor).unwrap();
    assert!(refreshed.matches_adaptor(&adaptor));
    check_zero_ulp_at(&adaptor, &refreshed, 1.7, 2.1);
}
