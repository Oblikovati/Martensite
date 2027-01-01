//! Tests of the BRepGProp properties. The check of a retained cut result is in
//! brep_gprop_cut_cylinder_fixture.rs.
mod gprop_builders;
use gprop_builders::{plane_rectangle, quarter_disk, wide_spline_surface};
use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topods::{Compound, Edge, Face, Shape};
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::precision;
use martensite_tkernel::standard::Handle;
use martensite_tkg2d::geom2d::{Geom2dBSplineCurve, Geom2dCurve};
use martensite_tkg3d::geom::{GeomBSplineCurve, GeomCurve, GeomPlane, GeomSurface};
use martensite_tkg3d::geom_adaptor::GeomAdaptorCurve;
use martensite_tkgeombase::gcpnts::AbscissaPoint;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Direction3, Matrix3, Plane3, Point2, Point3};
use martensite_tkmath::toploc::Location;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakePolygon,
    BRepBuilderAPIMakeShape,
};
use martensite_tktopalgo::brep_gprop::{
    BRepGProp, BRepGPropDomain, BRepGPropFace, BRepGPropSinert, BRepGPropVinert, BRepGPropVinertGK,
    VinertGKOptions, VolumeGKFlags,
};
use std::f64::consts::PI;

#[path = "common/floating.rs"]
mod floating;
use floating::within_absolute_error as near;

#[path = "common/property_assertions.rs"]
mod property_assertions;
use property_assertions::expect_properties_near as assert_gprops_near;

// BRepGPropTest.LinearProperties_EdgeLength
#[test]
fn linear_properties_edge_length() {
    let maker =
        BRepBuilderAPIMakeEdge::from_points(Point3::new(0.0, 0.0, 0.0), Point3::new(3.0, 4.0, 0.0))
            .unwrap();
    assert!(maker.is_done());
    let mut props = GProps::new();
    BRepGProp::linear_properties(&maker.edge().unwrap(), &mut props, false, false).unwrap();
    assert!(near(props.mass(), 5.0, precision::confusion()));
}

// BRepGPropTest.AdaptiveNaturalBSplineSurface_ResizesIntervalArrays
#[test]
fn adaptive_natural_bspline_surface_resizes_interval_arrays() {
    let intervals = martensite_tkmath::math::gauss_points_max() + 1;
    let mut f = Face::default();
    BRepBuilder::default()
        .make_face_on_surface(
            &mut f,
            &wide_spline_surface(intervals),
            precision::confusion(),
        )
        .unwrap();
    assert_eq!(f.nb_children(), 0);
    let fixed_face = BRepGPropFace::with_face(&f, false).unwrap();
    assert_eq!(fixed_face.su_int_subs().unwrap(), intervals);
    let fixed = BRepGPropSinert::with_face(&fixed_face, Point3::new(0.0, 0.0, 0.0)).unwrap();
    let mut adaptive_face = BRepGPropFace::with_face(&f, false).unwrap();
    let adaptive =
        BRepGPropSinert::with_face_eps(&mut adaptive_face, Point3::new(0.0, 0.0, 0.0), 1.0e-8)
            .unwrap();
    let n = f64::from(intervals);
    assert!(near(adaptive.mass(), 2.0 * n, 1.0e-10));
    assert!(near(adaptive.centre_of_mass().x(), 0.5 * n, 1.0e-10));
    assert!(near(adaptive.centre_of_mass().y(), 1.0, 1.0e-12));
    assert!(near(adaptive.centre_of_mass().z(), 0.0, 1.0e-12));
    assert_gprops_near(&adaptive, &fixed, 1.0e-9);
}

// BRepGPropTest.AdaptiveTrimmedQuarterDisk_ReusesBoundaryBuffers
#[test]
fn adaptive_trimmed_quarter_disk_reuses_boundary_buffers() {
    let radius = 4.0;
    let origin = Point3::new(0.0, 0.0, 0.0);
    let f = quarter_disk(radius);
    let mut order_face = BRepGPropFace::with_face(&f, false).unwrap();
    let mut domain = BRepGPropDomain::with_face(&f).unwrap();
    let mut orders = Vec::new();
    while domain.more() {
        assert!(order_face.load_edge(&domain.value().unwrap()).unwrap());
        orders.push(order_face.integration_order().unwrap());
        domain.next().unwrap();
    }
    assert_eq!(orders.len(), 3);
    assert!(orders.iter().any(|order| *order != orders[0]));
    let sinert = |eps: Option<f64>| {
        let mut face = BRepGPropFace::with_face(&f, false).unwrap();
        let mut domain = BRepGPropDomain::with_face(&f).unwrap();
        match eps {
            None => BRepGPropSinert::with_domain(&mut face, &mut domain, origin).unwrap(),
            Some(eps) => {
                BRepGPropSinert::with_domain_eps(&mut face, &mut domain, origin, eps).unwrap()
            }
        }
    };
    let fixed = sinert(None);
    let mut adaptive = sinert(Some(1.0e-8));
    assert!(adaptive.get_epsilon() >= 0.0 && adaptive.get_epsilon() <= 1.0e-8);
    assert!(near(adaptive.mass(), PI * radius * radius / 4.0, 1.0e-10));
    let expected = 4.0 * radius / (3.0 * PI);
    assert!(near(adaptive.centre_of_mass().x(), expected, 1.0e-7));
    assert!(near(adaptive.centre_of_mass().y(), expected, 1.0e-7));
    assert!(near(adaptive.centre_of_mass().z(), 0.0, 1.0e-12));
    assert_gprops_near(&adaptive, &fixed, 5.0e-5);
    let mut fallback = sinert(Some(1.0e-2));
    floating::expect_double_eq(fallback.get_epsilon(), 1.0e-2);
    assert_gprops_near(&fallback, &fixed, 5.0e-5);
}

fn assert_symmetric_matrix(matrix: Matrix3, [ixx, iyy, izz, ixy, ixz, iyz]: [f64; 6], tol: f64) {
    let entries = [
        ((1, 1), ixx),
        ((2, 2), iyy),
        ((3, 3), izz),
        ((1, 2), ixy),
        ((1, 3), ixz),
        ((2, 3), iyz),
    ];
    for ((row, col), expected) in entries {
        let actual = matrix.value(row, col).unwrap();
        assert!(
            near(actual, expected, tol),
            "({row},{col}): {actual} vs {expected}"
        );
    }
}

fn build_plane_vinert(face: &Face, reference: Plane3, eps: Option<f64>) -> BRepGPropVinert {
    let mut tool = BRepGPropFace::with_face(face, false).unwrap();
    let mut domain = BRepGPropDomain::with_face(face).unwrap();
    let loc = Point3::new(0.0, 0.0, 0.0);
    match eps {
        None => BRepGPropVinert::with_domain_plane(&mut tool, &mut domain, reference, loc).unwrap(),
        Some(e) => {
            BRepGPropVinert::with_domain_plane_eps(&mut tool, &mut domain, reference, loc, e)
                .unwrap()
        }
    }
}

// BRepGPropTest.AdaptivePlaneLimitedInertia
#[test]
fn adaptive_plane_limited_inertia() {
    let normal = Direction3::new(0.0, 0.0, 1.0).unwrap();
    let f = plane_rectangle(
        Plane3::new(Point3::new(0.0, 0.0, 2.0), normal).unwrap(),
        (0.0, 3.0, 0.0, 4.0),
    );
    let reference = Plane3::new(Point3::new(0.0, 0.0, 0.0), normal).unwrap();
    let (fixed, adaptive) = (
        build_plane_vinert(&f, reference, None),
        build_plane_vinert(&f, reference, Some(1.0e-8)),
    );
    assert_plane_prism_24(&adaptive);
    assert_gprops_near(&adaptive, &fixed, 1.0e-10);
}

fn assert_plane_prism_24(props: &GProps) {
    assert!(near(props.mass(), 24.0, 1.0e-10));
    assert!(props.centre_of_mass().distance(&Point3::new(1.5, 2.0, 1.0)) <= 1.0e-10);
    let origin = [160.0, 104.0, 200.0, -72.0, -36.0, -48.0];
    assert_symmetric_matrix(props.inertia, origin, 1.0e-10);
    assert_symmetric_matrix(
        props.matrix_of_inertia(),
        [40.0, 26.0, 50.0, 0.0, 0.0, 0.0],
        1.0e-10,
    );
}

// BRepGPropTest.NaturalInfinitePlane_UsesInfiniteArithmetic
#[test]
fn natural_infinite_plane_uses_infinite_arithmetic() {
    let plane = Plane3::new(
        Point3::new(0.0, 0.0, 0.0),
        Direction3::new(0.0, 0.0, 1.0).unwrap(),
    )
    .unwrap();
    let surface: Handle<dyn GeomSurface> = Handle::new(GeomPlane::from_pln(plane)).cast();
    let mut f = Face::default();
    BRepBuilder::default()
        .make_face_on_surface(&mut f, &surface, precision::confusion())
        .unwrap();
    let tool = BRepGPropFace::with_face(&f, false).unwrap();
    let props = BRepGPropSinert::with_face(&tool, Point3::new(0.0, 0.0, 0.0)).unwrap();
    assert!(precision::is_positive_infinite(props.mass()));
}

// BSplineLengthConsistencyAbscissaVsLinearProperties
#[test]
fn occ8797_bspline_length_consistency() {
    let points = [
        (0.0, 0.0),
        (1.0, 1.0),
        (2.0, 1.0),
        (3.0, 0.0),
        (4.0, 1.0),
        (5.0, 1.0),
        (6.0, 0.0),
    ];
    let mut poles = Array1::with_bounds(0, 6).unwrap();
    for (i, (x, y)) in points.into_iter().enumerate() {
        poles[i as i32] = Point3::new(x, y, 0.0);
    }
    let mut knots = Array1::with_bounds(0, 2).unwrap();
    let mut mults = Array1::with_bounds(0, 2).unwrap();
    for (i, (knot, mult)) in [(0.0, 4), (0.5, 3), (1.0, 4)].into_iter().enumerate() {
        knots[i as i32] = knot;
        mults[i as i32] = mult;
    }
    let spline = GeomBSplineCurve::new(&poles, &knots, &mults, 3, false).unwrap();
    assert_eq!((spline.nb_poles(), spline.nb_knots()), (7, 3));
    let curve: Handle<dyn GeomCurve> = Handle::new(spline).cast();
    assert!(!curve.is_null());
    let length_abscissa =
        AbscissaPoint::length(&GeomAdaptorCurve::with_curve(&curve).unwrap()).unwrap();
    assert!(length_abscissa > 0.0);
    let e = BRepBuilderAPIMakeEdge::from_curve(&curve)
        .unwrap()
        .edge()
        .unwrap();
    let mut props = GProps::new();
    BRepGProp::linear_properties(&e, &mut props, false, false).unwrap();
    assert!(props.mass() > 0.0);
    assert!(near(length_abscissa, props.mass(), props.mass() * 1e-3));
}

// BRepGPropTest.LinearProperties_DegenerateEdgeWithBSplinePCurveNoCrash
#[test]
fn linear_properties_degenerate_edge_with_bspline_pcurve_no_crash() {
    let plane = Plane3::new(
        Point3::new(0.0, 0.0, 0.0),
        Direction3::new(0.0, 0.0, 1.0).unwrap(),
    )
    .unwrap();
    let surface: Handle<dyn GeomSurface> = Handle::new(GeomPlane::from_pln(plane)).cast();
    let mut poles = Array1::with_bounds(1, 4).unwrap();
    for (i, (u, v)) in [(0.0, 0.0), (0.1, 0.05), (0.2, -0.05), (0.3, 0.0)]
        .into_iter()
        .enumerate()
    {
        poles[i as i32 + 1] = Point2::new(u, v);
    }
    let mut knots = Array1::with_bounds(1, 2).unwrap();
    knots[2] = 1.0;
    let mut mults = Array1::with_bounds(1, 2).unwrap();
    mults.init(4);
    let pcurve = Geom2dBSplineCurve::new(&poles, &knots, &mults, 3, false).unwrap();
    let (first, last) = (pcurve.first_parameter(), pcurve.last_parameter());
    let pcurve: Handle<dyn Geom2dCurve> = Handle::new(pcurve).cast();
    let b = BRepBuilder::default();
    let mut e = Edge::default();
    b.make_edge(&mut e).unwrap();
    b.update_edge_pcurve(
        &e,
        &pcurve,
        &surface,
        &Location::default(),
        precision::confusion(),
        None,
    )
    .unwrap();
    b.range_on_surface(&e, &surface, &Location::default(), first, last)
        .unwrap();
    b.degenerated(&e, true).unwrap();
    let mut props = GProps::new();
    BRepGProp::linear_properties(&e, &mut props, false, false).unwrap();
    assert!(props.mass().is_finite());
    assert!(props.mass() >= 0.0);
}

fn gk_plane_domain_props(face: &Face, plane: Plane3, location: Point3) -> GProps {
    let mut tool = BRepGPropFace::with_face(face, false).unwrap();
    let mut domain = BRepGPropDomain::with_face(face).unwrap();
    let options = VinertGKOptions {
        tolerance: 1.0e-9,
        cg_flag: true,
        i_flag: true,
    };
    let mut gk = BRepGPropVinertGK::new();
    gk.set_location(location);
    assert!(
        gk.perform_domain_plane(&mut tool, &mut domain, plane, options)
            .unwrap()
            >= 0.0
    );
    *gk
}

fn located_vinert(location: Point3) -> BRepGPropVinert {
    let mut vinert = BRepGPropVinert::new();
    vinert.set_location(location);
    vinert
}

fn vinert_plane_routes(face: &Face, plane: Plane3, location: Point3) -> [GProps; 4] {
    let gk = gk_plane_domain_props(face, plane, location);
    let mut tool = BRepGPropFace::with_face(face, false).unwrap();
    let mut domain = BRepGPropDomain::with_face(face).unwrap();
    let (mut by_dom, mut by_nat, mut by_eps) = (
        located_vinert(location),
        located_vinert(location),
        located_vinert(location),
    );
    by_dom
        .perform_domain_plane(&mut tool, &mut domain, plane)
        .unwrap();
    by_nat.perform_plane(&tool, plane).unwrap();
    let mut domain_eps = BRepGPropDomain::with_face(face).unwrap();
    by_eps
        .perform_domain_plane_eps(&mut tool, &mut domain_eps, plane, 1.0e-9)
        .unwrap();
    [gk, *by_dom, *by_nat, *by_eps]
}

fn assert_unit_top_prism(props: &GProps, h: f64) {
    let height = 3.0 - h;
    assert!(near(props.mass(), height, 1.0e-10));
    let expected_cm = Point3::new(0.5, 0.5, 0.5 * (3.0 + h));
    assert!(props.centre_of_mass().distance(&expected_cm) <= 1.0e-10);
    let i_lat = height * (1.0 + height * height) / 12.0;
    assert_symmetric_matrix(
        props.matrix_of_inertia(),
        [i_lat, i_lat, height / 6.0, 0.0, 0.0, 0.0],
        1.0e-10,
    );
}

fn horizontal_face(z: f64, bounds: (f64, f64, f64, f64)) -> Face {
    let z_dir = Direction3::new(0.0, 0.0, 1.0).unwrap();
    plane_rectangle(
        Plane3::new(Point3::new(0.0, 0.0, z), z_dir).unwrap(),
        bounds,
    )
}

#[test]
fn top_face_to_shifted_planes_matches_closed_form_across_integrators_732() {
    let z_dir = Direction3::new(0.0, 0.0, 1.0).unwrap();
    let top = horizontal_face(3.0, (0.0, 1.0, 0.0, 1.0));
    let locations = [Point3::new(0.0, 0.0, 0.0), Point3::new(2.0, -3.0, 5.0)];
    for h in [0.0, 1.0, 2.0, -1.0] {
        let plane = Plane3::new(Point3::new(0.0, 0.0, h), z_dir).unwrap();
        for loc in locations {
            for props in vinert_plane_routes(&top, plane, loc) {
                assert_unit_top_prism(&props, h);
            }
        }
    }
}

#[test]
fn tilted_off_origin_plane_and_reversed_normal_are_invariant_732() {
    let face = horizontal_face(5.0, (1.0, 3.0, -1.0, 2.0));
    let (origin, loc) = (Point3::new(1.0, -2.0, -1.0), Point3::new(2.0, -3.0, 5.0));
    let fwd = Plane3::new(origin, Direction3::new(0.6, 0.0, 0.8).unwrap()).unwrap();
    let rev = Plane3::new(origin, Direction3::new(-0.6, 0.0, -0.8).unwrap()).unwrap();
    let (fwd_routes, rev_routes) = (
        vinert_plane_routes(&face, fwd, loc),
        vinert_plane_routes(&face, rev, loc),
    );
    let expected_cm = Point3::new(277.0 / 675.0, 0.5, 637.0 / 225.0);
    for (a, b) in fwd_routes.iter().zip(&rev_routes) {
        assert!(near(a.mass(), 25.92, 1.0e-10));
        assert!(a.centre_of_mass().distance(&expected_cm) <= 1.0e-10);
        assert_gprops_near(a, &fwd_routes[0], 1.0e-9);
        assert_gprops_near(b, a, 1.0e-10);
    }
}

#[test]
fn tilted_plane_through_face_centroid_retains_dipole_moment_731_732() {
    let face = horizontal_face(5.0, (-1.0, 1.0, -1.0, 2.0));
    let normal = Direction3::new(0.6, 0.0, 0.8).unwrap();
    let dipole_plane = Plane3::new(Point3::new(0.0, 0.5, 5.0), normal).unwrap();
    let anchor = GProps {
        dim: 3.0,
        ..GProps::default()
    };
    let expected_cm = Point3::new(0.2624, 0.0, -0.0768);
    for mut props in vinert_plane_routes(&face, dipole_plane, Point3::new(0.0, -3.0, 5.0)) {
        assert!(props.mass().abs() <= 1.0e-14);
        let (sx, sy, sz) = props.static_moments();
        assert!(near(sx, 0.7872, 1.0e-10) && near(sy, 0.0, 1.0e-11) && near(sz, -0.2304, 1.0e-10));
        props.add(&anchor, 1.0).unwrap();
        assert!(props.centre_of_mass().distance(&expected_cm) <= 1.0e-10);
    }
}

fn quad_face(corners: [Point3; 4]) -> Shape {
    let wire = BRepBuilderAPIMakePolygon::from_four_points(
        corners[0], corners[1], corners[2], corners[3], true,
    )
    .unwrap()
    .wire()
    .unwrap();
    BRepBuilderAPIMakeFace::from_wire(&wire, true)
        .unwrap()
        .face()
        .unwrap()
        .into_shape()
}

fn add_axis_box(shape: &mut Shape, [x0, y0, z0]: [f64; 3], [x1, y1, z1]: [f64; 3]) {
    let p = Point3::new;
    let quads = [
        [p(x0, y0, z0), p(x0, y1, z0), p(x1, y1, z0), p(x1, y0, z0)],
        [p(x1, y0, z0), p(x1, y1, z0), p(x1, y1, z1), p(x1, y0, z1)],
        [p(x0, y0, z1), p(x1, y0, z1), p(x1, y1, z1), p(x0, y1, z1)],
        [p(x0, y0, z0), p(x1, y0, z0), p(x1, y0, z1), p(x0, y0, z1)],
        [p(x0, y1, z0), p(x0, y1, z1), p(x1, y1, z1), p(x1, y1, z0)],
        [p(x0, y0, z0), p(x0, y0, z1), p(x0, y1, z1), p(x0, y1, z0)],
    ];
    for corners in quads {
        BRepBuilder::default()
            .add(shape, &quad_face(corners))
            .unwrap();
    }
}

fn build_boxes_compound(boxes: &[([f64; 3], [f64; 3])]) -> Shape {
    let mut compound = Compound::default();
    BRepBuilder::default().make_compound(&mut compound);
    let mut shape = compound.into_shape();
    for &(min, max) in boxes {
        add_axis_box(&mut shape, min, max);
    }
    shape
}

fn check_volume_engines(shape: &Shape, expected_mass: f64, expected_cm: Point3) {
    let (mut gauss, mut gauss_eps, mut gk) = (GProps::new(), GProps::new(), GProps::new());
    BRepGProp::volume_properties_eps(shape, &mut gauss, 1.0, false, false).unwrap();
    BRepGProp::volume_properties_eps(shape, &mut gauss_eps, 1.0e-7, false, false).unwrap();
    let flags = VolumeGKFlags {
        cg_flag: true,
        i_flag: true,
        ..VolumeGKFlags::default()
    };
    assert!(BRepGProp::volume_properties_gk(shape, &mut gk, 1.0e-7, false, flags).unwrap() >= 0.0);
    for props in [&gauss, &gauss_eps, &gk] {
        assert!(near(props.mass(), expected_mass, 1.0e-9));
        assert!(props.centre_of_mass().distance(&expected_cm) <= 1.0e-9);
        assert_gprops_near(props, &gk, 1.0e-8);
    }
}

#[test]
fn shifted_boxes_grid_centre_of_mass_is_exact_across_gauss_and_gk_731() {
    let mut boxes = vec![
        ([10.0, -5.0, 3.0], [11.0, -4.0, 4.0]),
        ([12.0, -5.0, 3.0], [13.0, -4.0, 4.0]),
        ([10.0, -3.0, 3.0], [11.0, -2.0, 4.0]),
        ([12.0, -3.0, 3.0], [13.0, -2.0, 4.0]),
    ];
    let grid_2x2 = build_boxes_compound(&boxes);
    check_volume_engines(&grid_2x2, 4.0, Point3::new(11.5, -3.5, 3.5));

    boxes.push(([15.0, 1.0, -2.0], [17.0, 2.0, -1.0]));
    let asymmetric = build_boxes_compound(&boxes);
    check_volume_engines(&asymmetric, 6.0, Point3::new(13.0, -11.0 / 6.0, 11.0 / 6.0));
}
