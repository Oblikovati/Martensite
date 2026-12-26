//! Exact half-space intersection `Q = P ⊖ B_R` for convex polyhedron rounding.
use super::detect::{ConvexPolyhedronInput, HalfSpace};
use super::shrink_verify::assemble_and_verify;
use super::vec3::{Vec3, add, cross, dot, norm, perpendicular_unit, scale, sub};

/// One surviving face of the shrunk convex polyhedron `Q`.
#[derive(Clone, Debug)]
pub(crate) struct ShrunkFace {
    pub normal: Vec3,
    pub offset: f64,
    /// Indices into `ShrunkPolyhedron::vertices`, ordered CCW when viewed from outside `Q`.
    pub vertices: Vec<usize>,
}

/// One undirected manifold edge of `Q`, oriented along `face_left`'s half-edge.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShrunkEdge {
    pub v_start: usize,
    pub v_end: usize,
    /// Face containing directed half-edge `(v_start -> v_end)`.
    pub face_left: usize,
    /// Face containing directed half-edge `(v_end -> v_start)`.
    pub face_right: usize,
}

/// Verified closed 3D convex polyhedron `Q = P ⊖ B_R` with positive volume.
#[derive(Clone, Debug)]
pub(crate) struct ShrunkPolyhedron {
    pub vertices: Vec<Vec3>,
    pub faces: Vec<ShrunkFace>,
    pub edges: Vec<ShrunkEdge>,
    /// A point strictly inside `Q`.
    pub interior_point: Vec3,
}

/// Outcome of shrinking `P` by `B_R`.
pub(crate) enum ShrinkOutcome {
    /// Valid 3D closed convex polyhedron with positive volume.
    Polyhedron(ShrunkPolyhedron),
    /// Degenerate or boundary case (e.g. `2*R == thickness`, zero-volume slab) — fall back
    /// to the general pipeline.
    DegenerateBoundary,
    /// No ball of radius `R` fits inside `P` (`P ⊖ B_R` is strictly empty).
    StrictlyEmpty,
}

#[derive(Clone)]
pub(super) struct ClipFace {
    pub normal: Vec3,
    pub offset: f64,
    pub from_bbox: bool,
    pub pts: Vec<Vec3>,
}

/// Computes `Q = P ⊖ B_R` by sequentially clipping a bounding box of `P` against every
/// inward-shifted half-space `n_i · x <= d_i - R`.
pub(crate) fn shrink_polyhedron(input: &ConvexPolyhedronInput) -> ShrinkOutcome {
    let diag = norm(sub(input.bbox_max, input.bbox_min)).max(1.0);
    let shifted = shift_planes(&input.planes, input.radius);
    let clipped =
        clip_against_half_spaces(&shifted, input.bbox_min, input.bbox_max, input.radius, diag);
    let Some(clip_faces) = clipped else {
        return classify_empty(input, diag);
    };
    if clip_faces.iter().any(|f| f.from_bbox) {
        return ShrinkOutcome::DegenerateBoundary;
    }
    match assemble_and_verify(&clip_faces, diag) {
        Some(poly) => ShrinkOutcome::Polyhedron(poly),
        None => classify_empty(input, diag),
    }
}

/// Distinguishes a zero-volume boundary case (like a full-round slab `2*R == thickness`)
/// from a strictly infeasible radius (`R > inradius`).
fn classify_empty(input: &ConvexPolyhedronInput, diag: f64) -> ShrinkOutcome {
    let r_relaxed = input.radius - 1.0e-5 * diag;
    if r_relaxed <= 0.0 {
        return ShrinkOutcome::DegenerateBoundary;
    }
    let shifted = shift_planes(&input.planes, r_relaxed);
    let relaxed =
        clip_against_half_spaces(&shifted, input.bbox_min, input.bbox_max, r_relaxed, diag);
    if relaxed.is_some() {
        ShrinkOutcome::DegenerateBoundary
    } else {
        ShrinkOutcome::StrictlyEmpty
    }
}

fn shift_planes(planes: &[HalfSpace], radius: f64) -> Vec<HalfSpace> {
    planes
        .iter()
        .map(|p| HalfSpace {
            normal: p.normal,
            offset: p.offset - radius,
        })
        .collect()
}

/// Clips an enclosing axis-aligned box sequentially against every half-space.
fn clip_against_half_spaces(
    planes: &[HalfSpace],
    bbox_min: Vec3,
    bbox_max: Vec3,
    radius: f64,
    diag: f64,
) -> Option<Vec<ClipFace>> {
    let margin = 0.25 * diag + 2.0 * radius + 1.0;
    let mut faces = initial_box_faces(
        [
            bbox_min[0] - margin,
            bbox_min[1] - margin,
            bbox_min[2] - margin,
        ],
        [
            bbox_max[0] + margin,
            bbox_max[1] + margin,
            bbox_max[2] + margin,
        ],
    );
    let eps_plane = 1.0e-10 * diag;
    let eps_on_plane = 1.0e-9 * diag;
    let eps_dedup = 1.0e-9 * diag;
    let eps_area = 1.0e-12 * diag * diag;

    for clip in planes {
        let mut next_faces = Vec::with_capacity(faces.len() + 1);
        let mut cap_pts = Vec::new();

        for face in &faces {
            collect_cap_candidates(&face.pts, *clip, eps_plane, eps_on_plane, &mut cap_pts);
            let clipped_pts = clip_polygon(&face.pts, *clip, eps_plane, eps_dedup);
            if clipped_pts.len() >= 3 && signed_area2(face.normal, &clipped_pts) > eps_area {
                next_faces.push(ClipFace {
                    normal: face.normal,
                    offset: face.offset,
                    from_bbox: face.from_bbox,
                    pts: clipped_pts,
                });
            }
        }
        if let Some(cap) = build_cap_face(&cap_pts, *clip, eps_dedup, eps_area) {
            next_faces.push(cap);
        }
        if next_faces.is_empty() {
            return None;
        }
        faces = next_faces;
    }
    Some(faces)
}

fn initial_box_faces(lo: Vec3, hi: Vec3) -> Vec<ClipFace> {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    let v = [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z0],
        [x0, y1, z0],
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
    ];
    let defs: [(Vec3, f64, [usize; 4]); 6] = [
        ([-1.0, 0.0, 0.0], -x0, [0, 4, 7, 3]),
        ([1.0, 0.0, 0.0], x1, [1, 2, 6, 5]),
        ([0.0, -1.0, 0.0], -y0, [0, 1, 5, 4]),
        ([0.0, 1.0, 0.0], y1, [3, 7, 6, 2]),
        ([0.0, 0.0, -1.0], -z0, [0, 3, 2, 1]),
        ([0.0, 0.0, 1.0], z1, [4, 5, 6, 7]),
    ];
    defs.into_iter()
        .map(|(normal, offset, idx)| ClipFace {
            normal,
            offset,
            from_bbox: true,
            pts: idx.into_iter().map(|i| v[i]).collect(),
        })
        .collect()
}

/// Collects points where a face polygon touches or crosses the clipping plane.
fn collect_cap_candidates(
    pts: &[Vec3],
    clip: HalfSpace,
    eps_plane: f64,
    eps_on_plane: f64,
    out: &mut Vec<Vec3>,
) {
    let m = pts.len();
    for i in 0..m {
        let p0 = pts[i];
        let p1 = pts[(i + 1) % m];
        let d0 = dot(clip.normal, p0) - clip.offset;
        let d1 = dot(clip.normal, p1) - clip.offset;
        if d0.abs() <= eps_on_plane {
            out.push(p0);
        }
        if (d0 > eps_plane && d1 < -eps_plane) || (d0 < -eps_plane && d1 > eps_plane) {
            let t = d0 / (d0 - d1);
            out.push(add(p0, scale(sub(p1, p0), t)));
        }
    }
}

/// Clips a convex polygon against `clip.normal · x <= clip.offset`.
fn clip_polygon(pts: &[Vec3], clip: HalfSpace, eps_plane: f64, eps_dedup: f64) -> Vec<Vec3> {
    let m = pts.len();
    if m < 3 {
        return Vec::new();
    }
    let mut raw = Vec::with_capacity(m + 1);
    for i in 0..m {
        let p0 = pts[i];
        let p1 = pts[(i + 1) % m];
        let d0 = dot(clip.normal, p0) - clip.offset;
        let d1 = dot(clip.normal, p1) - clip.offset;
        if d0 <= eps_plane {
            raw.push(p0);
        }
        if (d0 > eps_plane && d1 < -eps_plane) || (d0 < -eps_plane && d1 > eps_plane) {
            let t = d0 / (d0 - d1);
            raw.push(add(p0, scale(sub(p1, p0), t)));
        }
    }
    let mut clean: Vec<Vec3> = Vec::with_capacity(raw.len());
    for p in raw {
        if clean
            .last()
            .is_none_or(|prev| norm(sub(p, *prev)) > eps_dedup)
        {
            clean.push(p);
        }
    }
    if clean.len() >= 2 && norm(sub(clean[0], clean[clean.len() - 1])) <= eps_dedup {
        clean.pop();
    }
    clean
}

/// Builds the CCW cap polygon on `clip` via 2D Andrew's monotone chain convex hull.
fn build_cap_face(
    candidates: &[Vec3],
    clip: HalfSpace,
    eps_dedup: f64,
    eps_area: f64,
) -> Option<ClipFace> {
    let mut uniq: Vec<Vec3> = Vec::new();
    for &p in candidates {
        if !uniq.iter().any(|q| norm(sub(p, *q)) <= eps_dedup) {
            uniq.push(p);
        }
    }
    if uniq.len() < 3 {
        return None;
    }
    let u = perpendicular_unit(clip.normal)?;
    let v = cross(clip.normal, u);
    let origin = uniq[0];
    let mut pts2d: Vec<([f64; 2], Vec3)> = uniq
        .into_iter()
        .map(|p| {
            let rel = sub(p, origin);
            ([dot(rel, u), dot(rel, v)], p)
        })
        .collect();
    pts2d.sort_by(|a, b| {
        a.0[0]
            .total_cmp(&b.0[0])
            .then_with(|| a.0[1].total_cmp(&b.0[1]))
    });
    let hull = convex_hull_2d(&pts2d, eps_area);
    if hull.len() < 3 || signed_area2(clip.normal, &hull) <= eps_area {
        return None;
    }
    Some(ClipFace {
        normal: clip.normal,
        offset: clip.offset,
        from_bbox: false,
        pts: hull,
    })
}

/// Andrew's monotone chain in 2D, returning strictly convex CCW 3D points.
fn convex_hull_2d(sorted: &[([f64; 2], Vec3)], eps_cross: f64) -> Vec<Vec3> {
    let cross2 = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut lower: Vec<([f64; 2], Vec3)> = Vec::with_capacity(sorted.len());
    for &item in sorted {
        while lower.len() >= 2
            && cross2(lower[lower.len() - 2].0, lower[lower.len() - 1].0, item.0) <= eps_cross
        {
            lower.pop();
        }
        lower.push(item);
    }
    let mut upper: Vec<([f64; 2], Vec3)> = Vec::with_capacity(sorted.len());
    for &item in sorted.iter().rev() {
        while upper.len() >= 2
            && cross2(upper[upper.len() - 2].0, upper[upper.len() - 1].0, item.0) <= eps_cross
        {
            upper.pop();
        }
        upper.push(item);
    }
    lower.pop();
    upper.pop();
    lower.into_iter().chain(upper).map(|(_, p)| p).collect()
}

/// Twice the signed area of a planar polygon with outward normal `normal`.
pub(super) fn signed_area2(normal: Vec3, pts: &[Vec3]) -> f64 {
    if pts.len() < 3 {
        return 0.0;
    }
    let p0 = pts[0];
    let mut sum = 0.0;
    for i in 1..(pts.len() - 1) {
        sum += dot(normal, cross(sub(pts[i], p0), sub(pts[i + 1], p0)));
    }
    sum
}
