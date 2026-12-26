//! Boolean-integrated face-face blend orchestration and hole-crossing recovery for
//! `ChFi3dFilBuilder` (#699):
//! - Runs the tiny-face swallowing pre-pass (`boolean_blends_swallow`) before `ChFi3d`.
//! - Recovers post-failure hole-crossing stripes (`ErrorStatus::WalkingFailure` where a
//!   `SurfData` extremity landed on an interior hole wire) using `FaceBlend::compute_over_span`.
use super::ChFi3dFilBuilder;
use super::boolean_blends_swallow::detect_swallowed_faces;
use crate::blend_func::{SECTION_LAW_DECLINE, SectionLaw};
use crate::chfi_ds::{ErrorStatus, Map, SpineHandle, StripeHandle, TypeOfConcavity, lock};
use crate::chfi3d::builder::ChFi3dBuilderOps;
use crate::chfi3d::{CANAL_ENVELOPE_DECLINE, ROLLING_BALL_DECLINE, conexfaces};
use crate::face_blend::{BallSide, FaceBlend, FaceBlendOptions, apply_region};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_tools;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{Edge, Face, Shape, Vertex, Wire};
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::gp::Point3;
use std::sync::Arc;

/// A face-face blend deferred past the primary `ChFi3d` pass and applied via boolean cut/fuse.
pub(super) struct DeferredBlend {
    pub(super) faces: [Face; 2],
    pub(super) radius: f64,
    pub(super) side: BallSide,
    pub(super) law: SectionLaw,
    pub(super) span: Option<[Point3; 2]>,
}

/// Constant-radius contour metadata extracted from a `ChFi3d` stripe.
pub(super) struct ConstantContour {
    pub(super) stripe_index: usize,
    pub(super) faces: [Face; 2],
    pub(super) radius: f64,
    pub(super) side: BallSide,
    pub(super) law: SectionLaw,
    pub(super) endpoints: [Point3; 2],
    pub(super) end_vertices: [Vertex; 2],
}

/// Spine properties extracted while holding the spine lock.
struct SpineSummary {
    radius: f64,
    side: BallSide,
    law: SectionLaw,
    edges: Vec<Edge>,
    end_vertices: [Vertex; 2],
}

/// Maps edge concavity to the rolling-ball side of the solid.
fn ball_side_for(concavity: TypeOfConcavity) -> Option<BallSide> {
    match concavity {
        TypeOfConcavity::Convex => Some(BallSide::Inside),
        TypeOfConcavity::Concave => Some(BallSide::Outside),
        _ => None,
    }
}

/// Returns the shared pair of distinct faces if every edge of `edges` bounds the same pair.
fn common_face_pair(edges: &[Edge], ef_map: &Map) -> Result<Option<[Face; 2]>, Failure> {
    let Some(first_edge) = edges.first() else {
        return Ok(None);
    };
    let (f1, f2) = conexfaces(first_edge, ef_map)?;
    if f1.is_null() || f2.is_null() || f1.is_same(&f2) {
        return Ok(None);
    }
    for edge in &edges[1..] {
        let (a, b) = conexfaces(edge, ef_map)?;
        let same = (a.is_same(&f1) && b.is_same(&f2)) || (a.is_same(&f2) && b.is_same(&f1));
        if !same {
            return Ok(None);
        }
    }
    Ok(Some([f1, f2]))
}

/// Reads constant-radius, concavity, law, edges, and end vertices from `spine`.
fn read_spine_summary(spine: &SpineHandle) -> Result<Option<SpineSummary>, Failure> {
    let guard = lock(spine);
    let Some(fsp) = guard.as_fil_spine() else {
        return Ok(None);
    };
    if fsp.nb_edges() < 1 || !fsp.is_constant() {
        return Ok(None);
    }
    let radius = fsp.radius()?;
    if !radius.is_finite() || radius <= 0. {
        return Ok(None);
    }
    let Some(side) = ball_side_for(fsp.get_type_of_concavity()) else {
        return Ok(None);
    };
    let (v_first, v_last) = (fsp.first_vertex()?, fsp.last_vertex()?);
    if fsp.setback(&v_first).is_some() || fsp.setback(&v_last).is_some() {
        return Ok(None);
    }
    let edges: Vec<Edge> = (1..=fsp.nb_edges())
        .map(|i| fsp.edges(i).cloned())
        .collect::<Result<_, _>>()?;
    Ok(Some(SpineSummary {
        radius,
        side,
        law: fsp.section_law(),
        edges,
        end_vertices: [v_first, v_last],
    }))
}

/// Extracts metadata for a constant-radius contour without setbacks on one face pair.
pub(super) fn extract_constant_contour(
    builder: &ChFi3dFilBuilder,
    stripe_index: usize,
    stripe: &StripeHandle,
) -> Result<Option<ConstantContour>, Failure> {
    let Some(spine) = lock(stripe).spine().cloned() else {
        return Ok(None);
    };
    let Some(summary) = read_spine_summary(&spine)? else {
        return Ok(None);
    };
    let Some(faces) = common_face_pair(&summary.edges, &builder.base.my_ef_map)? else {
        return Ok(None);
    };
    let endpoints = [
        BRepTool::pnt(&summary.end_vertices[0])?,
        BRepTool::pnt(&summary.end_vertices[1])?,
    ];
    Ok(Some(ConstantContour {
        stripe_index,
        faces,
        radius: summary.radius,
        side: summary.side,
        law: summary.law,
        endpoints,
        end_vertices: summary.end_vertices,
    }))
}

/// Counts wires on `face`.
fn wire_count(face: &Face) -> Result<usize, Failure> {
    let mut count = 0;
    let mut ex = Explorer::new(face.as_ref(), ShapeEnum::Wire, ShapeEnum::Shape)?;
    while ex.more() {
        count += 1;
        ex.next()?;
    }
    Ok(count)
}

/// Whether `wire` contains `edge`.
fn wire_contains_edge(wire: &Wire, edge: &Edge) -> Result<bool, Failure> {
    let mut ex = Explorer::new(wire.as_ref(), ShapeEnum::Edge, ShapeEnum::Shape)?;
    while ex.more() {
        if ex.current().is_same(edge.as_ref()) {
            return Ok(true);
        }
        ex.next()?;
    }
    Ok(false)
}

/// Whether `edge` belongs to an interior (non-outer) wire of `face`.
fn is_interior_wire_edge(face: &Face, edge: &Edge) -> Result<bool, Failure> {
    if wire_count(face)? <= 1 {
        return Ok(false);
    }
    let outer = brep_tools::outer_wire(face)?;
    if wire_contains_edge(&outer, edge)? {
        return Ok(false);
    }
    let mut ex = Explorer::new(face.as_ref(), ShapeEnum::Edge, ShapeEnum::Shape)?;
    while ex.more() {
        if ex.current().is_same(edge.as_ref()) {
            return Ok(true);
        }
        ex.next()?;
    }
    Ok(false)
}

/// Collects the arcs referenced by the four extremity common points of `sd`.
fn surf_data_arcs(sd: &crate::chfi_ds::SurfDataHandle) -> Vec<Edge> {
    let g = lock(sd);
    [(true, 1), (false, 1), (true, 2), (false, 2)]
        .into_iter()
        .filter_map(|(first, ons)| {
            let cp = g.vertex(first, ons);
            cp.is_on_arc().then(|| cp.arc().ok().cloned()).flatten()
        })
        .collect()
}

/// Whether any `SurfData` extremity on `stripe` hit an interior hole wire on `faces`.
fn stripe_hit_hole_wire(stripe: &StripeHandle, faces: &[Face; 2]) -> Result<bool, Failure> {
    let Some(seq_handle) = lock(stripe).set_of_surf_data().cloned() else {
        return Ok(false);
    };
    let seq = lock(&seq_handle).clone();
    for sd in &seq {
        for arc in &surf_data_arcs(sd) {
            if is_interior_wire_edge(&faces[0], arc)? || is_interior_wire_edge(&faces[1], arc)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Recovered stripes paired with their span-bounded face-blend descriptors.
type HoleRecovery = (Vec<StripeHandle>, Vec<DeferredBlend>);

/// Checks if every failed stripe in `badstripes` failed due to crossing an interior hole
/// wire on one of its support faces, returning the recovered stripes and deferred spans.
fn detect_hole_crossing(builder: &ChFi3dFilBuilder) -> Result<Option<HoleRecovery>, Failure> {
    if builder.base.badstripes.is_empty() {
        return Ok(None);
    }
    let mut recovered_stripes = Vec::new();
    let mut blends = Vec::new();
    for bad in &builder.base.badstripes {
        let Some(idx) = builder
            .base
            .my_list_stripe
            .iter()
            .position(|s| Arc::ptr_eq(s, bad))
        else {
            return Ok(None);
        };
        let Some(spine) = lock(bad).spine().cloned() else {
            return Ok(None);
        };
        if lock(&spine).error_status() != ErrorStatus::WalkingFailure {
            return Ok(None);
        }
        let Some(c) = extract_constant_contour(builder, idx, bad)? else {
            return Ok(None);
        };
        if wire_count(&c.faces[0])? <= 1 && wire_count(&c.faces[1])? <= 1 {
            return Ok(None);
        }
        if !stripe_hit_hole_wire(bad, &c.faces)? {
            return Ok(None);
        }
        recovered_stripes.push(bad.clone());
        blends.push(DeferredBlend {
            faces: c.faces,
            radius: c.radius,
            side: c.side,
            law: c.law,
            span: Some(c.endpoints),
        });
    }
    Ok(Some((recovered_stripes, blends)))
}

/// Applies all `deferred` blends sequentially to `start_solid`.
fn apply_deferred_blends(
    builder: &ChFi3dFilBuilder,
    start_solid: Shape,
    deferred: &[DeferredBlend],
) -> Result<Shape, Failure> {
    let mut current = start_solid;
    for item in deferred {
        let opts = FaceBlendOptions {
            law: item.law.clone(),
            continuity: builder.base.my_conti,
            side: item.side,
            ..FaceBlendOptions::default()
        };
        let tol3d = opts.tol3d;
        let blend = match item.span {
            Some(span) => FaceBlend::compute_over_span(
                &item.faces[0],
                &item.faces[1],
                item.radius,
                span,
                opts,
            )?,
            None => FaceBlend::compute(&item.faces[0], &item.faces[1], item.radius, opts)?,
        };
        let tol = blend.tolerance().max(tol3d);
        current = apply_region(
            &current,
            &blend,
            [&item.faces[0], &item.faces[1]],
            item.radius,
            item.side,
            tol,
        )?;
    }
    Ok(current)
}

/// Removes stripes whose indices are in `removed`, preserving order of the remaining ones.
fn filter_out_indices(stripes: &[StripeHandle], removed: &[usize]) -> Vec<StripeHandle> {
    stripes
        .iter()
        .enumerate()
        .filter(|(idx, _)| !removed.contains(idx))
        .map(|(_, s)| s.clone())
        .collect()
}

/// Removes stripes matching `removed` by `Arc::ptr_eq`, preserving order.
fn filter_out_stripes(stripes: &[StripeHandle], removed: &[StripeHandle]) -> Vec<StripeHandle> {
    stripes
        .iter()
        .filter(|s| !removed.iter().any(|r| Arc::ptr_eq(s, r)))
        .cloned()
        .collect()
}

impl ChFi3dFilBuilder {
    /// Finalizes the builder result after boolean-integrated blends succeed.
    fn finish_boolean_blends(&mut self, original_stripes: Vec<StripeHandle>, result: Shape) {
        self.base.my_list_stripe = original_stripes;
        self.base.my_shape_result = result;
        self.base.done = true;
        self.base.hasresult = false;
        self.base.badstripes.clear();
        self.base.badvertices.clear();
    }

    /// Re-runs `ChFi3d` on non-hole stripes when a subset of stripes failed on hole wires;
    /// returns `Ok(true)` if the non-hole subset succeeded (or was empty).
    fn recover_hole_stripes(&mut self, deferred: &mut Vec<DeferredBlend>) -> Result<bool, Failure> {
        let Some((hole_stripes, hole_blends)) = detect_hole_crossing(self)? else {
            return Ok(self.base.done);
        };
        let remaining = filter_out_stripes(&self.base.my_list_stripe, &hole_stripes);
        if remaining.is_empty() {
            self.base.my_list_stripe.clear();
            deferred.extend(hole_blends);
            return Ok(true);
        }
        self.base.my_list_stripe = remaining;
        (self as &mut dyn ChFi3dBuilderOps).compute()?;
        if !self.base.done {
            return Ok(false);
        }
        deferred.extend(hole_blends);
        Ok(true)
    }

    /// Runs `ChFi3d` with pre-pass tiny-face swallowing and post-failure hole-crossing
    /// recovery (#699).
    pub(super) fn compute_with_boolean_blends(&mut self) -> Result<(), Failure> {
        if self.base.my_list_stripe.is_empty() {
            return (self as &mut dyn ChFi3dBuilderOps).compute();
        }
        let original_stripes = self.base.my_list_stripe.clone();
        let (swallowed_indices, mut deferred) = detect_swallowed_faces(self)?;
        let had_swallowed = !deferred.is_empty();
        if !swallowed_indices.is_empty() {
            self.base.my_list_stripe = filter_out_indices(&original_stripes, &swallowed_indices);
        }
        if !self.base.my_list_stripe.is_empty() {
            (self as &mut dyn ChFi3dBuilderOps).compute()?;
            if !self.recover_hole_stripes(&mut deferred)? {
                self.base.my_list_stripe = original_stripes;
                return Ok(());
            }
        }
        if deferred.is_empty() {
            self.base.my_list_stripe = original_stripes;
            return Ok(());
        }
        let start_solid = if !self.base.my_list_stripe.is_empty() {
            self.base.my_shape_result.clone()
        } else {
            self.base.my_shape.clone()
        };
        match apply_deferred_blends(self, start_solid, &deferred) {
            Ok(result) => {
                self.finish_boolean_blends(original_stripes, result);
                Ok(())
            }
            Err(err)
                if matches!(
                    err.exception_type(),
                    SECTION_LAW_DECLINE | CANAL_ENVELOPE_DECLINE | ROLLING_BALL_DECLINE
                ) =>
            {
                self.base.my_list_stripe = original_stripes;
                Err(err)
            }
            Err(_) if had_swallowed => {
                self.base.my_list_stripe = original_stripes;
                (self as &mut dyn ChFi3dBuilderOps).compute()
            }
            Err(_) => {
                self.base.my_list_stripe = original_stripes;
                self.base.done = false;
                Ok(())
            }
        }
    }
}
