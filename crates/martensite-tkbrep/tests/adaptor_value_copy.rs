//! Adaptor value copies retain cache owners while shallow copies request fresh caches.
use martensite_tkbrep::{
    brep::BRepBuilder,
    brep_adaptor::{BRepAdaptorCurve, BRepAdaptorSurface},
    topods::{Edge, Face},
};
use martensite_tkernel::{
    ncollection::{Array1, Array2},
    standard::Handle,
};
use martensite_tkg3d::{
    adaptor3d::{Adaptor3dCurve, Adaptor3dSurface},
    geom::{GeomBezierCurve, GeomBezierSurface, GeomCurve, GeomPlane, GeomSurface},
};
use martensite_tkmath::gp::{Axis3, Point3};

fn curve_source() -> (Handle<GeomBezierCurve>, BRepAdaptorCurve) {
    let points = [Point3::default(), Point3::new(2., 0., 0.)];
    let geometry = Handle::new(GeomBezierCurve::new(&Array1::from_shared(&points, 1)).unwrap());
    geometry.clear_eval_representation();
    let builder = BRepBuilder::default();
    let mut edge = Edge::default();
    builder
        .make_edge_with_curve(&mut edge, &geometry.cast::<dyn GeomCurve>(), 1e-7)
        .unwrap();
    builder.range(&edge, 0., 1., true).unwrap();
    let adaptor = BRepAdaptorCurve::with_edge(&edge).unwrap();
    (geometry, adaptor)
}

fn patch_poles() -> Array2<'static, Point3> {
    let mut poles = Array2::with_bounds(1, 2, 1, 2).unwrap();
    for u in 1..=2 {
        for v in 1..=2 {
            poles
                .set_value(
                    u,
                    v,
                    Point3::new(2. * f64::from(u - 1), 2. * f64::from(v - 1), 0.),
                )
                .unwrap();
        }
    }
    poles
}

fn surface_source() -> (Handle<GeomBezierSurface>, BRepAdaptorSurface) {
    let geometry = Handle::new(GeomBezierSurface::new(&patch_poles()).unwrap());
    geometry.clear_eval_representation();
    let mut face = Face::default();
    BRepBuilder::default()
        .make_face_on_surface(&mut face, &geometry.cast::<dyn GeomSurface>(), 1e-7)
        .unwrap();
    let adaptor = BRepAdaptorSurface::with_face(&face, false).unwrap();
    (geometry, adaptor)
}

#[test]
fn curve_value_copy_retains_warm_values_and_shallow_copy_rebuilds() {
    let (geometry, source) = curve_source();
    let expected = Point3::new(0.5, 0., 0.);
    assert_eq!(source.value(0.25).unwrap(), expected);
    let copied = source.clone();
    geometry.set_pole(1, Point3::new(0., 0., 4.)).unwrap();
    geometry.set_pole(2, Point3::new(2., 0., 4.)).unwrap();
    assert_eq!(copied.value(0.25).unwrap(), expected);
    assert_eq!(source.value(0.25).unwrap(), expected);
    let shallow = source.shallow_copy().unwrap();
    assert_eq!(shallow.value(0.25).unwrap(), Point3::new(0.5, 0., 4.));
    copied.reset();
    assert!(copied.edge().is_null());
    assert!(!source.edge().is_null());
    assert_eq!(source.value(0.25).unwrap(), expected);
}

fn raise_patch(geometry: &GeomBezierSurface) {
    for u in 1..=2 {
        for v in 1..=2 {
            geometry
                .set_pole(
                    u,
                    v,
                    Point3::new(2. * f64::from(u - 1), 2. * f64::from(v - 1), 4.),
                )
                .unwrap();
        }
    }
}

#[test]
fn surface_value_copy_retains_warm_values_and_shallow_copy_rebuilds() {
    let (geometry, source) = surface_source();
    let expected = Point3::new(0.5, 1., 0.);
    assert_eq!(source.value(0.25, 0.5).unwrap(), expected);
    let copied = source.clone();
    raise_patch(&geometry);
    assert_eq!(copied.value(0.25, 0.5).unwrap(), expected);
    assert_eq!(source.value(0.25, 0.5).unwrap(), expected);
    let shallow = source.shallow_copy().unwrap();
    assert_eq!(shallow.value(0.25, 0.5).unwrap(), Point3::new(0.5, 1., 4.));
    assert!(copied.face().is_same(&source.face()));
    let plane: Handle<dyn GeomSurface> = Handle::new(GeomPlane::new(Axis3::default())).cast();
    copied.transformed_surface().surface().load(&plane).unwrap();
    assert_eq!(copied.value(0.25, 0.5).unwrap(), Point3::new(0.25, 0.5, 0.));
    assert_eq!(source.value(0.25, 0.5).unwrap(), expected);
}

#[test]
fn pre_resolved_edge_pcurve_adaptors_match_located_planar_face_without_reprojecting() {
    use martensite_tkbrep::{brep::BRepTool, brep_adaptor::BRepAdaptorCurve2d};
    use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
    use martensite_tkg3d::geom::GeomLine;
    use martensite_tkmath::{
        gp::{Axis1, Direction3, Transform3, Vector3},
        toploc::Location,
    };

    let builder = BRepBuilder::default();
    let plane: Handle<dyn GeomSurface> = Handle::new(GeomPlane::new(Axis3::default())).cast();
    let mut base_face = Face::default();
    builder
        .make_face_on_surface(&mut base_face, &plane, 1e-7)
        .unwrap();
    let mut trsf = Transform3::default();
    trsf.set_translation(Vector3::new(3.0, -4.0, 5.0));
    let located_face = Face::unchecked(base_face.moved(&Location::new(trsf), true).unwrap());

    let line_axis = Axis1::new(
        Point3::new(3.0, -4.0, 5.0),
        Direction3::new(0.6, 0.8, 0.0).unwrap(),
    );
    let line: Handle<dyn GeomCurve> = Handle::new(GeomLine::new(line_axis)).cast();
    let mut edge = Edge::default();
    builder
        .make_edge_with_curve(&mut edge, &line, 1e-7)
        .unwrap();
    builder.range(&edge, 0.0, 10.0, true).unwrap();

    let (surface, surface_loc) = BRepTool::surface_with_location(&located_face).unwrap();
    let found = BRepTool::curve_on_face(&edge, &located_face).unwrap();
    let calls_before = BRepTool::curve_on_plane_call_count();
    let cached_2d =
        BRepAdaptorCurve2d::from_edge_pcurve(&edge, &located_face, found.clone()).unwrap();
    let cached_3d =
        BRepAdaptorCurve::from_edge_pcurve_on_surface(&edge, &found, &surface, &surface_loc)
            .unwrap();
    assert_eq!(BRepTool::curve_on_plane_call_count(), calls_before);

    let direct_2d = BRepAdaptorCurve2d::with_edge_on_face(&edge, &located_face).unwrap();
    let direct_3d = BRepAdaptorCurve::with_edge_on_face(&edge, &located_face).unwrap();
    assert!(
        cached_2d
            .value(4.0)
            .unwrap()
            .distance(direct_2d.value(4.0).unwrap())
            <= 1e-12
    );
    assert!(
        cached_3d
            .value(4.0)
            .unwrap()
            .distance(&direct_3d.value(4.0).unwrap())
            <= 1e-12
    );
}

#[path = "adaptor_value_copy/transformed_grid.rs"]
mod transformed_grid;
