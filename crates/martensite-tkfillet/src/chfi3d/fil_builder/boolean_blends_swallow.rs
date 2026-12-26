//! Tiny-face swallowing pre-pass for `ChFi3dFilBuilder` (#699): when adjacent
//! same-convexity contours of equal radius share an intermediate face completely enclosed
//! by the rolling-ball blend between their two outer faces, collapse them into one
//! deferred face-face blend between those outer faces.
use super::ChFi3dFilBuilder;
use super::boolean_blends::{DeferredBlend, extract_constant_contour};
use crate::blend_func::SectionLaw;
use crate::chfi_ds::{StripeHandle, lock};
use crate::face_blend::BallSide;
use crate::face_blend::guide::{FaceBlendGuide, NormalSide, project_onto_curve, surface_normal_at};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::{BRepAdaptorCurve, BRepAdaptorSurface};
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Face, Vertex};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::geom::GeomSurface;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::gp::{Point3, Vector3};

/// Active candidate group during transitive tiny-face swallowing collapse.
struct SwallowGroup {
    faces: [Face; 2],
    radius: f64,
    side: BallSide,
    law: SectionLaw,
    stripe_indices: Vec<usize>,
    swallowed_faces: Vec<Face>,
    spans: Vec<[Point3; 2]>,
    end_vertices: Vec<Vertex>,
}

/// Geometric context for checking whether a sample point on an intermediate face is swallowed.
struct SwallowContext<'a> {
    outer_faces: [&'a Face; 2],
    guide: &'a FaceBlendGuide,
    radius: f64,
    side: BallSide,
    tol: f64,
}

/// If `a` and `b` share exactly one face and their other two faces are distinct, returns
/// `(shared_mid_face, [outer_a, outer_b])`.
fn shared_face_and_outers(a: &[Face; 2], b: &[Face; 2]) -> Option<(Face, [Face; 2])> {
    let pairs = [(0, 1, 0, 1), (0, 1, 1, 0), (1, 0, 0, 1), (1, 0, 1, 0)];
    let mut found: Option<(Face, [Face; 2])> = None;
    for (am, ao, bm, bo) in pairs {
        if !a[am].is_same(&b[bm]) {
            continue;
        }
        if found.is_some() || a[ao].is_same(&b[bo]) {
            return None;
        }
        found = Some((a[am].clone(), [a[ao].clone(), b[bo].clone()]));
    }
    found
}

/// Collects vertex, non-degenerate edge midpoint, and UV-center sample points on `face`.
fn face_sample_points(face: &Face) -> Result<Vec<Point3>, Failure> {
    let mut points = Vec::new();
    let mut ex_v = Explorer::new(face.as_ref(), ShapeEnum::Vertex, ShapeEnum::Shape)?;
    while ex_v.more() {
        points.push(BRepTool::pnt(&topods::vertex(ex_v.current())?)?);
        ex_v.next()?;
    }
    let mut ex_e = Explorer::new(face.as_ref(), ShapeEnum::Edge, ShapeEnum::Shape)?;
    while ex_e.more() {
        let edge = topods::edge(ex_e.current())?;
        ex_e.next()?;
        if BRepTool::degenerated(&edge)? {
            continue;
        }
        let adaptor = BRepAdaptorCurve::with_edge(&edge)?;
        let mid = 0.5 * (adaptor.first_parameter()? + adaptor.last_parameter()?);
        points.push(adaptor.value(mid)?);
    }
    let surf = BRepAdaptorSurface::with_face(face, true)?;
    let u_mid = 0.5 * (surf.first_u_parameter()? + surf.last_u_parameter()?);
    let v_mid = 0.5 * (surf.first_v_parameter()? + surf.last_v_parameter()?);
    points.push(surf.value(u_mid, v_mid)?);
    Ok(points)
}

/// Unit normal of `face` at the foot of `point`, oriented toward the rolling-ball side.
fn unit_normal_toward_ball(
    face: &Face,
    base: &Handle<dyn GeomSurface>,
    index: usize,
    point: Point3,
    side: BallSide,
) -> Option<Vector3> {
    let mut n = surface_normal_at(base, index, point, NormalSide::for_face(face, side)).ok()?;
    if n.magnitude() <= precision::confusion() {
        return None;
    }
    n.normalize().ok()?;
    Some(n)
}

/// Whether sample point `q` on `mid_face` lies inside the corner spandrel of `ctx.guide`
/// and clear of the rolling ball on the corner side.
fn point_is_swallowed(
    q: Point3,
    mid_face: &Face,
    mid_base: &Handle<dyn GeomSurface>,
    ctx: &SwallowContext<'_>,
) -> Result<bool, Failure> {
    let Some((t, dist)) = project_onto_curve(&ctx.guide.curve, q)? else {
        return Ok(false);
    };
    let range_tol = ctx.tol.max(1e-3 * ctx.radius);
    if t < ctx.guide.range.0 - range_tol || t > ctx.guide.range.1 + range_tol {
        return Ok(false);
    }
    if dist < ctx.radius - ctx.tol {
        return Ok(false);
    }
    let Some(curve) = ctx.guide.curve.get() else {
        return Ok(false);
    };
    let center = curve.value(t)?;
    let Some(n_mid) = unit_normal_toward_ball(mid_face, mid_base, 0, q, ctx.side) else {
        return Ok(false);
    };
    let to_center = Vector3::between(q, center);
    if to_center.dot(n_mid) < ctx.radius - ctx.tol {
        return Ok(false);
    }
    let Some(n0) =
        unit_normal_toward_ball(ctx.outer_faces[0], &ctx.guide.bases[0], 0, center, ctx.side)
    else {
        return Ok(false);
    };
    let Some(n1) =
        unit_normal_toward_ball(ctx.outer_faces[1], &ctx.guide.bases[1], 1, center, ctx.side)
    else {
        return Ok(false);
    };
    Ok(to_center.dot(n0) <= ctx.radius + ctx.tol && to_center.dot(n1) <= ctx.radius + ctx.tol)
}

/// Whether every sample point of `mid_face` is geometrically swallowed by `ctx`.
fn face_is_swallowed(mid_face: &Face, ctx: &SwallowContext<'_>) -> Result<bool, Failure> {
    let mid_base = BRepTool::surface(mid_face)?;
    let samples = face_sample_points(mid_face)?;
    if samples.is_empty() {
        return Ok(false);
    }
    for q in samples {
        if !point_is_swallowed(q, mid_face, &mid_base, ctx)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether the projected endpoints of a contour match `guide.range` within `tol`.
fn span_matches_guide(
    guide: &FaceBlendGuide,
    endpoints: [Point3; 2],
    tol: f64,
) -> Result<bool, Failure> {
    let Some((t0, _)) = project_onto_curve(&guide.curve, endpoints[0])? else {
        return Ok(false);
    };
    let Some((t1, _)) = project_onto_curve(&guide.curve, endpoints[1])? else {
        return Ok(false);
    };
    let (lo, hi) = if t0 <= t1 { (t0, t1) } else { (t1, t0) };
    Ok((lo - guide.range.0).abs() <= tol && (hi - guide.range.1).abs() <= tol)
}

/// Minimum paired endpoint separation between two contour spans.
fn paired_span_separation(a: [Point3; 2], b: [Point3; 2]) -> f64 {
    let direct = a[0].distance(&b[0]).max(a[1].distance(&b[1]));
    let flipped = a[0].distance(&b[1]).max(a[1].distance(&b[0]));
    direct.min(flipped)
}

/// Checks whether two compatible groups can collapse across their shared face into one
/// outer rolling-ball blend.
fn can_merge_groups(
    a: &SwallowGroup,
    b: &SwallowGroup,
    tol: f64,
) -> Result<Option<(Face, [Face; 2])>, Failure> {
    if a.side != b.side || a.law != b.law || (a.radius - b.radius).abs() > tol {
        return Ok(None);
    }
    if shares_vertex(&a.end_vertices, &b.end_vertices) {
        return Ok(None);
    }
    let Some((mid_face, outers)) = shared_face_and_outers(&a.faces, &b.faces) else {
        return Ok(None);
    };
    let max_width = 2.0 * a.radius + tol;
    let close_spans = a.spans.iter().any(|&sa| {
        b.spans
            .iter()
            .any(|&sb| paired_span_separation(sa, sb) <= max_width)
    });
    if !close_spans {
        return Ok(None);
    }
    let Ok(guide) = FaceBlendGuide::compute(&outers[0], &outers[1], a.radius, a.side) else {
        return Ok(None);
    };
    let span_tol = tol.max(1e-3 * a.radius);
    for &endpoints in a.spans.iter().chain(&b.spans) {
        if !span_matches_guide(&guide, endpoints, span_tol)? {
            return Ok(None);
        }
    }
    let ctx = SwallowContext {
        outer_faces: [&outers[0], &outers[1]],
        guide: &guide,
        radius: a.radius,
        side: a.side,
        tol,
    };
    let check_faces = std::iter::once(&mid_face)
        .chain(&a.swallowed_faces)
        .chain(&b.swallowed_faces);
    for face in check_faces {
        if !face_is_swallowed(face, &ctx)? {
            return Ok(None);
        }
    }
    Ok(Some((mid_face, outers)))
}

/// Attempts one pairwise collapse among `groups`; returns `true` when two groups merged.
fn merge_one_pair(groups: &mut Vec<SwallowGroup>, tol: f64) -> Result<bool, Failure> {
    for i in 0..groups.len() {
        for j in (i + 1)..groups.len() {
            let Some((mid_face, outers)) = can_merge_groups(&groups[i], &groups[j], tol)? else {
                continue;
            };
            let right = groups.remove(j);
            let left = &mut groups[i];
            left.faces = outers;
            left.swallowed_faces.push(mid_face);
            left.swallowed_faces.extend(right.swallowed_faces);
            left.stripe_indices.extend(right.stripe_indices);
            left.spans.extend(right.spans);
            left.end_vertices.extend(right.end_vertices);
            return Ok(true);
        }
    }
    Ok(false)
}

/// End vertices of all contours whose indices are not in `excluded`.
fn unswallowed_end_vertices(
    stripes: &[StripeHandle],
    excluded: &[usize],
) -> Result<Vec<Vertex>, Failure> {
    let mut vertices = Vec::new();
    for (idx, stripe) in stripes.iter().enumerate() {
        if excluded.contains(&idx) {
            continue;
        }
        let Some(spine) = lock(stripe).spine().cloned() else {
            continue;
        };
        let guard = lock(&spine);
        vertices.push(guard.first_vertex()?);
        vertices.push(guard.last_vertex()?);
    }
    Ok(vertices)
}

/// Whether any vertex in `group` coincides with a vertex in `other`.
fn shares_vertex(group: &[Vertex], other: &[Vertex]) -> bool {
    group.iter().any(|v| other.iter().any(|u| v.is_same(u)))
}

/// Seeds initial singleton swallowing groups from eligible constant-radius contours.
fn initial_groups(builder: &ChFi3dFilBuilder) -> Result<Vec<SwallowGroup>, Failure> {
    let mut groups = Vec::new();
    for (idx, stripe) in builder.base.my_list_stripe.iter().enumerate() {
        let Some(c) = extract_constant_contour(builder, idx, stripe)? else {
            continue;
        };
        groups.push(SwallowGroup {
            faces: c.faces,
            radius: c.radius,
            side: c.side,
            law: c.law,
            stripe_indices: vec![c.stripe_index],
            swallowed_faces: Vec::new(),
            spans: vec![c.endpoints],
            end_vertices: c.end_vertices.to_vec(),
        });
    }
    Ok(groups)
}

/// Detects contours bounding narrow faces completely swallowed by the rolling ball
/// between their outer faces, returning the removed stripe indices and deferred blends.
pub(super) fn detect_swallowed_faces(
    builder: &ChFi3dFilBuilder,
) -> Result<(Vec<usize>, Vec<DeferredBlend>), Failure> {
    let stripes = &builder.base.my_list_stripe;
    if stripes.len() < 2 {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut groups = initial_groups(builder)?;
    while merge_one_pair(&mut groups, builder.base.tolapp3d)? {}
    let swallowed: Vec<SwallowGroup> = groups
        .into_iter()
        .filter(|g| g.stripe_indices.len() >= 2)
        .collect();
    if swallowed.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let all_swallowed: Vec<usize> = swallowed
        .iter()
        .flat_map(|g| g.stripe_indices.iter().copied())
        .collect();
    let external_vertices = unswallowed_end_vertices(stripes, &all_swallowed)?;
    let mut indices = Vec::new();
    let mut blends = Vec::new();
    for g in swallowed {
        // Keep vertex-coupled multi-contour corners on the primary ChFi3d pipeline.
        if shares_vertex(&g.end_vertices, &external_vertices) {
            continue;
        }
        indices.extend(g.stripe_indices);
        blends.push(DeferredBlend {
            faces: g.faces,
            radius: g.radius,
            side: g.side,
            law: g.law,
            span: None,
        });
    }
    Ok((indices, blends))
}
