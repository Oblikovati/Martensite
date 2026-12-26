//! Alternating mixed-concavity corners (#699), such as the 6-edge teddy-bear saddle
//! where three convex and three concave edges meet alternately at a vertex.
//!
//! When all six alternating edges are filleted in a single call, the default
//! [`MixedCornerOrder::Decline`] refuses ambiguous equal-radius teddy-bear saddles
//! (and any explicit `Decline` refuses every alternating 6-edge mixed vertex) instead
//! of silently emitting a non-rolling-ball single-patch surface. Selecting
//! [`MixedCornerOrder::ConvexFirst`] or [`MixedCornerOrder::ConcaveFirst`] performs a
//! two-stage exact rolling-ball build: Stage 1 miters the first three same-concavity
//! cylinders (`mixed_corner_miter`); Stage 2 remaps and fillets the remaining edges,
//! chaining onto the miter ellipses and closing the 3-valent corner with a sphere.
use super::mixed_corner_miter::{build_stage1_miter, collect_stage2_contours, run_stage2};
use crate::chfi_ds::{TypeOfConcavity, lock};
use crate::chfi3d::builder::spine_of;
use crate::chfi3d::{
    ChFi3dFilBuilder, cherche_bords_libres, cherche_element, cherche_face1, define_connect_type,
    edge_common_faces,
};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::{BRepAdaptorCurve, BRepAdaptorSurface};
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Edge, Face, Shape, Vertex};
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::geom_abs::{CurveType, SurfaceType};
use martensite_tkmath::gp::Point3;

/// The failure kind name returned when a mixed alternating corner is declined because
/// no fillet order (`ConvexFirst` or `ConcaveFirst`) was selected (#699).
pub const MIXED_CORNER_DECLINE: &str = "ChFi3d_MixedCornerDecline";

/// Minimum `radius / edge_length` ratio at which implicit default `Decline` refuses an
/// equal-radius alternating 6-edge saddle, preserving legacy small-radius OCCT plate
/// cases (`r / L = 0.1`) while declining teddy-bear saddles (`r / L = 0.5`).
const IMPLICIT_DECLINE_MIN_RATIO: f64 = 0.4;

/// Resolution order at a vertex where alternating convex and concave filleted edges meet
/// (such as a 6-edge teddy-bear saddle corner) (#699).
///
/// ```
/// use martensite_tkfillet::chfi3d::MixedCornerOrder;
/// assert_eq!(MixedCornerOrder::default(), MixedCornerOrder::Decline);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MixedCornerOrder {
    /// Decline ambiguous alternating mixed-concavity corners instead of emitting a
    /// non-rolling-ball single-patch corner.
    #[default]
    Decline,
    /// Fillet convex edges first (mitering at alternating vertices), then concave.
    ConvexFirst,
    /// Fillet concave edges first (mitering at alternating vertices), then convex.
    ConcaveFirst,
}

/// One edge in the 6-edge cyclic ring around a saddle vertex.
pub(super) struct RingEdge {
    pub edge: Edge,
    pub faces: [Face; 2],
    pub concavity: TypeOfConcavity,
    pub length: f64,
    pub stripe_index: Option<i32>,
    pub radius: Option<f64>,
}

/// Action chosen for a detected alternating 6-edge vertex.
enum MixedCornerAction {
    Decline(Point3),
    TwoStage {
        vertex: Vertex,
        first_concavity: TypeOfConcavity,
        ring: Vec<RingEdge>,
    },
    SingleMiter {
        vertex: Vertex,
        concavity: TypeOfConcavity,
        active: Vec<RingEdge>,
    },
}

/// Builds a mixed-corner decline error with offending vertex and expected order values.
fn mixed_corner_decline(point: Point3) -> Failure {
    Failure::with_message(
        MIXED_CORNER_DECLINE,
        &format!(
            "mixed alternating 6-edge corner at ({:.6}, {:.6}, {:.6}) with order = MixedCornerOrder::Decline, expected MixedCornerOrder::ConvexFirst or MixedCornerOrder::ConcaveFirst",
            point.x(),
            point.y(),
            point.z()
        ),
    )
}

/// The vertex of `edge` opposite `v` (Standard_ConstructionError when `v` is not on `edge`).
pub(super) fn opposite_vertex(edge: &Edge, v: &Vertex) -> Result<Vertex, Failure> {
    let (v1, v2) = topexp::vertices(edge, false);
    if v1.is_same(v) {
        return Ok(v2);
    }
    if v2.is_same(v) {
        return Ok(v1);
    }
    Err(Failure::with_message(
        "Standard_ConstructionError",
        "mixed corner: vertex does not bound incident edge, expected an endpoint of the edge",
    ))
}

/// Distinct non-degenerated edges meeting at `v`.
fn incident_edges(builder: &ChFi3dFilBuilder, v: &Vertex) -> Result<Vec<Edge>, Failure> {
    let mut edges: Vec<Edge> = Vec::new();
    for s in builder.base.my_ve_map.find_from_key(v.as_ref())?.iter() {
        let e = topods::edge(s)?;
        if !BRepTool::degenerated(&e)? && !edges.iter().any(|k| k.is_same(&e)) {
            edges.push(e);
        }
    }
    Ok(edges)
}

/// Advances one step around `v` from `(e_cur, f_cur)` to the next edge and face.
fn step_ring(
    builder: &ChFi3dFilBuilder,
    v: &Vertex,
    e_cur: &Edge,
    f_cur: &Face,
) -> Result<Option<(Edge, Face)>, Failure> {
    let (mut e_next, mut v_tmp) = (Edge::default(), Vertex::default());
    if cherche_element(v, e_cur, f_cur, &mut e_next, &mut v_tmp).is_err() {
        return Ok(None);
    }
    let mut f_next = Face::default();
    let ef = builder.base.my_ef_map.find_from_key(e_next.as_ref())?;
    if cherche_face1(ef, f_cur, &mut f_next).is_err() {
        return Ok(None);
    }
    Ok(Some((e_next, f_next)))
}

/// Cyclic sequence of edges and adjacent faces around a closed vertex fan.
type VertexRing = (Vec<Edge>, Vec<Face>);

/// Walks the 6-edge cyclic fan around `v`; returns None when `v` is not a closed 6-fan.
fn walk_six_ring(builder: &ChFi3dFilBuilder, v: &Vertex) -> Result<Option<VertexRing>, Failure> {
    if cherche_bords_libres(&builder.base.my_ve_map, v)?.0 {
        return Ok(None);
    }
    let edges = incident_edges(builder, v)?;
    if edges.len() != 6 {
        return Ok(None);
    }
    let e0 = edges[0].clone();
    let (f_prev, mut f_cur) =
        edge_common_faces(builder.base.my_ef_map.find_from_key(e0.as_ref())?)?;
    if f_prev.is_same(&f_cur) {
        return Ok(None);
    }
    let (mut ring_edges, mut ring_faces) = (vec![e0.clone()], vec![f_cur.clone()]);
    let mut e_cur = e0;
    for _ in 1..6 {
        let Some((e_next, f_next)) = step_ring(builder, v, &e_cur, &f_cur)? else {
            return Ok(None);
        };
        if ring_edges.iter().any(|k| k.is_same(&e_next)) {
            return Ok(None);
        }
        ring_edges.push(e_next.clone());
        ring_faces.push(f_next.clone());
        (e_cur, f_cur) = (e_next, f_next);
    }
    Ok(f_cur.is_same(&f_prev).then_some((ring_edges, ring_faces)))
}

/// Constant circular fillet radius for edge `e` when it is a single-edge contour without setback.
fn single_edge_constant_radius(
    builder: &ChFi3dFilBuilder,
    e: &Edge,
    v: &Vertex,
) -> Result<Option<(i32, f64)>, Failure> {
    let ic = builder.base.contains(e)?;
    if ic == 0 {
        return Ok(None);
    }
    let Some(sp) = builder.base.value(ic)? else {
        return Ok(None);
    };
    let g = lock(&sp);
    let Some(fsp) = g.as_fil_spine() else {
        return Ok(None);
    };
    if fsp.nb_edges() != 1 || !fsp.is_constant() || !fsp.section_law().is_circular() {
        return Ok(None);
    }
    if fsp.setback(v).is_some() {
        return Ok(None);
    }
    let r = fsp.radius()?;
    Ok((r > 0.).then_some((ic, r)))
}

/// Inspects one ring edge and its two planar faces; returns None if non-planar or curved.
fn build_ring_edge(
    builder: &ChFi3dFilBuilder,
    v: &Vertex,
    pv: Point3,
    edge: &Edge,
    faces: [Face; 2],
) -> Result<Option<RingEdge>, Failure> {
    if BRepAdaptorSurface::with_face(&faces[1], true)?.get_type()? != SurfaceType::Plane {
        return Ok(None);
    }
    if BRepAdaptorCurve::with_edge(edge)?.get_type()? != CurveType::Line {
        return Ok(None);
    }
    let conc = define_connect_type(edge, &faces[0], &faces[1], 1.0e-5, false)?;
    if !matches!(conc, TypeOfConcavity::Convex | TypeOfConcavity::Concave) {
        return Ok(None);
    }
    let other = opposite_vertex(edge, v)?;
    let length = pv.distance(&BRepTool::pnt(&other)?);
    let stripe_info = single_edge_constant_radius(builder, edge, v)?;
    Ok(Some(RingEdge {
        edge: edge.clone(),
        faces,
        concavity: conc,
        length,
        stripe_index: stripe_info.map(|(ic, _)| ic),
        radius: stripe_info.map(|(_, r)| r),
    }))
}

/// Builds the classified 6-edge alternating planar ring at `v`, or None if it does not match.
fn classify_ring(builder: &ChFi3dFilBuilder, v: &Vertex) -> Result<Option<Vec<RingEdge>>, Failure> {
    let Some((ring_edges, ring_faces)) = walk_six_ring(builder, v)? else {
        return Ok(None);
    };
    let pv = BRepTool::pnt(v)?;
    let mut out = Vec::with_capacity(6);
    for k in 0..6 {
        let faces = [ring_faces[(k + 5) % 6].clone(), ring_faces[k].clone()];
        let Some(re) = build_ring_edge(builder, v, pv, &ring_edges[k], faces)? else {
            return Ok(None);
        };
        out.push(re);
    }
    for k in 0..6 {
        if out[k].concavity == out[(k + 1) % 6].concavity {
            return Ok(None);
        }
    }
    Ok(Some(out))
}

/// Whether implicit default `Decline` should refuse this all-6-filleted alternating ring.
fn should_decline_implicitly(ring: &[RingEdge], tol: f64) -> bool {
    let (mut r_min, mut r_max, mut l_min) = (f64::INFINITY, 0.0_f64, f64::INFINITY);
    for re in ring {
        let Some(r) = re.radius else {
            return false;
        };
        r_min = r_min.min(r);
        r_max = r_max.max(r);
        l_min = l_min.min(re.length);
    }
    (r_max - r_min) <= tol && l_min > 0. && r_min >= IMPLICIT_DECLINE_MIN_RATIO * l_min
}

/// Selects the action when all 6 alternating edges at `v` are filleted.
fn classify_all_six(
    builder: &ChFi3dFilBuilder,
    v: &Vertex,
    ring: Vec<RingEdge>,
) -> Result<Option<MixedCornerAction>, Failure> {
    match builder.mixed_corner_order {
        MixedCornerOrder::Decline => {
            if builder.mixed_corner_order_explicit
                || should_decline_implicitly(&ring, builder.base.tolapp3d)
            {
                return Ok(Some(MixedCornerAction::Decline(BRepTool::pnt(v)?)));
            }
            Ok(None)
        }
        MixedCornerOrder::ConvexFirst => Ok(Some(MixedCornerAction::TwoStage {
            vertex: v.clone(),
            first_concavity: TypeOfConcavity::Convex,
            ring,
        })),
        MixedCornerOrder::ConcaveFirst => Ok(Some(MixedCornerAction::TwoStage {
            vertex: v.clone(),
            first_concavity: TypeOfConcavity::Concave,
            ring,
        })),
    }
}

/// Filters `ring` to the three edges with `concavity`.
fn take_by_concavity(ring: Vec<RingEdge>, concavity: TypeOfConcavity) -> Vec<RingEdge> {
    ring.into_iter()
        .filter(|e| e.concavity == concavity)
        .collect()
}

/// Decides what mixed-corner action (if any) applies to vertex `v`.
fn classify_vertex(
    builder: &ChFi3dFilBuilder,
    v: &Vertex,
) -> Result<Option<MixedCornerAction>, Failure> {
    let Some(ring) = classify_ring(builder, v)? else {
        return Ok(None);
    };
    let n_conv = ring
        .iter()
        .filter(|e| e.concavity == TypeOfConcavity::Convex && e.stripe_index.is_some())
        .count();
    let n_conc = ring
        .iter()
        .filter(|e| e.concavity == TypeOfConcavity::Concave && e.stripe_index.is_some())
        .count();
    if n_conv == 3 && n_conc == 3 {
        return classify_all_six(builder, v, ring);
    }
    if n_conv == 3 && n_conc == 0 {
        let active = take_by_concavity(ring, TypeOfConcavity::Convex);
        return Ok(Some(MixedCornerAction::SingleMiter {
            vertex: v.clone(),
            concavity: TypeOfConcavity::Convex,
            active,
        }));
    }
    if n_conc == 3 && n_conv == 0 {
        let active = take_by_concavity(ring, TypeOfConcavity::Concave);
        return Ok(Some(MixedCornerAction::SingleMiter {
            vertex: v.clone(),
            concavity: TypeOfConcavity::Concave,
            active,
        }));
    }
    Ok(None)
}

/// Scans requested contour endpoint vertices for an alternating 6-edge saddle vertex.
fn detect_mixed_corner(builder: &ChFi3dFilBuilder) -> Result<Option<MixedCornerAction>, Failure> {
    if !Explorer::new(&builder.base.my_shape, ShapeEnum::Solid, ShapeEnum::Shape)?.more() {
        return Ok(None);
    }
    let mut candidates: Vec<Vertex> = Vec::new();
    for st in &builder.base.my_list_stripe {
        let sp = spine_of(st)?;
        let (v1, v2) = {
            let g = lock(&sp);
            (g.first_vertex()?, g.last_vertex()?)
        };
        for v in [v1, v2] {
            if !candidates.iter().any(|k| k.is_same(&v)) {
                candidates.push(v);
            }
        }
    }
    for v in &candidates {
        if let Some(action) = classify_vertex(builder, v)? {
            return Ok(Some(action));
        }
    }
    Ok(None)
}

impl ChFi3dFilBuilder {
    /// Stores a completed mixed-corner solid on the builder base.
    fn finish_mixed_corner(&mut self, result: Shape) {
        self.base.badstripes.clear();
        self.base.badvertices.clear();
        self.base.hasresult = false;
        self.base.my_shape_result = result;
        self.base.done = true;
    }

    /// Checks whether the requested contours form an alternating 6-edge mixed corner and
    /// handles `Decline`, `SingleMiter` (Stage 1), or `TwoStage` (`ConvexFirst` /
    /// `ConcaveFirst`). Returns `Ok(true)` when handled, `Ok(false)` for standard ChFi3d.
    pub(crate) fn try_compute_mixed_corner(&mut self) -> Result<bool, Failure> {
        if self.base.my_list_stripe.is_empty() {
            return Ok(false);
        }
        let Some(action) = detect_mixed_corner(self)? else {
            return Ok(false);
        };
        match action {
            MixedCornerAction::Decline(pt) => {
                self.base.done = false;
                self.base.hasresult = false;
                Err(mixed_corner_decline(pt))
            }
            MixedCornerAction::SingleMiter {
                vertex,
                concavity,
                active,
            } => {
                let stage1_ids: Vec<i32> = active.iter().filter_map(|e| e.stripe_index).collect();
                let remaining = collect_stage2_contours(self, &vertex, &stage1_ids)?;
                let s1 = build_stage1_miter(&self.base.my_shape, &vertex, concavity, &active)?;
                let final_shape = if remaining.is_empty() {
                    s1
                } else {
                    run_stage2(self, &s1, &remaining)?
                };
                self.finish_mixed_corner(final_shape);
                Ok(true)
            }
            MixedCornerAction::TwoStage {
                vertex,
                first_concavity,
                ring,
            } => {
                let active = take_by_concavity(ring, first_concavity);
                let stage1_ids: Vec<i32> = active.iter().filter_map(|e| e.stripe_index).collect();
                let stage2_contours = collect_stage2_contours(self, &vertex, &stage1_ids)?;
                let s1 =
                    build_stage1_miter(&self.base.my_shape, &vertex, first_concavity, &active)?;
                let s2 = run_stage2(self, &s1, &stage2_contours)?;
                self.finish_mixed_corner(s2);
                Ok(true)
            }
        }
    }
}
