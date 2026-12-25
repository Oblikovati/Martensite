//! The prism fast path of two planar faces against the general corner region (#698):
//! on the same blend both must give the same faces, the same volume within 1e-6 and a
//! valid solid, so the fast path is a shortcut and not a second algorithm.
use super::solid::combined;
use super::{BallSide, FaceBlend, FaceBlendOptions, prism, region};
use martensite_tkbo::brep_algo_api::{BRepAlgoAPICut, BRepAlgoAPIFuse};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Face, Shape};
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::geom_abs::SurfaceType;
use martensite_tkmath::gp::Point3;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;

fn cuboid(a: [f64; 3], b: [f64; 3]) -> Shape {
    let (p, q) = (Point3::new(a[0], a[1], a[2]), Point3::new(b[0], b[1], b[2]));
    BRepPrimAPIMakeBox::from_points(p, q)
        .unwrap()
        .shape()
        .unwrap()
        .clone()
}

fn volume(s: &Shape) -> f64 {
    let mut p = GProps::new();
    BRepGProp::volume_properties(s, &mut p, false, false, false).unwrap();
    p.mass()
}

fn faces_of(s: &Shape) -> Vec<Face> {
    let mut ex = Explorer::new(s, ShapeEnum::Face, ShapeEnum::Shape).unwrap();
    let mut faces = Vec::new();
    while ex.more() {
        faces.push(topods::face(ex.current()).unwrap());
        ex.next().unwrap();
    }
    faces
}

fn area(f: &Face) -> f64 {
    let mut p = GProps::new();
    BRepGProp::surface_properties(f, &mut p, false, false).unwrap();
    p.mass()
}

/// The largest planar face of `s` through `p` along the axis `axis` (0, 1, 2) of its
/// normal (the booleans can split a plane into several faces).
fn plane_at(s: &Shape, p: Point3, axis: usize) -> Face {
    faces_of(s)
        .into_iter()
        .filter(|f| {
            let a = BRepAdaptorSurface::with_face(f, true).unwrap();
            if a.get_type().unwrap() != SurfaceType::Plane {
                return false;
            }
            let pl = a.plane().unwrap();
            let (d, o) = (pl.axis().direction(), pl.location());
            let n = [d.x(), d.y(), d.z()];
            let on = (p.x() - o.x()) * n[0] + (p.y() - o.y()) * n[1] + (p.z() - o.z()) * n[2];
            n[axis].abs() > 0.5 && on.abs() < 1e-9
        })
        .max_by(|a, b| area(a).total_cmp(&area(b)))
        .unwrap()
}

fn valid(s: &Shape) -> bool {
    BRepCheckAnalyzer::new(s, true, false, false)
        .unwrap()
        .is_valid()
        .unwrap()
}

/// Both regions of the blend of `faces` put into `s`: faces, volume and validity.
fn assert_same_result(s: &Shape, faces: [&Face; 2], radius: f64, side: BallSide) {
    let options = FaceBlendOptions {
        side,
        ..FaceBlendOptions::default()
    };
    let blend = FaceBlend::compute(faces[0], faces[1], radius, options).unwrap();
    let tol = blend.tolerance.max(options.tol3d);
    let fast = prism::constant_section_region(&blend, faces)
        .unwrap()
        .unwrap();
    let bases = [
        BRepTool::surface(faces[0]).unwrap(),
        BRepTool::surface(faces[1]).unwrap(),
    ];
    let general = region::general_region(&blend, &bases, tol).unwrap();
    let (a, b) = (
        combined(s, &fast, side).unwrap(),
        combined(s, &general, side).unwrap(),
    );
    assert_eq!(faces_of(&fast).len(), faces_of(&general).len());
    assert_eq!(faces_of(&a).len(), faces_of(&b).len());
    assert!(
        (volume(&a) - volume(&b)).abs() < 1e-6,
        "{} vs {}",
        volume(&a),
        volume(&b)
    );
    assert!(valid(&a) && valid(&b));
}

#[test]
fn prism_fast_path_matches_the_general_region() {
    // A floor and a wall across a groove, ball outside.
    let joined = BRepAlgoAPIFuse::from_shapes(
        &cuboid([0., 0., -5.], [12., 10., 0.]),
        &cuboid([12., 0., -5.], [15., 10., 10.]),
    )
    .unwrap()
    .shape()
    .to_shape();
    let s = BRepAlgoAPICut::from_shapes(&joined, &cuboid([11.5, 0., -1.], [12., 10., 0.]))
        .unwrap()
        .shape()
        .to_shape();
    let (floor, wall) = (
        plane_at(&s, Point3::new(5., 5., 0.), 2),
        plane_at(&s, Point3::new(12., 5., 5.), 0),
    );
    assert_same_result(&s, [&floor, &wall], 2., BallSide::Outside);
    // A block with a notch on an edge, ball inside.
    let block = BRepAlgoAPICut::from_shapes(
        &cuboid([0., 0., 0.], [12., 10., 12.]),
        &cuboid([11., 0., 11.], [13., 10., 13.]),
    )
    .unwrap()
    .shape()
    .to_shape();
    let (top, side) = (
        plane_at(&block, Point3::new(5., 5., 12.), 2),
        plane_at(&block, Point3::new(12., 5., 5.), 0),
    );
    assert_same_result(&block, [&top, &side], 3., BallSide::Inside);
}
