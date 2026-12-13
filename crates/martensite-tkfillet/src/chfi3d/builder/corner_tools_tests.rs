//! Unit tests for `recale_certified` periodic seam recaling (Oblikovati #4349).
use super::*;
use martensite_tkg3d::geom::GeomCylindricalSurface;
use martensite_tkmath::gp::{Axis3, Point3};
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeFace;
use std::f64::consts::TAU;

fn unit_cylinder_adaptor() -> BRepAdaptorSurface {
    let cyl: Handle<dyn GeomSurface> =
        Handle::new(GeomCylindricalSurface::new(Axis3::default(), 1.0).unwrap()).into_upcast();
    let face = BRepBuilderAPIMakeFace::from_surface_bounds(&cyl, (0.0, TAU, -1.0, 1.0), 1e-7)
        .unwrap()
        .face()
        .unwrap()
        .clone();
    BRepAdaptorSurface::with_face(&face, true).unwrap()
}

#[test]
fn recale_certified_shifts_seam_crossing_pair_and_preserves_wide_opposite_arc() {
    let bs = unit_cylinder_adaptor();

    // Seam-crossing arc around u = 0 (+X): midpoint is at (+1, 0, 0).
    let (mut p1, mut p2) = (Point2::new(0.05, 0.0), Point2::new(TAU - 0.05, 0.0));
    recale_certified(&bs, &mut p1, &mut p2, Point3::new(1.0, 0.0, 0.0)).unwrap();
    assert!((p1.x() - 0.05).abs() < 1e-12);
    assert!((p2.x() + 0.05).abs() < 1e-12);

    // Wide non-seam-crossing arc around u = pi (-X): midpoint is at (-1, 0, 0).
    let (mut q1, mut q2) = (Point2::new(0.2, 0.0), Point2::new(TAU - 0.2, 0.0));
    recale_certified(&bs, &mut q1, &mut q2, Point3::new(-1.0, 0.0, 0.0)).unwrap();
    assert!((q1.x() - 0.2).abs() < 1e-12);
    assert!((q2.x() - (TAU - 0.2)).abs() < 1e-12);
}
