//! Evaluation-bounded regression tests for explicit `volume_properties_gk` on tapered cones (#722).
use martensite_cmath::{powi, tan};
use martensite_tkbrep::topods::Shape;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Axis2, Direction3, Plane3, Point3};
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeCone;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
use martensite_tktopalgo::brep_gprop::{BRepGProp, VolumeGKFlags, VolumeGKLimits};
use std::f64::consts::PI;

struct TaperedConeOracle {
    mass: f64,
    centre: Point3,
    i_transverse: f64,
    i_axial: f64,
}

fn tapered_cone_722() -> (Shape, Plane3, TaperedConeOracle) {
    let origin = Point3::new(-1.3, 0.7, 0.2);
    let axes = Axis2::new(origin, Direction3::new(0.0, 1.0, 0.0).unwrap()).unwrap();
    let (r1, h) = (0.5, 2.0);
    let r2 = r1 + h * tan(5.0_f64.to_radians());
    let cone = BRepPrimAPIMakeCone::with_axes(axes, r1, r2, h)
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let plane = Plane3::new(
        Point3::new(0.0, 0.0, 0.0),
        Direction3::new(0.0, 0.0, 1.0).unwrap(),
    )
    .unwrap();
    (cone, plane, closed_form_oracle(origin, r1, r2, h))
}

fn closed_form_oracle(origin: Point3, r1: f64, r2: f64, h: f64) -> TaperedConeOracle {
    let r_sum = r1 * r1 + r1 * r2 + r2 * r2;
    let mass = (PI * h / 3.0) * r_sum;
    let s_bar = (h / 4.0) * (r1 * r1 + 2.0 * r1 * r2 + 3.0 * r2 * r2) / r_sum;
    let r4_sum =
        powi(r1, 4) + powi(r1, 3) * r2 + r1 * r1 * r2 * r2 + r1 * powi(r2, 3) + powi(r2, 4);
    let i_axial = (PI * h / 10.0) * r4_sum;
    let base_second = (PI * powi(h, 3) / 30.0) * (r1 * r1 + 3.0 * r1 * r2 + 6.0 * r2 * r2);
    let i_transverse = 0.5 * i_axial + base_second - mass * s_bar * s_bar;
    TaperedConeOracle {
        mass,
        centre: Point3::new(origin.x(), origin.y() + s_bar, origin.z()),
        i_transverse,
        i_axial,
    }
}

fn assert_cone_oracle(props: &GProps, oracle: &TaperedConeOracle, check_inertia: bool) {
    assert!(
        (props.mass() - oracle.mass).abs() < 1.0e-10,
        "mass {} vs closed form {}",
        props.mass(),
        oracle.mass
    );
    assert!(
        props.centre_of_mass().distance(&oracle.centre) < 1.0e-10,
        "centre {:?} vs closed form {:?}",
        props.centre_of_mass(),
        oracle.centre
    );
    if !check_inertia {
        return;
    }
    assert_cone_inertia(props, oracle);
}

fn assert_cone_inertia(props: &GProps, oracle: &TaperedConeOracle) {
    let m = props.matrix_of_inertia();
    let expected = [
        [oracle.i_transverse, 0.0, 0.0],
        [0.0, oracle.i_axial, 0.0],
        [0.0, 0.0, oracle.i_transverse],
    ];
    for (row_idx, row) in expected.iter().enumerate() {
        for (col_idx, &target) in row.iter().enumerate() {
            let actual = m.value((row_idx + 1) as i32, (col_idx + 1) as i32).unwrap();
            assert!(
                (actual - target).abs() < 1.0e-10,
                "I[{}, {}] = {actual}, expected {target}",
                row_idx + 1,
                col_idx + 1
            );
        }
    }
}

#[test]
fn explicit_gk_and_plane_tapered_cone_converge_within_evaluation_budget() {
    let (cone, plane, oracle) = tapered_cone_722();
    let budget = VolumeGKLimits {
        max_outer_iterations: 16,
        max_inner_iterations: 16,
        max_t_evaluations: Some(128),
    };
    for (cg_flag, i_flag) in [(true, false), (false, true), (true, true)] {
        let flags = VolumeGKFlags {
            cg_flag,
            i_flag,
            ..VolumeGKFlags::default()
        };
        let mut by_point = GProps::new();
        let err = BRepGProp::volume_properties_gk_bounded(
            &cone,
            &mut by_point,
            1.0e-5,
            false,
            flags,
            budget,
        )
        .unwrap();
        assert!(
            (0.0..=1.0e-5).contains(&err),
            "by-point status {err} for {flags:?}"
        );
        assert_cone_oracle(&by_point, &oracle, i_flag);

        let mut by_plane = GProps::new();
        let plane_err = BRepGProp::volume_properties_gk_plane_bounded(
            &cone,
            &mut by_plane,
            plane,
            1.0e-5,
            false,
            flags,
            budget,
        )
        .unwrap();
        assert!(
            (0.0..=1.0e-5).contains(&plane_err),
            "by-plane status {plane_err} for {flags:?}"
        );
        assert_cone_oracle(&by_plane, &oracle, i_flag);
    }
}

#[test]
fn explicit_gk_matches_default_route_and_reports_honest_error() {
    let (cone, plane, oracle) = tapered_cone_722();
    let mut default_props = GProps::new();
    BRepGProp::volume_properties(&cone, &mut default_props, false, false, false).unwrap();
    assert_cone_oracle(&default_props, &oracle, true);

    let flags = VolumeGKFlags {
        cg_flag: true,
        i_flag: true,
        ..VolumeGKFlags::default()
    };
    let mut gk_props = GProps::new();
    let gk_err =
        BRepGProp::volume_properties_gk(&cone, &mut gk_props, 1.0e-5, false, flags).unwrap();
    assert!((0.0..=1.0e-5).contains(&gk_err), "gk_err = {gk_err}");
    assert_eq!(gk_props, default_props);

    let mut plane_props = GProps::new();
    let plane_err =
        BRepGProp::volume_properties_gk_plane(&cone, &mut plane_props, plane, 1.0e-5, false, flags)
            .unwrap();
    assert!(
        (0.0..=1.0e-5).contains(&plane_err),
        "plane_err = {plane_err}"
    );
    assert_cone_oracle(&plane_props, &oracle, true);
}
