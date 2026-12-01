//! Modeling, validation, healing, Boolean, and meshing benchmarks.
use std::hint::black_box;

use martensite_tkbo::brep_algo_api::BRepAlgoAPICut;
use martensite_tkbrep::{brep_tools, topexp::Explorer, topods};
use martensite_tkernel::message::ProgressRange;
use martensite_tkfillet::{brep_fillet_api::BRepFilletAPIMakeFillet, chfi3d::FilletShape};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::gp::Point3;
use martensite_tkmesh::brep_mesh::BRepMeshIncrementalMesh;
use martensite_tkshhealing::shape_fix::ShapeFixShape;
use martensite_tktopalgo::{
    brep_builder_api::BRepBuilderAPIMakeShape, brep_check::BRepCheckAnalyzer,
    brep_class3d::BRepClass3dSolidClassifier, brep_extrema::BRepExtremaDistShapeShape,
    brep_gprop::BRepGProp,
};

use crate::fixtures::Fixtures;
use crate::runner::BenchRunner;

pub fn run(runner: &mut BenchRunner, fixtures: &Fixtures) {
    runner.run("tkfillet::BRepFilletAPIMakeFillet (12 edges)", || {
        let mut fillet =
            BRepFilletAPIMakeFillet::new(&fixtures.box_shape, FilletShape::Rational).unwrap();
        let mut exp =
            Explorer::new(&fixtures.box_shape, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
        while exp.more() {
            let edge = topods::edge(exp.current()).unwrap();
            fillet.add_with_radius(2.0, &edge).unwrap();
            exp.next().unwrap();
        }
        fillet.build(&ProgressRange::default()).unwrap();
        black_box(fillet.shape().unwrap().is_null());
    });

    runner.run("tkbo::BRepAlgoAPICut (filleted - box)", || {
        let cut = BRepAlgoAPICut::from_shapes(&fixtures.filleted, &fixtures.tool_box).unwrap();
        black_box(cut.shape().is_null());
    });

    runner.run("tktopalgo::BRepCheckAnalyzer (filleted)", || {
        let analyzer = BRepCheckAnalyzer::new(&fixtures.filleted, true, false, false).unwrap();
        black_box(analyzer.is_valid().unwrap());
    });

    runner.run("tktopalgo::BRepGProp::volume_properties", || {
        let mut props = GProps::default();
        BRepGProp::volume_properties(&fixtures.filleted, &mut props, true, false, false).unwrap();
        black_box(props.mass());
    });

    runner.run("tktopalgo::BRepClass3dSolidClassifier (50 pts)", || {
        let mut classifier = BRepClass3dSolidClassifier::with_shape(&fixtures.filleted).unwrap();
        let mut hits = 0usize;
        for i in 0..50 {
            let p = Point3::new(f64::from(i) * 0.4, 7.5, 5.0);
            classifier.perform(&p, 1e-6).unwrap();
            hits += usize::from(classifier.state() as i32 == 0);
        }
        black_box(hits);
    });

    runner.run("tktopalgo::BRepExtremaDistShapeShape", || {
        let mut extrema = BRepExtremaDistShapeShape::new();
        extrema.load_s1(&fixtures.filleted).unwrap();
        extrema.load_s2(&fixtures.tool_box).unwrap();
        extrema.perform(&ProgressRange::default()).unwrap();
        black_box(extrema.value().unwrap());
    });

    runner.run("tkshhealing::ShapeFixShape (filleted)", || {
        let fixer = ShapeFixShape::new(fixtures.filleted.clone());
        fixer.perform().unwrap();
        black_box(fixer.shape().is_null());
    });

    runner.run("tkmesh::BRepMeshIncrementalMesh (def 0.05)", || {
        let shape = fixtures.filleted.clone();
        brep_tools::clean(&shape, false).unwrap();
        BRepMeshIncrementalMesh::with_shape(&shape, 0.05, false, 0.5, false).unwrap();
        black_box(&shape);
    });
}
