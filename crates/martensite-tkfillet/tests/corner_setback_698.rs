//! Corner setbacks (#698): where three blended edges of a box meet, each blend stops at
//! its setback from the vertex and a patch fills the corner.
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Edge, Shape, Vertex};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::standard::Failure;
use martensite_tkfillet::brep_fillet_api::{BRepFilletAPILocalOperation, BRepFilletAPIMakeFillet};
use martensite_tkfillet::chfi3d::{FilletShape, SETBACK_DECLINE};
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tkmath::geom_abs::SurfaceType;
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeBox;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;

const SIDE: f64 = 20.;
const RADIUS: f64 = 5.;

fn cube() -> Shape {
    BRepPrimAPIMakeBox::from_sizes(SIDE, SIDE, SIDE)
        .unwrap()
        .shape()
        .unwrap()
        .clone()
}

fn all_of(s: &Shape, kind: ShapeEnum) -> Vec<Shape> {
    let mut out = Vec::new();
    let mut ex = Explorer::new(s, kind, ShapeEnum::Shape).unwrap();
    while ex.more() {
        out.push(ex.current().clone());
        ex.next().unwrap();
    }
    out
}

/// The origin corner of the cube and its three edges, each once.
fn origin_corner(s: &Shape) -> (Vertex, Vec<Edge>) {
    let corner = all_of(s, ShapeEnum::Vertex)
        .into_iter()
        .map(|v| topods::vertex(&v).unwrap())
        .find(|v| BRepTool::pnt(v).unwrap().distance(&Default::default()) < 1e-9)
        .unwrap();
    let mut edges: Vec<Edge> = Vec::new();
    for e in all_of(s, ShapeEnum::Edge) {
        let e = topods::edge(&e).unwrap();
        let (a, b) = topexp::vertices(&e, false);
        let touches = a.is_same(&corner) || b.is_same(&corner);
        if touches && !edges.iter().any(|k| k.is_same(&e)) {
            edges.push(e);
        }
    }
    (corner, edges)
}

/// The three corner edges blended with `RADIUS`, with `setback` at the corner when given.
fn blended(setback: Option<f64>) -> Result<Shape, Failure> {
    let s = cube();
    let (corner, edges) = origin_corner(&s);
    let mut api = BRepFilletAPIMakeFillet::new(&s, FilletShape::Rational)?;
    for e in &edges {
        api.add_with_radius(RADIUS, e)?;
    }
    if let Some(d) = setback {
        for ic in 1..=api.nb_contours() {
            api.set_setback(ic, &corner, d)?;
        }
    }
    api.build(&ProgressRange::default())?;
    if !api.is_done() {
        return Err(Failure::new(&format!(
            "blend not done, {} faulty vertices",
            api.nb_faulty_vertices()
        )));
    }
    Ok(api.shape()?.clone())
}

fn volume(s: &Shape) -> f64 {
    let mut p = GProps::new();
    BRepGProp::volume_properties(s, &mut p, false, false, false).unwrap();
    p.mass()
}

fn valid(s: &Shape) -> bool {
    BRepCheckAnalyzer::new(s, true, false, false)
        .unwrap()
        .is_valid()
        .unwrap()
}

/// The faces of `s` with the surface type `kind`, as restricted adaptors.
fn faces_of_type(s: &Shape, kind: impl Fn(SurfaceType) -> bool) -> Vec<BRepAdaptorSurface> {
    all_of(s, ShapeEnum::Face)
        .iter()
        .map(|f| BRepAdaptorSurface::with_face(&topods::face(f).unwrap(), true).unwrap())
        .filter(|a| kind(a.get_type().unwrap()))
        .collect()
}

/// The unit normal of `a` at `(u, v)`, up to its sign.
fn normal_at(a: &BRepAdaptorSurface, u: f64, v: f64) -> martensite_tkmath::gp::Vector3 {
    let d = a.d1(u, v).unwrap();
    d.d1u.crossed(d.d1v).normalized().unwrap()
}

/// The end section of each cylindrical blend nearest to the corner, sampled at its middle:
/// the point, the blend normal there, and its distance from the corner along the axis.
fn blend_ends(
    s: &Shape,
) -> Vec<(
    martensite_tkmath::gp::Point3,
    martensite_tkmath::gp::Vector3,
    f64,
)> {
    let mut out = Vec::new();
    for a in faces_of_type(s, |t| t == SurfaceType::Cylinder) {
        let axis = a.cylinder().unwrap().axis().direction();
        let (u0, u1) = (
            a.first_u_parameter().unwrap(),
            a.last_u_parameter().unwrap(),
        );
        let (v0, v1) = (
            a.first_v_parameter().unwrap(),
            a.last_v_parameter().unwrap(),
        );
        let um = 0.5 * (u0 + u1);
        let along = |v: f64| {
            let p = a.value(um, v).unwrap();
            (p.x() * axis.x() + p.y() * axis.y() + p.z() * axis.z()).abs()
        };
        let v = if along(v0) < along(v1) { v0 } else { v1 };
        out.push((a.value(um, v).unwrap(), normal_at(&a, um, v), along(v)));
    }
    out
}

#[test]
fn setback_corner_is_valid_tangent_and_bounded_by_closed_forms() {
    let setback = 8.;
    let s = blended(Some(setback)).unwrap();
    assert!(valid(&s));
    let ends = blend_ends(&s);
    assert_eq!(ends.len(), 3);
    assert!(
        ends.iter().all(|e| (e.2 - setback).abs() < 1e-6),
        "{:?}",
        ends.iter().map(|e| e.2).collect::<Vec<_>>()
    );
    // The patch meets each blend end tangentially.
    let patches = faces_of_type(&s, |t| {
        t != SurfaceType::Cylinder && t != SurfaceType::Plane
    });
    assert_eq!(patches.len(), 1);
    let base = martensite_tkbrep::brep::BRepTool::surface(&patches[0].face()).unwrap();
    for (p, n, _) in &ends {
        let (u, v) = martensite_tkgeomalgo::geom_api::ProjectPointOnSurf::with_surface(
            *p,
            &base,
            martensite_tkgeombase::extrema::ExtAlgo::Grad,
        )
        .unwrap()
        .lower_distance_parameters()
        .unwrap();
        let m = normal_at(&patches[0], u, v);
        assert!(
            m.crossed(*n).magnitude() < 2e-2,
            "normals {n:?} {m:?} at {p:?}"
        );
    }
    // Beyond the corner cube each blend removes the exact complement of its quarter
    // cylinder; inside the cube the patch removes more than nothing and less than it.
    let along = 3. * (1. - std::f64::consts::FRAC_PI_4) * RADIUS * RADIUS * (SIDE - setback);
    let v0 = martensite_cmath::powi(SIDE, 3) - along;
    let got = volume(&s);
    let cube = martensite_cmath::powi(setback, 3);
    assert!(
        got < v0 && got > v0 - cube,
        "{got} not in ({}, {v0})",
        v0 - cube
    );
}

#[test]
fn setback_nearer_than_the_meeting_of_the_blends_is_declined_by_name() {
    let error = blended(Some(2.)).unwrap_err();
    assert!(format!("{error:?}").contains(SETBACK_DECLINE), "{error:?}");
}

#[test]
fn setback_inputs_are_declined_by_name() {
    let s = cube();
    let (corner, edges) = origin_corner(&s);
    let mut api = BRepFilletAPIMakeFillet::new(&s, FilletShape::Rational).unwrap();
    api.add_with_radius(RADIUS, &edges[0]).unwrap();
    for distance in [0., -1., f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let error = api.set_setback(1, &corner, distance).unwrap_err();
        assert!(format!("{error:?}").contains(SETBACK_DECLINE));
    }
    let far = all_of(&s, ShapeEnum::Vertex)
        .into_iter()
        .map(|v| topods::vertex(&v).unwrap())
        .find(|v| BRepTool::pnt(v).unwrap().distance(&Default::default()) > SIDE * 1.5)
        .unwrap();
    let error = api.set_setback(1, &far, 8.).unwrap_err();
    assert!(format!("{error:?}").contains(SETBACK_DECLINE));
    // One blend at the corner: there is no corner patch to set back.
    api.set_setback(1, &corner, 8.).unwrap();
    let error = api.build(&ProgressRange::default()).unwrap_err();
    assert!(format!("{error:?}").contains(SETBACK_DECLINE), "{error:?}");
}

/// A quarter of a cylinder of radius 10 and height 10, the corner at (10, 0, 10) where
/// the rim arc, the vertical edge and the radial edge of the top meet.
fn quarter_cylinder_corner() -> (Shape, Vertex, Vec<Edge>) {
    let s = martensite_tkprim::brep_prim_api::BRepPrimAPIMakeCylinder::with_angle(
        10.,
        10.,
        std::f64::consts::FRAC_PI_2,
    )
    .unwrap()
    .shape()
    .unwrap()
    .clone();
    let target = martensite_tkmath::gp::Point3::new(10., 0., 10.);
    let corner = all_of(&s, ShapeEnum::Vertex)
        .into_iter()
        .map(|v| topods::vertex(&v).unwrap())
        .find(|v| BRepTool::pnt(v).unwrap().distance(&target) < 1e-9)
        .unwrap();
    let mut edges: Vec<Edge> = Vec::new();
    for e in all_of(&s, ShapeEnum::Edge) {
        let e = topods::edge(&e).unwrap();
        let (a, b) = topexp::vertices(&e, false);
        if (a.is_same(&corner) || b.is_same(&corner)) && !edges.iter().any(|k| k.is_same(&e)) {
            edges.push(e);
        }
    }
    (s, corner, edges)
}

#[test]
fn setback_on_the_rim_arc_is_measured_by_arc_length() {
    let (s, corner, edges) = quarter_cylinder_corner();
    assert_eq!(edges.len(), 3);
    let (radius, setback) = (2., 5.);
    let mut api = BRepFilletAPIMakeFillet::new(&s, FilletShape::Rational).unwrap();
    for e in &edges {
        api.add_with_radius(radius, e).unwrap();
    }
    for ic in 1..=api.nb_contours() {
        api.set_setback(ic, &corner, setback).unwrap();
    }
    api.build(&ProgressRange::default()).unwrap();
    assert!(
        api.is_done(),
        "{} faulty vertices",
        api.nb_faulty_vertices()
    );
    let out = api.shape().unwrap().clone();
    assert!(valid(&out));
    // The rim blend is a torus about Z: its end section nearest to the corner lies in the
    // half-plane at the angle setback / 10 from the corner (arc length on radius 10).
    let tori = faces_of_type(&out, |t| t == SurfaceType::Torus);
    assert_eq!(tori.len(), 1);
    let start = all_of(&tori[0].face().into_shape(), ShapeEnum::Vertex)
        .iter()
        .map(|v| {
            let p = BRepTool::pnt(&topods::vertex(v).unwrap()).unwrap();
            martensite_cmath::atan2(p.y(), p.x())
        })
        .fold(f64::INFINITY, f64::min);
    assert!(
        (start - setback / 10.).abs() < 1e-6,
        "{start} vs {}",
        setback / 10.
    );
}

/// A square pyramid (`BRepPrimAPIMakeWedge` 10x10x10 to apex `(5, 10, 5)`): the 4-edge
/// apex vertex and its four incident lateral edges.
fn pyramid_apex() -> (Shape, Vertex, Vec<Edge>) {
    use martensite_tkprim::brep_prim_api::BRepPrimAPIMakeWedge;
    let s = BRepPrimAPIMakeWedge::with_limits(10., 10., 10., [5., 5., 5., 5.])
        .unwrap()
        .shape()
        .unwrap()
        .clone();
    let target = martensite_tkmath::gp::Point3::new(5., 10., 5.);
    let apex = all_of(&s, ShapeEnum::Vertex)
        .into_iter()
        .map(|v| topods::vertex(&v).unwrap())
        .find(|v| BRepTool::pnt(v).unwrap().distance(&target) < 1e-9)
        .unwrap();
    let mut edges: Vec<Edge> = Vec::new();
    for e in all_of(&s, ShapeEnum::Edge) {
        let e = topods::edge(&e).unwrap();
        let (a, b) = topexp::vertices(&e, false);
        if (a.is_same(&apex) || b.is_same(&apex)) && !edges.iter().any(|k| k.is_same(&e)) {
            edges.push(e);
        }
    }
    (s, apex, edges)
}

#[test]
fn setback_on_three_blended_edges_at_a_four_edge_vertex_keeps_the_fourth_sharp() {
    let (s, apex, edges) = pyramid_apex();
    assert_eq!(edges.len(), 4);
    let (radius, setback) = (0.5, 3.);
    let mut api = BRepFilletAPIMakeFillet::new(&s, FilletShape::Rational).unwrap();
    for e in &edges[..3] {
        api.add_with_radius(radius, e).unwrap();
    }
    for ic in 1..=api.nb_contours() {
        api.set_setback(ic, &apex, setback).unwrap();
    }
    api.build(&ProgressRange::default()).unwrap();
    assert!(
        api.is_done(),
        "4-edge setback not done, {} faulty vertices",
        api.nb_faulty_vertices()
    );
    let out = api.shape().unwrap().clone();
    assert!(valid(&out));
    let apex_pt = BRepTool::pnt(&apex).unwrap();
    let cyls = faces_of_type(&out, |t| t == SurfaceType::Cylinder);
    assert_eq!(cyls.len(), 3);
    for a in &cyls {
        let axis = a.cylinder().unwrap().axis().direction();
        let (u0, u1) = (
            a.first_u_parameter().unwrap(),
            a.last_u_parameter().unwrap(),
        );
        let (v0, v1) = (
            a.first_v_parameter().unwrap(),
            a.last_v_parameter().unwrap(),
        );
        let um = 0.5 * (u0 + u1);
        let along = |v: f64| {
            let p = a.value(um, v).unwrap();
            let dv = martensite_tkmath::gp::Vector3::between(apex_pt, p);
            (dv.x() * axis.x() + dv.y() * axis.y() + dv.z() * axis.z()).abs()
        };
        let nearest = along(v0).min(along(v1));
        assert!(
            (nearest - setback).abs() < 1e-4,
            "cylinder end {nearest} != setback {setback}"
        );
    }
}

#[test]
fn partial_setback_on_a_three_edge_corner_is_valid_and_non_overlapping() {
    for (count, setback) in [(1, 8.), (2, 8.), (1, 6.5)] {
        let s = cube();
        let (corner, edges) = origin_corner(&s);
        let mut api = BRepFilletAPIMakeFillet::new(&s, FilletShape::Rational).unwrap();
        for e in &edges {
            api.add_with_radius(RADIUS, e).unwrap();
        }
        for ic in 1..=count {
            api.set_setback(ic, &corner, setback).unwrap();
        }
        api.build(&ProgressRange::default()).unwrap();
        assert!(
            api.is_done(),
            "count={count} setback={setback}: {} faulty vertices",
            api.nb_faulty_vertices()
        );
        let out = api.shape().unwrap().clone();
        assert!(valid(&out), "count={count} setback={setback}");
        let mut ends: Vec<f64> = blend_ends(&out).into_iter().map(|e| e.2).collect();
        ends.sort_by(f64::total_cmp);
        assert_eq!(ends.len(), 3, "count={count} setback={setback}");
        let unset = 3 - count as usize;
        // Unset contours must stop at or beyond their meeting distance (RADIUS), never
        // overlapping at the vertex; setback contours stop at `setback`.
        for &d in &ends[..unset] {
            assert!(
                d >= RADIUS - 1e-4,
                "count={count} setback={setback}: unset contour overlaps at {d} < {RADIUS} ({ends:?})"
            );
        }
        for &d in &ends[unset..] {
            assert!(
                (d - setback).abs() < 1e-6,
                "count={count} setback={setback}: setback contour at {d} != {setback} ({ends:?})"
            );
        }
    }
}
