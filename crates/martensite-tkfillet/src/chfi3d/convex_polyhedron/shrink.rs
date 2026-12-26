//! Exact half-space intersection `Q = P ⊖ B_R` for convex polyhedron rounding (#699).
use super::convex_round_decline;
use super::geom::{perpendicular_dir, point_dot, signed_area2};
use super::shrink_verify::assemble_and_verify;
use super::types::{ConvexPolyhedronInput, HalfSpace, ShrunkPolyhedron};
use martensite_tkernel::standard::Failure;
use martensite_tkmath::coincidence::CoincidenceClassSet;
use martensite_tkmath::gp::{Direction3, Point3, Vector3};
use martensite_tkmath::predicates::{OrientationSign, orient2d};
use std::collections::BTreeMap;

/// An inward-shifted half-space carrying its source plane index.
#[derive(Clone, Copy)]
struct ShiftedPlane {
    plane_index: usize,
    normal: Direction3,
    offset: f64,
}

/// Intermediate clipped polygon face during half-space intersection.
#[derive(Clone)]
pub(super) struct ClipFace {
    pub plane_index: usize,
    pub normal: Direction3,
    pub offset: f64,
    pub from_bbox: bool,
    pub pts: Vec<Point3>,
}

/// Thresholds derived from the polyhedron diagonal for half-space clipping.
#[derive(Clone, Copy)]
struct ClipEps {
    plane: f64,
    on_plane: f64,
    dedup: f64,
    area: f64,
}

impl ClipEps {
    fn from_diag(diag: f64) -> Self {
        Self {
            plane: 1.0e-10 * diag,
            on_plane: 1.0e-9 * diag,
            dedup: 1.0e-9 * diag,
            area: 1.0e-12 * diag * diag,
        }
    }
}

/// Computes `Q = P ⊖ B_R` by sequentially clipping an enclosing box against every
/// inward-shifted half-space `n_i · x <= d_i - R`.
pub(crate) fn shrink_polyhedron(
    input: &ConvexPolyhedronInput,
    inradius: f64,
) -> Result<ShrunkPolyhedron, Failure> {
    let shifted = shift_planes(&input.planes, input.radius);
    let Some(clip_faces) = clip_against_half_spaces(&shifted, input) else {
        return Err(core_decline("empty shrunk core", input.radius, inradius));
    };
    if clip_faces.iter().any(|f| f.from_bbox) {
        return Err(core_decline(
            "unbounded shrunk core",
            input.radius,
            inradius,
        ));
    }
    assemble_and_verify(&clip_faces, input.diag, input.tolerances).ok_or_else(|| {
        core_decline(
            "lower-dimensional or degenerate shrunk core",
            input.radius,
            inradius,
        )
    })
}

fn core_decline(reason: &str, radius: f64, inradius: f64) -> Failure {
    convex_round_decline(&format!(
        "{reason} at radius = {radius} (exact inradius = {inradius}), expected a non-degenerate 3D core with 0 < radius < {inradius}"
    ))
}

fn shift_planes(planes: &[HalfSpace], radius: f64) -> Vec<ShiftedPlane> {
    planes
        .iter()
        .enumerate()
        .map(|(plane_index, p)| ShiftedPlane {
            plane_index,
            normal: p.normal,
            offset: p.offset - radius,
        })
        .collect()
}

/// Clips an enclosing axis-aligned box sequentially against every shifted half-space.
fn clip_against_half_spaces(
    planes: &[ShiftedPlane],
    input: &ConvexPolyhedronInput,
) -> Option<Vec<ClipFace>> {
    let margin = 0.25 * input.diag + 2.0 * input.radius + 1.0;
    let mut faces = initial_box_faces(input.bbox_min, input.bbox_max, margin)?;
    let eps = ClipEps::from_diag(input.diag);
    for &clip in planes {
        faces = clip_step(&faces, clip, eps)?;
    }
    Some(faces)
}

/// Clips all existing faces against one shifted plane and adds its cap polygon if any.
fn clip_step(faces: &[ClipFace], clip: ShiftedPlane, eps: ClipEps) -> Option<Vec<ClipFace>> {
    let mut next_faces = Vec::with_capacity(faces.len() + 1);
    let mut cap_pts = Vec::new();
    for face in faces {
        collect_cap_candidates(&face.pts, clip, eps, &mut cap_pts);
        let clipped_pts = clip_polygon(&face.pts, clip, eps);
        if clipped_pts.len() >= 3 && signed_area2(face.normal, &clipped_pts) > eps.area {
            next_faces.push(ClipFace {
                pts: clipped_pts,
                ..face.clone()
            });
        }
    }
    if let Some(cap) = build_cap_face(&cap_pts, clip, eps) {
        next_faces.push(cap);
    }
    (!next_faces.is_empty()).then_some(next_faces)
}

fn initial_box_faces(bmin: Point3, bmax: Point3, margin: f64) -> Option<Vec<ClipFace>> {
    let (v, lo, hi) = box_corners(bmin, bmax, margin);
    let defs: [([f64; 3], f64, [usize; 4]); 6] = [
        ([-1.0, 0.0, 0.0], -lo[0], [0, 4, 7, 3]),
        ([1.0, 0.0, 0.0], hi[0], [1, 2, 6, 5]),
        ([0.0, -1.0, 0.0], -lo[1], [0, 1, 5, 4]),
        ([0.0, 1.0, 0.0], hi[1], [3, 7, 6, 2]),
        ([0.0, 0.0, -1.0], -lo[2], [0, 3, 2, 1]),
        ([0.0, 0.0, 1.0], hi[2], [4, 5, 6, 7]),
    ];
    defs.into_iter()
        .map(|([nx, ny, nz], offset, idx)| {
            Some(ClipFace {
                plane_index: usize::MAX,
                normal: Direction3::new(nx, ny, nz).ok()?,
                offset,
                from_bbox: true,
                pts: idx.into_iter().map(|i| v[i]).collect(),
            })
        })
        .collect()
}

fn box_corners(bmin: Point3, bmax: Point3, margin: f64) -> ([Point3; 8], [f64; 3], [f64; 3]) {
    let lo = [bmin.x() - margin, bmin.y() - margin, bmin.z() - margin];
    let hi = [bmax.x() + margin, bmax.y() + margin, bmax.z() + margin];
    let v = [
        Point3::new(lo[0], lo[1], lo[2]),
        Point3::new(hi[0], lo[1], lo[2]),
        Point3::new(hi[0], hi[1], lo[2]),
        Point3::new(lo[0], hi[1], lo[2]),
        Point3::new(lo[0], lo[1], hi[2]),
        Point3::new(hi[0], lo[1], hi[2]),
        Point3::new(hi[0], hi[1], hi[2]),
        Point3::new(lo[0], hi[1], hi[2]),
    ];
    (v, lo, hi)
}

/// Returns the crossing point when segment `(p0, p1)` strictly straddles `clip`.
fn clip_segment_against_plane(
    p0: Point3,
    p1: Point3,
    clip: ShiftedPlane,
    eps_plane: f64,
) -> Option<Point3> {
    let d0 = point_dot(clip.normal, p0) - clip.offset;
    let d1 = point_dot(clip.normal, p1) - clip.offset;
    let crosses = (d0 > eps_plane && d1 < -eps_plane) || (d0 < -eps_plane && d1 > eps_plane);
    if !crosses {
        return None;
    }
    let t = d0 / (d0 - d1);
    Some(p0.translated(Vector3::between(p0, p1) * t))
}

/// Collects points where a face polygon touches or crosses the clipping plane.
fn collect_cap_candidates(pts: &[Point3], clip: ShiftedPlane, eps: ClipEps, out: &mut Vec<Point3>) {
    let m = pts.len();
    for i in 0..m {
        let (p0, p1) = (pts[i], pts[(i + 1) % m]);
        if (point_dot(clip.normal, p0) - clip.offset).abs() <= eps.on_plane {
            out.push(p0);
        }
        if let Some(hit) = clip_segment_against_plane(p0, p1, clip, eps.plane) {
            out.push(hit);
        }
    }
}

/// Clips a convex polygon against `clip.normal · x <= clip.offset`.
fn clip_polygon(pts: &[Point3], clip: ShiftedPlane, eps: ClipEps) -> Vec<Point3> {
    if pts.len() < 3 {
        return Vec::new();
    }
    let m = pts.len();
    let mut raw = Vec::with_capacity(m + 1);
    for i in 0..m {
        let (p0, p1) = (pts[i], pts[(i + 1) % m]);
        if point_dot(clip.normal, p0) - clip.offset <= eps.plane {
            raw.push(p0);
        }
        if let Some(hit) = clip_segment_against_plane(p0, p1, clip, eps.plane) {
            raw.push(hit);
        }
    }
    dedup_polygon_ring(raw, eps.dedup)
}

fn dedup_polygon_ring(raw: Vec<Point3>, eps_dedup: f64) -> Vec<Point3> {
    let mut clean: Vec<Point3> = Vec::with_capacity(raw.len());
    for p in raw {
        if clean.last().is_none_or(|prev| p.distance(prev) > eps_dedup) {
            clean.push(p);
        }
    }
    if clean.len() >= 2 && clean[0].distance(&clean[clean.len() - 1]) <= eps_dedup {
        clean.pop();
    }
    clean
}

/// Builds the CCW cap polygon on `clip` using exact `orient2d` monotone chain hull.
fn build_cap_face(candidates: &[Point3], clip: ShiftedPlane, eps: ClipEps) -> Option<ClipFace> {
    let uniq = cluster_cap_points(candidates, eps.dedup);
    if uniq.len() < 3 {
        return None;
    }
    let u = perpendicular_dir(clip.normal).ok()?;
    let v = clip.normal.crossed(u).ok()?;
    let mut pts2d = project_to_plane_2d(&uniq, u, v);
    pts2d.sort_by(|a, b| {
        a.0[0]
            .total_cmp(&b.0[0])
            .then_with(|| a.0[1].total_cmp(&b.0[1]))
    });
    let hull = convex_hull_2d(&pts2d)?;
    if hull.len() < 3 || signed_area2(clip.normal, &hull) <= eps.area {
        return None;
    }
    Some(ClipFace {
        plane_index: clip.plane_index,
        normal: clip.normal,
        offset: clip.offset,
        from_bbox: false,
        pts: hull,
    })
}

/// Transitive coincidence clustering of cap candidates with bounded cluster diameter.
fn cluster_cap_points(candidates: &[Point3], eps_dedup: f64) -> Vec<Point3> {
    let mut classes = CoincidenceClassSet::new(2.0 * eps_dedup);
    for &p in candidates {
        classes.add_point(p);
    }
    for i in 0..candidates.len() {
        merge_cap_tail(&mut classes, candidates, i, eps_dedup);
    }
    let mut reps = BTreeMap::new();
    for (idx, &pt) in candidates.iter().enumerate() {
        reps.entry(classes.class_of(idx)).or_insert(pt);
    }
    reps.into_values().collect()
}

fn merge_cap_tail(
    classes: &mut CoincidenceClassSet,
    candidates: &[Point3],
    i: usize,
    eps_dedup: f64,
) {
    for (j, pj) in candidates.iter().enumerate().skip(i + 1) {
        if candidates[i].distance(pj) <= eps_dedup {
            let _ = classes.try_merge(i, j);
        }
    }
}

fn project_to_plane_2d(pts: &[Point3], u: Direction3, v: Direction3) -> Vec<([f64; 2], Point3)> {
    let origin = pts[0];
    let (u_vec, v_vec) = (Vector3::from(u), Vector3::from(v));
    pts.iter()
        .map(|&p| {
            let rel = Vector3::between(origin, p);
            ([rel.dot(u_vec), rel.dot(v_vec)], p)
        })
        .collect()
}

/// Andrew's monotone chain using exact `martensite_tkmath::predicates::orient2d`.
fn convex_hull_2d(sorted: &[([f64; 2], Point3)]) -> Option<Vec<Point3>> {
    if sorted.len() < 3 {
        return None;
    }
    let mut lower = build_half_hull(sorted.iter())?;
    let mut upper = build_half_hull(sorted.iter().rev())?;
    lower.pop();
    upper.pop();
    Some(lower.into_iter().chain(upper).map(|(_, p)| p).collect())
}

fn build_half_hull<'a>(
    points: impl Iterator<Item = &'a ([f64; 2], Point3)>,
) -> Option<Vec<([f64; 2], Point3)>> {
    let mut hull: Vec<([f64; 2], Point3)> = Vec::new();
    for &item in points {
        pop_non_ccw_tail(&mut hull, item.0)?;
        hull.push(item);
    }
    Some(hull)
}

fn pop_non_ccw_tail(hull: &mut Vec<([f64; 2], Point3)>, next: [f64; 2]) -> Option<()> {
    while hull.len() >= 2 {
        let sign = orient2d(hull[hull.len() - 2].0, hull[hull.len() - 1].0, next).ok()?;
        if sign == OrientationSign::Positive {
            break;
        }
        hull.pop();
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convex_hull_2d_with_orient2d_drops_collinear_and_interior_points() {
        let raw: [([f64; 2], Point3); 6] = [
            ([0.0, 0.0], Point3::new(0.0, 0.0, 0.0)),
            ([0.5, 0.0], Point3::new(0.5, 0.0, 0.0)),
            ([0.5, 0.5], Point3::new(0.5, 0.5, 0.0)),
            ([0.0, 1.0], Point3::new(0.0, 1.0, 0.0)),
            ([1.0, 0.0], Point3::new(1.0, 0.0, 0.0)),
            ([1.0, 1.0], Point3::new(1.0, 1.0, 0.0)),
        ];
        let mut sorted = raw.to_vec();
        sorted.sort_by(|a, b| {
            a.0[0]
                .total_cmp(&b.0[0])
                .then_with(|| a.0[1].total_cmp(&b.0[1]))
        });
        let hull = convex_hull_2d(&sorted).unwrap();
        assert_eq!(hull.len(), 4);
        assert!(signed_area2(Direction3::Z, &hull) > 1.99);
    }

    #[test]
    fn clip_segment_against_plane_finds_exact_crossing() {
        let clip = ShiftedPlane {
            plane_index: 0,
            normal: Direction3::X,
            offset: 2.0,
        };
        let hit = clip_segment_against_plane(
            Point3::new(0.0, 1.0, 3.0),
            Point3::new(4.0, 1.0, 3.0),
            clip,
            1.0e-10,
        )
        .unwrap();
        assert!(hit.is_equal(&Point3::new(2.0, 1.0, 3.0), 1.0e-12));
    }
}
