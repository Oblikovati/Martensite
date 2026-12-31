//! Regression and scaling test for sequential Boolean fuse, validity checks, and
//! geometric property integration as untouched faces and planar holes accumulate (#730).

use martensite_tkbo::{bop_algo::Operation, brep_algo_api::BRepAlgoAPIBooleanOperation};
use martensite_tkbrep::{topexp, topods::Shape, toptools::IndexedMapOfShape};
use martensite_tkernel::ncollection::List;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::{Axis2, Direction3, Point3};
use martensite_tkprim::brep_prim_api::{BRepPrimAPIMakeBox, BRepPrimAPIMakeCylinder};
use martensite_tktopalgo::{
    brep_builder_api::{BRepBuilderAPICopy, BRepBuilderAPIMakeShape},
    brep_check::BRepCheckAnalyzer,
    brep_gprop::BRepGProp,
};
use std::f64::consts::PI;
use std::time::{Duration, Instant};

const GRID_COLS: usize = 10;
const PLATE_SPAN_X: f64 = 21.0;
const PLATE_SPAN_Y: f64 = 21.0;
const PLATE_THICKNESS: f64 = 0.5;
const PIN_RADIUS: f64 = 0.4;
const PIN_HEIGHT: f64 = 1.2;

#[derive(Default)]
struct WindowTotals {
    fuse: Duration,
    copy: Duration,
    check_topology: Duration,
    check_exact_top: Duration,
    area_adaptive_top: Duration,
    area_fixed_top: Duration,
    volume_body: Duration,
    steps: u32,
}

impl WindowTotals {
    fn report_and_reset(&mut self, join_index: usize, face_count: usize) {
        let divisor = self.steps.max(1);
        eprintln!(
            "baseline_730 joins={join_index} faces={face_count} steps={divisor}: \
             fuse={:?}/op copy={:?}/op check_top={:?}/op check_face={:?}/op \
             area_adapt={:?}/op area_fixed={:?}/op vol={:?}/op",
            self.fuse / divisor,
            self.copy / divisor,
            self.check_topology / divisor,
            self.check_exact_top / divisor,
            self.area_adaptive_top / divisor,
            self.area_fixed_top / divisor,
            self.volume_body / divisor,
        );
        *self = Self::default();
    }
}

fn measure<T>(bucket: &mut Duration, f: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let out = f();
    *bucket += started.elapsed();
    out
}

fn count_subshapes(shape: &Shape, kind: ShapeEnum) -> usize {
    let mut map = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(shape, kind, &mut map).unwrap();
    map.extent()
}

fn make_plate() -> Shape {
    let min_corner = Point3::new(-1.0, -1.0, 0.0);
    let max_corner = Point3::new(20.0, 20.0, PLATE_THICKNESS);
    BRepPrimAPIMakeBox::from_points(min_corner, max_corner)
        .unwrap()
        .shape()
        .unwrap()
        .clone()
}

fn make_pin(pin_index: usize) -> Shape {
    let col = (pin_index % GRID_COLS) as f64;
    let row = (pin_index / GRID_COLS) as f64;
    let origin = Point3::new(2.0 * col, 1.9 * row, 0.0);
    let z_dir = Direction3::new(0.0, 0.0, 1.0).unwrap();
    let x_dir = Direction3::new(1.0, 0.0, 0.0).unwrap();
    let frame = Axis2::with_x_direction(origin, z_dir, x_dir).unwrap();
    BRepPrimAPIMakeCylinder::with_axes(frame, PIN_RADIUS, PIN_HEIGHT)
        .shape()
        .unwrap()
        .clone()
}

fn fuse_with_mode(base: &Shape, tool: &Shape, parallel: bool) -> BRepAlgoAPIBooleanOperation {
    let mut op = BRepAlgoAPIBooleanOperation::new();
    let mut args = List::default();
    let mut tools = List::default();
    args.append(base.clone());
    tools.append(tool.clone());
    op.set_arguments(&args);
    op.set_tools(&tools);
    op.set_run_parallel(parallel);
    op.set_operation(Operation::Fuse);
    op.build().unwrap();
    op
}

fn fuse_parallel(base: &Shape, tool: &Shape) -> Shape {
    fuse_with_mode(base, tool, true).shape().clone()
}

fn perforated_top_face(body: &Shape) -> Shape {
    let mut all_faces = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(body, ShapeEnum::Face, &mut all_faces).unwrap();
    (1..=all_faces.extent())
        .map(|idx| all_faces.find_key(idx).unwrap().clone())
        .max_by_key(|face| count_subshapes(face, ShapeEnum::Wire))
        .unwrap()
}

fn expected_top_area(pin_count: usize) -> f64 {
    PLATE_SPAN_X * PLATE_SPAN_Y - (pin_count as f64) * PI * PIN_RADIUS * PIN_RADIUS
}

fn expected_total_volume(pin_count: usize) -> f64 {
    let plate_vol = PLATE_SPAN_X * PLATE_SPAN_Y * PLATE_THICKNESS;
    let protruding_pin = PI * PIN_RADIUS * PIN_RADIUS * (PIN_HEIGHT - PLATE_THICKNESS);
    plate_vol + (pin_count as f64) * protruding_pin
}

fn verify_step_geometry(body: &Shape, pin_count: usize, totals: &mut WindowTotals) {
    let valid_body = measure(&mut totals.check_topology, || {
        BRepCheckAnalyzer::new(body, false, true, false)
            .unwrap()
            .is_valid()
            .unwrap()
    });
    assert!(valid_body, "body topology invalid at join {pin_count}");

    let top = perforated_top_face(body);
    let valid_top = measure(&mut totals.check_exact_top, || {
        BRepCheckAnalyzer::new(&top, true, true, true)
            .unwrap()
            .is_valid()
            .unwrap()
    });
    assert!(valid_top, "top face exact check failed at join {pin_count}");

    let mut props = GProps::new();
    measure(&mut totals.area_adaptive_top, || {
        BRepGProp::surface_properties(&top, &mut props, false, false).unwrap();
    });
    let adaptive_area = props.mass();
    measure(&mut totals.area_fixed_top, || {
        BRepGProp::surface_properties_eps(&top, &mut props, 1.0, false).unwrap();
    });
    let fixed_area = props.mass();
    let exact_area = expected_top_area(pin_count);
    assert!((adaptive_area - exact_area).abs() <= 1e-10 * exact_area);
    assert!((fixed_area - exact_area).abs() <= 1e-10 * exact_area);

    measure(&mut totals.volume_body, || {
        BRepGProp::volume_properties(body, &mut props, true, false, false).unwrap();
    });
    let exact_vol = expected_total_volume(pin_count);
    assert!((props.mass() - exact_vol).abs() <= 1e-9 * exact_vol);
}

#[test]
#[ignore = "100-join release benchmark harness for #730"]
fn benchmark_100_pin_joins_730() {
    let mut body = make_plate();
    let mut totals = WindowTotals::default();
    for join in 1..=100 {
        body = measure(&mut totals.copy, || {
            BRepBuilderAPICopy::with_shape(&body, true, true)
                .unwrap()
                .shape()
                .unwrap()
                .clone()
        });
        let pin = make_pin(join - 1);
        body = measure(&mut totals.fuse, || fuse_parallel(&body, &pin));
        verify_step_geometry(&body, join, &mut totals);
        totals.steps += 1;
        if [10, 25, 50, 75, 100].contains(&join) {
            let face_count = count_subshapes(&body, ShapeEnum::Face);
            assert_eq!(face_count, 6 + 3 * join);
            totals.report_and_reset(join, face_count);
        }
    }
}

#[test]
fn sequential_pin_joins_preserve_topology_history_determinism_and_properties_730() {
    use martensite_tkbrep::{brep::BRepTool, topods};
    use martensite_tkmath::gp::Plane3;
    use martensite_tktopalgo::brep_gprop::VolumeGKFlags;

    let pin_count = 12_usize;
    let initial_plate = make_plate();
    let mut parallel_body = initial_plate.clone();
    let mut serial_body = initial_plate.clone();

    for idx in 0..pin_count {
        let pin = make_pin(idx);
        let par_op = fuse_with_mode(&parallel_body, &pin, true);
        let ser_op = fuse_with_mode(&serial_body, &pin, false);
        if idx == pin_count - 1 {
            // Untouched side faces of the prior body are neither deleted nor modified.
            let mut prev_faces = IndexedMapOfShape::default();
            topexp::map_shapes_of_type(&parallel_body, ShapeEnum::Face, &mut prev_faces).unwrap();
            let untouched_count = (1..=prev_faces.extent())
                .map(|i| prev_faces.find_key(i).unwrap())
                .filter(|f| {
                    !par_op.is_deleted(f).unwrap() && par_op.modified(f).unwrap().is_empty()
                })
                .count();
            assert_eq!(untouched_count, 4 + 3 * (pin_count - 1));
        }
        parallel_body = par_op.shape().clone();
        serial_body = ser_op.shape().clone();
    }

    // Initial plate input must remain isolated and unmutated.
    assert_eq!(count_subshapes(&initial_plate, ShapeEnum::Face), 6);
    let mut init_edges = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(&initial_plate, ShapeEnum::Edge, &mut init_edges).unwrap();
    for i in 1..=init_edges.extent() {
        let edge = topods::edge(init_edges.find_key(i).unwrap()).unwrap();
        assert!((BRepTool::edge_tolerance(&edge).unwrap() - 1e-7).abs() <= 1e-14);
    }

    for (mode_name, body) in [("parallel", &parallel_body), ("serial", &serial_body)] {
        assert_eq!(
            count_subshapes(body, ShapeEnum::Face),
            6 + 3 * pin_count,
            "{mode_name} face count"
        );
        for par_check in [false, true] {
            assert!(
                BRepCheckAnalyzer::new(body, false, par_check, false)
                    .unwrap()
                    .is_valid()
                    .unwrap(),
                "{mode_name} body check (parallel={par_check})"
            );
        }
        let mut all_faces = IndexedMapOfShape::default();
        topexp::map_shapes_of_type(body, ShapeEnum::Face, &mut all_faces).unwrap();
        let multi_wire_faces: Vec<Shape> = (1..=all_faces.extent())
            .map(|i| all_faces.find_key(i).unwrap().clone())
            .filter(|f| count_subshapes(f, ShapeEnum::Wire) == 1 + pin_count)
            .collect();
        assert_eq!(
            multi_wire_faces.len(),
            2,
            "{mode_name} top and bottom faces"
        );
        for face in &multi_wire_faces {
            assert!(
                BRepCheckAnalyzer::new(face, true, true, true)
                    .unwrap()
                    .is_valid()
                    .unwrap()
            );
        }
    }

    let exact_area = expected_top_area(pin_count);
    let top_par = perforated_top_face(&parallel_body);
    let top_ser = perforated_top_face(&serial_body);
    let (mut area_par, mut area_ser) = (GProps::new(), GProps::new());
    BRepGProp::surface_properties(&top_par, &mut area_par, false, false).unwrap();
    BRepGProp::surface_properties(&top_ser, &mut area_ser, false, false).unwrap();
    assert!((area_par.mass() - exact_area).abs() <= 1e-11 * exact_area);
    assert!((area_par.mass() - area_ser.mass()).abs() <= 1e-12 * exact_area);

    let exact_vol = expected_total_volume(pin_count);
    let (mut vol_par, mut vol_ser, mut vol_plane) = (GProps::new(), GProps::new(), GProps::new());
    BRepGProp::volume_properties(&parallel_body, &mut vol_par, true, false, false).unwrap();
    BRepGProp::volume_properties(&serial_body, &mut vol_ser, true, false, false).unwrap();
    let ref_plane = Plane3::new(
        Point3::new(0.0, 0.0, -1.0),
        Direction3::new(0.0, 0.0, 1.0).unwrap(),
    )
    .unwrap();
    let gk_flags = VolumeGKFlags {
        cg_flag: true,
        i_flag: true,
        ..Default::default()
    };
    BRepGProp::volume_properties_gk_plane(
        &parallel_body,
        &mut vol_plane,
        ref_plane,
        0.001,
        true,
        gk_flags,
    )
    .unwrap();
    assert!((vol_par.mass() - exact_vol).abs() <= 1e-10 * exact_vol);
    assert!((vol_plane.mass() - exact_vol).abs() <= 1e-9 * exact_vol);
    assert!((vol_par.mass() - vol_ser.mass()).abs() <= 1e-12 * exact_vol);
    assert!(vol_par.centre_of_mass().distance(&vol_ser.centre_of_mass()) <= 1e-11);
}

#[test]
fn bug31587_1_split_box_with_internal_face_and_shared_free_edges_730() {
    use martensite_tkbo::bop_algo::{BOPAlgoPaveFiller, BOPAlgoSplitter};

    let b =
        BRepPrimAPIMakeBox::from_points(Point3::new(0.0, 0.0, 0.0), Point3::new(10.0, 10.0, 10.0))
            .unwrap()
            .shape()
            .unwrap()
            .clone();
    let b1 =
        BRepPrimAPIMakeBox::from_points(Point3::new(2.0, 2.0, 2.0), Point3::new(5.0, 4.0, 3.0))
            .unwrap()
            .shape()
            .unwrap()
            .clone();
    let mut b1_faces = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(&b1, ShapeEnum::Face, &mut b1_faces).unwrap();
    let b1_1 = b1_faces.find_key(1).unwrap().clone();
    let b1_2 = b1_faces.find_key(2).unwrap().clone();
    let mut b1_2_edges = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(&b1_2, ShapeEnum::Edge, &mut b1_2_edges).unwrap();

    let mut all_args = List::default();
    all_args.append(b.clone());
    all_args.append(b1_1.clone());
    let mut tools = List::default();
    tools.append(b1_1);
    for i in 1..=b1_2_edges.extent() {
        let edge = b1_2_edges.find_key(i).unwrap().clone();
        all_args.append(edge.clone());
        tools.append(edge);
    }

    let mut filler = BOPAlgoPaveFiller::new();
    filler.set_arguments(&all_args);
    filler.perform();
    assert!(!filler.options().has_errors(), "filler errors");

    let mut objects = List::default();
    objects.append(b);
    let mut splitter = BOPAlgoSplitter::new();
    splitter.set_arguments(&objects);
    splitter.set_tools(&tools);
    splitter.set_check_inverted(true);
    splitter.perform_with_filler(&mut filler);
    assert!(
        !splitter.options().has_errors(),
        "splitter failed with errors"
    );
    assert!(
        BRepCheckAnalyzer::new(splitter.shape(), true, false, false)
            .unwrap()
            .is_valid()
            .unwrap()
    );
}
