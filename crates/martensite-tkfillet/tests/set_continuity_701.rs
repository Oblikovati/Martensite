//! Regression for #701: `set_continuity(G1)` and `set_continuity(G2)` asked the sweep
//! approximation for a continuity it does not know (it knows C0, C1 and C2), so every
//! walked blend failed. G1 now means C1 and G2 means C2, which imply them.
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Edge, Shape};
use martensite_tkernel::message::ProgressRange;
use martensite_tkfillet::brep_fillet_api::BRepFilletAPIMakeFillet;
use martensite_tkfillet::chfi3d::FilletShape;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::geom_abs::Shape as Continuity;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;

fn cube() -> Shape {
    BRepPrimAPIMakeBox::from_sizes(20., 20., 20.)
        .unwrap()
        .shape()
        .unwrap()
        .clone()
}

fn first_edge(s: &Shape) -> Edge {
    let ex = Explorer::new(s, ShapeEnum::Edge, ShapeEnum::Shape).unwrap();
    topods::edge(ex.current()).unwrap()
}

/// A variable 4-to-5 radius forces the walked path (no closed-form shortcut).
fn blend_with(conti: Continuity) -> Shape {
    let s = cube();
    let mut api = BRepFilletAPIMakeFillet::new(&s, FilletShape::Polynomial).unwrap();
    api.set_continuity(conti, 1e-2);
    api.add_with_radii(4., 5., &first_edge(&s)).unwrap();
    api.build(&ProgressRange::default()).unwrap();
    assert!(api.is_done(), "{conti:?}: {:?}", api.stripe_status(1));
    api.shape().unwrap().clone()
}

#[test]
fn geometric_internal_continuity_walks_as_its_parametric_counterpart() {
    for conti in [Continuity::G1, Continuity::G2] {
        let shape = blend_with(conti);
        let valid = BRepCheckAnalyzer::new(&shape, true, false, false)
            .unwrap()
            .is_valid()
            .unwrap();
        assert!(valid, "{conti:?} gave an invalid solid");
    }
}
