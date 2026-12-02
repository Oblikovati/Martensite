//! Canonical geometric fixtures shared across benchmark suites.
use martensite_tkbrep::{
    topexp::Explorer,
    topods::{self, Shape},
};
use martensite_tkernel::message::ProgressRange;
use martensite_tkfillet::{brep_fillet_api::BRepFilletAPIMakeFillet, chfi3d::FilletShape};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::gp::Point3;
use martensite_tkmesh::brep_mesh::BRepMeshIncrementalMesh;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;

/// Reusable shapes constructed once before timed loops.
pub struct Fixtures {
    pub box_shape: Shape,
    pub tool_box: Shape,
    pub filleted: Shape,
    pub meshed_filleted: Shape,
}

impl Fixtures {
    pub fn build() -> Self {
        let mut box_maker =
            BRepPrimAPIMakeBox::from_sizes(20.0, 15.0, 10.0).expect("canonical benchmark box");
        let box_shape = box_maker.shape().expect("box shape").clone();

        let mut tool_maker =
            BRepPrimAPIMakeBox::at_point(Point3::new(5.0, 5.0, -2.0), 12.0, 12.0, 14.0)
                .expect("canonical tool box");
        let tool_box = tool_maker.shape().expect("tool box shape").clone();

        let filleted = fillet_all_edges(&box_shape, 2.0);
        let meshed_filleted = filleted.clone();
        BRepMeshIncrementalMesh::with_shape(&meshed_filleted, 0.1, false, 0.5, false)
            .expect("meshed filleted fixture");

        Self {
            box_shape,
            tool_box,
            filleted,
            meshed_filleted,
        }
    }
}

fn fillet_all_edges(shape: &Shape, radius: f64) -> Shape {
    let mut fillet =
        BRepFilletAPIMakeFillet::new(shape, FilletShape::Rational).expect("fillet builder");
    let mut exp = Explorer::new(shape, ShapeEnum::Edge, ShapeEnum::Shape).expect("edge explorer");
    while exp.more() {
        let edge = topods::edge(exp.current()).expect("edge cast");
        fillet.add_with_radius(radius, &edge).expect("add fillet");
        exp.next().expect("next edge");
    }
    fillet
        .build(&ProgressRange::default())
        .expect("build filleted fixture");
    fillet.shape().expect("filleted shape").clone()
}
