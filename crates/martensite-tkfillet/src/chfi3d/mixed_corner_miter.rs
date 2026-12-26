//! Stage 1 exact 3-cylinder miter construction and Stage 2 contour remapping for
//! alternating 6-edge mixed corners (#699).
//!
//! For three same-concavity straight edges meeting at a 6-edge saddle vertex `V`, each
//! edge's rolling-ball spandrel is extruded along its bar (`B_i`) and strictly across
//! the corner (`S_i_ext`). The triple intersection `W_corner = S_0_ext ∩ S_1_ext ∩ S_2_ext`
//! yields the exact corner wedge without tunneling into adjacent bars; fusing `W_corner`
//! with `B_0, B_1, B_2`, cutting (convex) or fusing (concave) with the solid, and unifying
//! same-domain faces produces three single cylindrical faces joined along analytic miter
//! ellipses for Stage 2.
use super::mixed_corner::{RingEdge, opposite_vertex};
use crate::blend_func::SectionLaw;
use crate::chfi_ds::{Map, TypeOfConcavity, lock};
use crate::chfi3d::{ChFi3dFilBuilder, edge_common_faces, is_tangent_faces};
use martensite_tkbo::brep_algo_api::{BRepAlgoAPICommon, BRepAlgoAPICut, BRepAlgoAPIFuse};
use martensite_tkbrep::brep::{BRepBuilder, BRepTool};
use martensite_tkbrep::brep_adaptor::{BRepAdaptorCurve, BRepAdaptorSurface};
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Edge, Face, Shape, Vertex};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::geom::{GeomCircle, GeomCurve};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkmath::geom_abs::{CurveType, Shape as Continuity, SurfaceType};
use martensite_tkmath::gp::{Axis2, Direction3, Point3, Vector3};
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakePrism;
use martensite_tkshhealing::shape_upgrade::ShapeUpgradeUnifySameDomain;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakeShape,
    BRepBuilderAPIMakeVertex, BRepBuilderAPIMakeWire,
};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;

/// Cross-section and extrusion frame for one active miter edge.
struct MiterEdgeSpec {
    pv: Point3,
    e_dir: Vector3,
    length: f64,
    u1: Vector3,
    u2: Vector3,
    n1: Vector3,
    concavity: TypeOfConcavity,
    radius: f64,
    setback: f64,
}

/// Geometric fingerprint of one requested contour edge before Stage 1 mutates topology.
pub(super) struct EdgeFingerprint {
    far_point: Point3,
    dir_from_far: Vector3,
    mid_point: Point3,
    other_point: Point3,
    is_line: bool,
    touches_vertex: bool,
}

/// One contour scheduled for Stage 2 on the Stage 1 mitered solid.
pub(super) struct Stage2Contour {
    fingerprint: EdgeFingerprint,
    radius: f64,
    law: SectionLaw,
}

/// Outward unit normal of a planar face, accounting for face location and orientation.
fn outward_plane_normal(face: &Face) -> Result<Vector3, Failure> {
    let adaptor = BRepAdaptorSurface::with_face(face, true)?;
    let d1 = adaptor.d1(0., 0.)?;
    let mut normal = d1.d1u.crossed(d1.d1v);
    if face.orientation() == Orientation::Reversed {
        normal.reverse();
    }
    normal.normalize()?;
    Ok(normal)
}

/// Unit tangent vector in the face of `n_main` perpendicular to `e_dir`, pointing into it.
fn in_face_direction(
    n_main: Vector3,
    n_other: Vector3,
    e_dir: Vector3,
    concavity: TypeOfConcavity,
) -> Result<Vector3, Failure> {
    let mut u = n_main.crossed(e_dir);
    u.normalize()?;
    let want_negative = concavity == TypeOfConcavity::Convex;
    if (u.dot(n_other) < 0.) != want_negative {
        u.reverse();
    }
    Ok(u)
}

/// Computes the exact spandrel cross-section frame for one active miter edge.
fn miter_edge_spec(
    v: &Vertex,
    re: &RingEdge,
    concavity: TypeOfConcavity,
) -> Result<MiterEdgeSpec, Failure> {
    let pv = BRepTool::pnt(v)?;
    let p_other = BRepTool::pnt(&opposite_vertex(&re.edge, v)?)?;
    let e_dir = Vector3::between(pv, p_other).normalized()?;
    let n1 = outward_plane_normal(&re.faces[0])?;
    let n2 = outward_plane_normal(&re.faces[1])?;
    let u1 = in_face_direction(n1, n2, e_dir, concavity)?;
    let u2 = in_face_direction(n2, n1, e_dir, concavity)?;
    let radius = re.radius.ok_or_else(|| {
        Failure::with_message(
            "Standard_ConstructionError",
            "mixed corner miter: active edge has no constant radius, expected radius > 0",
        )
    })?;
    let half = 0.5 * martensite_cmath::acos(u1.dot(u2).clamp(-1., 1.));
    let setback = radius / martensite_cmath::tan(half);
    Ok(MiterEdgeSpec {
        pv,
        e_dir,
        length: re.length,
        u1,
        u2,
        n1,
        concavity,
        radius,
        setback,
    })
}

/// Builds a closed 3-edge planar spandrel face at `base_pt` and extrudes it along `extrude`.
fn build_spandrel_prism(
    base_pt: Point3,
    spec: &MiterEdgeSpec,
    extrude: Vector3,
) -> Result<Shape, Failure> {
    let q1 = base_pt.translated(spec.u1 * spec.setback);
    let q2 = base_pt.translated(spec.u2 * spec.setback);
    let sign = if spec.concavity == TypeOfConcavity::Convex {
        -1.
    } else {
        1.
    };
    let center = q1.translated(spec.n1 * (sign * spec.radius));
    let r1 = Vector3::between(center, q1).normalized()?;
    let r2 = Vector3::between(center, q2).normalized()?;
    let axis_z = r1.crossed(r2).normalized()?;
    let sweep = martensite_cmath::acos(r1.dot(r2).clamp(-1., 1.));
    let ax2 = Axis2::with_x_direction(
        center,
        Direction3::from_vector(axis_z)?,
        Direction3::from_vector(r1)?,
    )?;
    let circ: Handle<dyn GeomCurve> = Handle::new(GeomCircle::new(ax2, spec.radius)?).into_upcast();
    let v_q1 = BRepBuilderAPIMakeVertex::new(q1)?.vertex()?;
    let v_q2 = BRepBuilderAPIMakeVertex::new(q2)?.vertex()?;
    let v_apex = BRepBuilderAPIMakeVertex::new(base_pt)?.vertex()?;
    let e_arc = BRepBuilderAPIMakeEdge::from_curve_vertices_params(&circ, &v_q1, &v_q2, 0., sweep)?
        .edge()?;
    let e_leg2 = BRepBuilderAPIMakeEdge::from_vertices(&v_q2, &v_apex)?.edge()?;
    let e_leg1 = BRepBuilderAPIMakeEdge::from_vertices(&v_apex, &v_q1)?.edge()?;
    let wire = BRepBuilderAPIMakeWire::from_three_edges(&e_arc, &e_leg2, &e_leg1)?.wire()?;
    let face = BRepBuilderAPIMakeFace::from_wire(&wire, true)?.face()?;
    let mut prism = BRepPrimAPIMakePrism::new(&face.into_shape(), extrude, false, true)?;
    Ok(prism.shape()?.clone())
}

fn boolean_common(a: &Shape, b: &Shape) -> Result<Shape, Failure> {
    let op = BRepAlgoAPICommon::from_shapes(a, b)?;
    if !op.is_done() {
        return Err(Failure::new("mixed corner: BRepAlgoAPICommon failed"));
    }
    Ok(op.shape().clone())
}

fn boolean_fuse(a: &Shape, b: &Shape) -> Result<Shape, Failure> {
    let op = BRepAlgoAPIFuse::from_shapes(a, b)?;
    if !op.is_done() {
        return Err(Failure::new("mixed corner: BRepAlgoAPIFuse failed"));
    }
    Ok(op.shape().clone())
}

fn boolean_cut(a: &Shape, b: &Shape) -> Result<Shape, Failure> {
    let op = BRepAlgoAPICut::from_shapes(a, b)?;
    if !op.is_done() {
        return Err(Failure::new("mixed corner: BRepAlgoAPICut failed"));
    }
    Ok(op.shape().clone())
}

/// Runs `ShapeUpgradeUnifySameDomain` to merge co-cylindrical and coplanar faces.
fn unify_same_domain(shape: &Shape) -> Result<Shape, Failure> {
    let unifier = ShapeUpgradeUnifySameDomain::new(shape, true, true, false);
    unifier.build()?;
    Ok(unifier.shape())
}

/// Marks `Continuity::G1` on cylinder-plane tangent edges of `shape` for Stage 2 chaining.
fn mark_cylinder_plane_tangency(shape: &Shape) -> Result<(), Failure> {
    let mut ef = Map::new();
    ef.fill(shape, ShapeEnum::Edge, ShapeEnum::Face)?;
    let builder = BRepBuilder::default();
    let mut ex = Explorer::new(shape, ShapeEnum::Edge, ShapeEnum::Shape)?;
    while ex.more() {
        let edge = topods::edge(ex.current())?;
        ex.next()?;
        let (f1, f2) = edge_common_faces(ef.find_from_key(edge.as_ref())?)?;
        if f1.is_same(&f2) {
            continue;
        }
        let t1 = BRepAdaptorSurface::with_face(&f1, true)?.get_type()?;
        let t2 = BRepAdaptorSurface::with_face(&f2, true)?.get_type()?;
        let cyl_plane = matches!(
            (t1, t2),
            (SurfaceType::Cylinder, SurfaceType::Plane)
                | (SurfaceType::Plane, SurfaceType::Cylinder)
        );
        if cyl_plane && is_tangent_faces(&edge, &f1, &f2, Continuity::G1)? {
            builder.continuity_on_faces(&edge, &f1, &f2, Continuity::G1)?;
        }
    }
    Ok(())
}

/// Builds the unified Stage 1 miter tool `Fuse(W_corner, B_0, B_1, B_2)`.
fn build_miter_tool(specs: &[MiterEdgeSpec]) -> Result<Shape, Failure> {
    let d_max = specs.iter().map(|s| s.setback).fold(0.0_f64, f64::max);
    let mut bars = Vec::with_capacity(specs.len());
    let mut exts = Vec::with_capacity(specs.len());
    for s in specs {
        bars.push(build_spandrel_prism(s.pv, s, s.e_dir * s.length)?);
        let ext_start = s.pv.translated(s.e_dir * (-1.5 * d_max));
        exts.push(build_spandrel_prism(ext_start, s, s.e_dir * (2.0 * d_max))?);
    }
    let w01 = boolean_common(&exts[0], &exts[1])?;
    let mut tool = boolean_common(&w01, &exts[2])?;
    for bar in &bars {
        tool = boolean_fuse(&tool, bar)?;
    }
    unify_same_domain(&tool)
}

/// Stage 1 exact 3-cylinder miter construction (`W_corner = S_0_ext ∩ S_1_ext ∩ S_2_ext`).
pub(super) fn build_stage1_miter(
    solid: &Shape,
    vertex: &Vertex,
    concavity: TypeOfConcavity,
    active: &[RingEdge],
) -> Result<Shape, Failure> {
    let specs: Vec<MiterEdgeSpec> = active
        .iter()
        .map(|re| miter_edge_spec(vertex, re, concavity))
        .collect::<Result<_, _>>()?;
    let tool = build_miter_tool(&specs)?;
    let raw = match concavity {
        TypeOfConcavity::Convex => boolean_cut(solid, &tool)?,
        TypeOfConcavity::Concave => boolean_fuse(solid, &tool)?,
        other => {
            return Err(Failure::with_message(
                "Standard_ConstructionError",
                &format!("mixed corner miter: concavity = {other:?}, expected Convex or Concave"),
            ));
        }
    };
    let unified = unify_same_domain(&raw)?;
    mark_cylinder_plane_tangency(&unified)?;
    if !BRepCheckAnalyzer::new(&unified, true, false, false)?.is_valid()? {
        return Err(Failure::new(
            "mixed corner Stage 1: mitered solid failed BRepCheckAnalyzer",
        ));
    }
    Ok(unified)
}

/// Records the geometric fingerprint of `edge` relative to the corner `vertex`.
fn fingerprint_edge(edge: &Edge, vertex: &Vertex) -> Result<EdgeFingerprint, Failure> {
    let (v1, v2) = topexp::vertices(edge, false);
    let (p1, p2) = (BRepTool::pnt(&v1)?, BRepTool::pnt(&v2)?);
    let touches_v1 = v1.is_same(vertex);
    let touches_v2 = v2.is_same(vertex);
    let (far_point, other_point) = if touches_v1 { (p2, p1) } else { (p1, p2) };
    let curve = BRepAdaptorCurve::with_edge(edge)?;
    let is_line = curve.get_type()? == CurveType::Line;
    let mid_u = 0.5 * (curve.first_parameter()? + curve.last_parameter()?);
    let mid_point = curve.value(mid_u)?;
    let dir_from_far = Vector3::between(far_point, other_point).normalized()?;
    Ok(EdgeFingerprint {
        far_point,
        dir_from_far,
        mid_point,
        other_point,
        is_line,
        touches_vertex: touches_v1 || touches_v2,
    })
}

/// Collects all contours not belonging to `excluded_indices` for Stage 2 execution.
pub(super) fn collect_stage2_contours(
    builder: &ChFi3dFilBuilder,
    vertex: &Vertex,
    excluded_indices: &[i32],
) -> Result<Vec<Stage2Contour>, Failure> {
    let mut out = Vec::new();
    for ic in 1..=builder.base.nb_elements() {
        if excluded_indices.contains(&ic) {
            continue;
        }
        let Some(sp) = builder.base.value(ic)? else {
            continue;
        };
        let (edge, radius, law) = {
            let g = lock(&sp);
            let fsp = g.as_fil_spine().ok_or_else(|| {
                Failure::with_message("Standard_ConstructionError", "mixed corner: not a FilSpine")
            })?;
            (fsp.edges(1)?.clone(), fsp.radius()?, fsp.section_law())
        };
        out.push(Stage2Contour {
            fingerprint: fingerprint_edge(&edge, vertex)?,
            radius,
            law,
        });
    }
    Ok(out)
}

/// Tests whether candidate edge `e` in `s1` matches `fp`.
fn edge_matches_fingerprint(e: &Edge, fp: &EdgeFingerprint, pt_tol: f64) -> Result<bool, Failure> {
    if BRepTool::degenerated(e)? {
        return Ok(false);
    }
    let (v1, v2) = topexp::vertices(e, false);
    let (p1, p2) = (BRepTool::pnt(&v1)?, BRepTool::pnt(&v2)?);
    if !fp.touches_vertex {
        let same_ends = (p1.distance(&fp.far_point) <= pt_tol
            && p2.distance(&fp.other_point) <= pt_tol)
            || (p2.distance(&fp.far_point) <= pt_tol && p1.distance(&fp.other_point) <= pt_tol);
        if !same_ends {
            return Ok(false);
        }
        let curve = BRepAdaptorCurve::with_edge(e)?;
        let mid = curve.value(0.5 * (curve.first_parameter()? + curve.last_parameter()?))?;
        return Ok(mid.distance(&fp.mid_point) <= pt_tol);
    }
    if !fp.is_line || BRepAdaptorCurve::with_edge(e)?.get_type()? != CurveType::Line {
        return Ok(false);
    }
    let dir = if p1.distance(&fp.far_point) <= pt_tol {
        Vector3::between(p1, p2)
    } else if p2.distance(&fp.far_point) <= pt_tol {
        Vector3::between(p2, p1)
    } else {
        return Ok(false);
    };
    if dir.magnitude() <= precision::confusion() {
        return Ok(false);
    }
    Ok(dir.normalized()?.dot(fp.dir_from_far) >= 1.0 - 1.0e-4)
}

/// Finds the surviving edge in `s1` corresponding to `fp`.
fn remap_edge(s1: &Shape, fp: &EdgeFingerprint, tol: f64) -> Result<Edge, Failure> {
    let pt_tol = tol.max(1.0e-4);
    let mut ex = Explorer::new(s1, ShapeEnum::Edge, ShapeEnum::Shape)?;
    while ex.more() {
        let e = topods::edge(ex.current())?;
        ex.next()?;
        if edge_matches_fingerprint(&e, fp, pt_tol)? {
            return Ok(e);
        }
    }
    Err(Failure::with_message(
        "Standard_NoSuchObject",
        &format!(
            "mixed corner Stage 2: could not remap edge anchored at ({:.6}, {:.6}, {:.6})",
            fp.far_point.x(),
            fp.far_point.y(),
            fp.far_point.z()
        ),
    ))
}

/// Runs Stage 2 fillets on `s1` using `builder`'s tolerance and shape settings.
pub(super) fn run_stage2(
    builder: &ChFi3dFilBuilder,
    s1: &Shape,
    contours: &[Stage2Contour],
) -> Result<Shape, Failure> {
    let mut stage2 = ChFi3dFilBuilder::new(s1, builder.get_fillet_shape(), builder.base.angular)?;
    stage2.set_section_mode(super::FilletSectionMode::RollingBall);
    stage2.base.set_params(
        builder.base.angular,
        builder.base.tolesp,
        builder.base.tol2d,
        builder.base.tolapp3d,
        builder.base.tolapp2d,
        builder.base.fleche,
    );
    stage2
        .base
        .set_continuity(builder.base.my_conti, builder.base.tolappangle);
    for spec in contours {
        let remapped = remap_edge(s1, &spec.fingerprint, builder.base.tolapp3d)?;
        stage2.add_with_radius(spec.radius, &remapped)?;
        let ic = stage2.base.contains(&remapped)?;
        if ic != 0 && !spec.law.is_circular() {
            stage2.set_section_law(spec.law.clone(), ic)?;
        }
    }
    stage2.compute()?;
    if !stage2.base.is_done() {
        return Err(Failure::new(
            "mixed corner Stage 2: filleting remaining edges failed",
        ));
    }
    let result = stage2.base.shape()?;
    if !BRepCheckAnalyzer::new(&result, true, false, false)?.is_valid()? {
        return Err(Failure::new(
            "mixed corner Stage 2: resulting solid failed BRepCheckAnalyzer",
        ));
    }
    Ok(result)
}
