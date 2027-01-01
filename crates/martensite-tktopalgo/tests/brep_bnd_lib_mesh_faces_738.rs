//! Regression and benchmark tests for `BRepBndLib::add` and `add_close` on planar
//! triangle shapes (#738).
use martensite_cmath::{cos, sin};
use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Compound, Edge, Face, Shape, Vertex};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::precision;
use martensite_tkernel::standard::Handle;
use martensite_tkg3d::geom::{GeomCurve, GeomLine};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkmath::bnd::BoundingBox3;
use martensite_tkmath::gp::{Axis1, Direction3, Point3, Transform3, Vector3};
use martensite_tkmath::poly::{Triangle, Triangulation};
use martensite_tkmath::toploc::Location;
use martensite_tktopalgo::brep_bnd_lib::BRepBndLib;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeShape, BRepBuilderAPIMakeShapeOnMesh,
};
use std::time::Instant;

fn make_grid_triangulation(cells: i32) -> Triangulation {
    let row = cells + 1;
    let mesh = Triangulation::with_sizes(row * row, 2 * cells * cells, false, false).unwrap();
    fill_grid_nodes(&mesh, cells, row);
    fill_grid_triangles(&mesh, cells, row);
    mesh
}

fn fill_grid_nodes(mesh: &Triangulation, cells: i32, row: i32) {
    for idx in 0..(row * row) {
        let (i, j) = (idx / row, idx % row);
        let x = 10.0 * f64::from(i) / f64::from(cells);
        let y = 10.0 * f64::from(j) / f64::from(cells);
        let z = 0.3 * sin(x * 0.6) * cos(y * 0.6);
        mesh.set_node(idx + 1, Point3::new(x, y, z)).unwrap();
    }
}

fn fill_grid_triangles(mesh: &Triangulation, cells: i32, row: i32) {
    let mut at = 0;
    for cell in 0..(cells * cells) {
        let (i, j) = (cell / cells, cell % cells);
        set_cell_pair(mesh, row, (i, j), &mut at);
    }
}

fn set_cell_pair(mesh: &Triangulation, row: i32, (i, j): (i32, i32), at: &mut i32) {
    let node = |r: i32, c: i32| r * row + c + 1;
    let [a, b, c, d] = [
        node(i, j),
        node(i + 1, j),
        node(i + 1, j + 1),
        node(i, j + 1),
    ];
    *at += 1;
    mesh.set_triangle(*at, Triangle::new(a, b, c)).unwrap();
    *at += 1;
    mesh.set_triangle(*at, Triangle::new(a, c, d)).unwrap();
}

fn expected_mesh_bounds(mesh: &Triangulation, gap: f64) -> [f64; 6] {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for idx in 1..=mesh.nb_nodes() {
        extend_extremes(&mut lo, &mut hi, mesh.node(idx).unwrap());
    }
    [
        lo[0] - gap,
        lo[1] - gap,
        lo[2] - gap,
        hi[0] + gap,
        hi[1] + gap,
        hi[2] + gap,
    ]
}

fn extend_extremes(lo: &mut [f64; 3], hi: &mut [f64; 3], p: Point3) {
    for (axis, coord) in [p.x(), p.y(), p.z()].into_iter().enumerate() {
        lo[axis] = lo[axis].min(coord);
        hi[axis] = hi[axis].max(coord);
    }
}

fn build_shape_on_mesh(mesh: &Handle<Triangulation>) -> Shape {
    let mut maker = BRepBuilderAPIMakeShapeOnMesh::new(mesh);
    maker.build(&ProgressRange::default()).unwrap();
    maker.shape().unwrap().clone()
}

fn make_free_line_edge(start: Point3, dir: Direction3, length: f64) -> Edge {
    let builder = BRepBuilder::default();
    let curve: Handle<dyn GeomCurve> = Handle::new(GeomLine::from_point(start, dir)).cast();
    let mut edge = Edge::default();
    builder
        .make_edge_with_curve(&mut edge, &curve, precision::confusion())
        .unwrap();
    attach_line_vertices(&builder, &mut edge, start, dir, length);
    builder.range(&edge, 0.0, length, false).unwrap();
    edge
}

fn attach_line_vertices(
    builder: &BRepBuilder,
    edge: &mut Edge,
    start: Point3,
    dir: Direction3,
    length: f64,
) {
    let end = Point3::new(
        start.x() + dir.x() * length,
        start.y() + dir.y() * length,
        start.z() + dir.z() * length,
    );
    add_oriented_vertex(builder, edge, start, Orientation::Forward);
    add_oriented_vertex(builder, edge, end, Orientation::Reversed);
}

fn add_oriented_vertex(builder: &BRepBuilder, edge: &mut Edge, point: Point3, ori: Orientation) {
    let mut vertex = Vertex::default();
    builder
        .make_vertex_at(&mut vertex, point, precision::confusion())
        .unwrap();
    builder.add(edge, &vertex.oriented(ori)).unwrap();
}

fn assert_bounds_near(got: [f64; 6], want: [f64; 6]) {
    for (g, w) in got.into_iter().zip(want) {
        assert!((g - w).abs() <= 1.0e-12, "{g} != {w}");
    }
}

#[test]
fn planar_triangle_grid_bounds_match_analytic_extremes_and_free_subshapes_738() {
    let mesh = Handle::new(make_grid_triangulation(12));
    let shape = build_shape_on_mesh(&mesh);
    let expected = expected_mesh_bounds(mesh.get().unwrap(), precision::confusion());
    let (mut without_tri, mut with_tri) = (BoundingBox3::default(), BoundingBox3::default());
    BRepBndLib::add(&shape, &mut without_tri, false).unwrap();
    BRepBndLib::add(&shape, &mut with_tri, true).unwrap();
    assert_eq!(without_tri.get().unwrap(), with_tri.get().unwrap());
    assert_bounds_near(without_tri.get().unwrap(), expected);
    assert_mixed_compound_bounds_738(&shape);
    assert_located_grid_bounds_738(&shape);
    assert_internal_vertex_face_738(&shape);
}

#[test]
fn planar_triangle_grid_add_close_and_preseeded_gap_preservation_738() {
    let mesh = Handle::new(make_grid_triangulation(12));
    let shape = build_shape_on_mesh(&mesh);
    assert_add_close_grid_and_free_vertex_738(&shape, mesh.get().unwrap());
    assert_preseeded_gap_preserved_738(&shape, mesh.get().unwrap());
}

fn assert_add_close_grid_and_free_vertex_738(shape: &Shape, mesh: &Triangulation) {
    let mut close_bounds = BoundingBox3::default();
    BRepBndLib::add_close(shape, &mut close_bounds).unwrap();
    assert_eq!(close_bounds.gap(), 0.0);
    assert_bounds_near(close_bounds.get().unwrap(), expected_mesh_bounds(mesh, 0.0));
    let mixed = compound_with_free_edge_and_vertex(shape);
    let mut close_mixed = BoundingBox3::default();
    BRepBndLib::add_close(&mixed, &mut close_mixed).unwrap();
    assert_eq!(close_mixed.gap(), 0.0);
    assert_bounds_near(
        close_mixed.get().unwrap(),
        [-4.0, -3.0, -2.0, 25.0, 30.0, 15.0],
    );
}

fn assert_preseeded_gap_preserved_738(shape: &Shape, mesh: &Triangulation) {
    let mut preseeded = BoundingBox3::default();
    preseeded.add_point(Point3::new(1.0, 1.0, 0.0));
    preseeded.set_gap(0.75);
    BRepBndLib::add(shape, &mut preseeded, false).unwrap();
    assert_eq!(preseeded.gap(), 0.75);
    assert_bounds_near(preseeded.get().unwrap(), expected_mesh_bounds(mesh, 0.75));
    let mut preseeded_close = BoundingBox3::default();
    preseeded_close.add_point(Point3::new(-10.0, 2.0, 0.0));
    preseeded_close.set_gap(0.5);
    BRepBndLib::add_close(shape, &mut preseeded_close).unwrap();
    let mut expected_close = expected_mesh_bounds(mesh, 0.5);
    expected_close[0] = -10.5;
    assert_eq!(preseeded_close.gap(), 0.5);
    assert_bounds_near(preseeded_close.get().unwrap(), expected_close);
}

fn compound_with_free_edge_and_vertex(shape: &Shape) -> Shape {
    let builder = BRepBuilder::default();
    let mut mixed = Compound::default();
    builder.make_compound(&mut mixed);
    builder.add(&mut mixed, shape).unwrap();
    let dir = Direction3::new(1.0, 0.0, 0.0).unwrap();
    let edge = make_free_line_edge(Point3::new(-4.0, -3.0, -2.0), dir, 2.0);
    let mut free_vertex = Vertex::default();
    builder
        .make_vertex_at(&mut free_vertex, Point3::new(25.0, 30.0, 15.0), 0.25)
        .unwrap();
    builder.add(&mut mixed, &edge).unwrap();
    builder.add(&mut mixed, &free_vertex).unwrap();
    mixed.into_shape()
}

fn assert_mixed_compound_bounds_738(shape: &Shape) {
    let mixed = compound_with_free_edge_and_vertex(shape);
    let mut bounds = BoundingBox3::default();
    BRepBndLib::add(&mixed, &mut bounds, false).unwrap();
    assert_bounds_near(
        bounds.get().unwrap(),
        [-4.25, -3.25, -2.25, 25.25, 30.25, 15.25],
    );
}

fn assert_located_grid_bounds_738(shape: &Shape) {
    let mut trsf = Transform3::default();
    let axis = Axis1::new(
        Point3::new(1.0, -2.0, 3.0),
        Direction3::new(0.0, 0.0, 1.0).unwrap(),
    );
    trsf.set_rotation(axis, 0.45).unwrap();
    trsf.set_translation_part(Vector3::new(5.0, -7.0, 2.0));
    let located = shape.located(&Location::new(trsf), false).unwrap();
    let mut loc_box = BoundingBox3::default();
    BRepBndLib::add(&located, &mut loc_box, false).unwrap();
    assert!(!loc_box.is_void());
    assert_scaled_grid_bounds_738(shape);
}

fn assert_scaled_grid_bounds_738(shape: &Shape) {
    use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve;
    use martensite_tkgeombase::bnd_lib::Add3dCurve;
    let mut scaled_trsf = Transform3::default();
    scaled_trsf.set_scale(Point3::default(), 0.001).unwrap();
    let scaled = shape.moved(&Location::new(scaled_trsf), false).unwrap();
    let mut expected_close = BoundingBox3::default();
    for edge_shape in Explorer::new(&scaled, ShapeEnum::Edge, ShapeEnum::Shape).unwrap() {
        let adaptor = BRepAdaptorCurve::with_edge(&topods::edge(&edge_shape).unwrap()).unwrap();
        Add3dCurve::add(&adaptor, 0.0, &mut expected_close).unwrap();
    }
    let mut close_box = BoundingBox3::default();
    BRepBndLib::add_close(&scaled, &mut close_box).unwrap();
    assert_eq!(close_box.get().unwrap(), expected_close.get().unwrap());
}

fn assert_internal_vertex_face_738(shape: &Shape) {
    let builder = BRepBuilder::default();
    let first_face = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape)
        .unwrap()
        .current()
        .clone();
    let mut face_with_vertex = copy_face_with_wires(&builder, &first_face);
    let mut inner_v = Vertex::default();
    builder
        .make_vertex_at(&mut inner_v, Point3::new(0.0, 0.0, 99.0), 0.5)
        .unwrap();
    builder
        .add(
            &mut face_with_vertex,
            &inner_v.oriented(Orientation::Internal),
        )
        .unwrap();
    let mut inner_box = BoundingBox3::default();
    BRepBndLib::add(&face_with_vertex, &mut inner_box, false).unwrap();
    assert!((inner_box.get().unwrap()[5] - 99.5).abs() <= 1.0e-12);
}

fn copy_face_with_wires(builder: &BRepBuilder, first_face: &Shape) -> Face {
    let copied_shape = first_face.empty_copied().unwrap();
    let mut face_with_vertex = topods::face(&copied_shape).unwrap();
    for wire in Explorer::new(first_face, ShapeEnum::Wire, ShapeEnum::Shape).unwrap() {
        builder.add(&mut face_with_vertex, &wire).unwrap();
    }
    face_with_vertex
}

#[test]
#[ignore = "release benchmark for issue #738 (20k, 200k, 1M planar triangles)"]
fn brep_bnd_lib_plane_triangles_738_benchmark() {
    println!("triangles | make shape s | bounds min s | bounds med s | us/tri | limits");
    for cells in [100, 316, 707] {
        let triangles = f64::from(2 * cells * cells);
        let mesh = Handle::new(make_grid_triangulation(cells));
        let make_start = Instant::now();
        let shape = build_shape_on_mesh(&mesh);
        let made = make_start.elapsed().as_secs_f64();
        let (min_s, med_s, limits) = measure_add_bounds(&shape);
        println!(
            "{triangles:9.0} | {made:12.4} | {min_s:12.4} | {med_s:12.4} | {:6.3} | {:?}",
            med_s * 1e6 / triangles,
            limits
        );
    }
}

fn measure_add_bounds(shape: &Shape) -> (f64, f64, [f64; 6]) {
    let mut samples = [0.0_f64; 5];
    let mut limits = [0.0_f64; 6];
    for sample in &mut samples {
        let start = Instant::now();
        let mut bounds = BoundingBox3::default();
        BRepBndLib::add(shape, &mut bounds, false).unwrap();
        *sample = start.elapsed().as_secs_f64();
        limits = bounds.get().unwrap();
    }
    samples.sort_by(f64::total_cmp);
    (samples[0], samples[2], limits)
}
