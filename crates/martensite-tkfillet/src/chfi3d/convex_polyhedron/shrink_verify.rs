//! Topology assembly, exact plane-intersection vertex refinement, and manifold/Euler
//! verification for the shrunk convex polyhedron `Q = P ⊖ B_R` (#699).
use super::geom::{point_dot, signed_area2, solve_linear_system, walk_vertex_fan};
use super::shrink::ClipFace;
use super::types::{ConvexTolerances, ShrunkEdge, ShrunkFace, ShrunkPolyhedron};
use martensite_tkmath::coincidence::{CoincidenceClassId, CoincidenceClassSet};
use martensite_tkmath::gp::{Direction3, Point3, Vector3};
use martensite_tkmath::math::{Matrix, Vector};
use std::collections::{BTreeMap, BTreeSet};

type HalfEdgeMap = BTreeMap<(usize, usize), usize>;

/// Clusters coincident vertices transitively, refines each vertex onto its incident planes,
/// and verifies Euler characteristic, manifold edge pairing, vertex fans, and volume.
pub(super) fn assemble_and_verify(
    clip_faces: &[ClipFace],
    diag: f64,
    tols: ConvexTolerances,
) -> Option<ShrunkPolyhedron> {
    let (mut vertices, mut faces) = cluster_and_build_faces(clip_faces, diag, tols)?;
    compact_vertices(&mut vertices, &mut faces);
    if faces.len() < 4 || vertices.len() < 4 {
        return None;
    }
    refine_vertices_on_planes(&mut vertices, &faces, diag, tols)?;
    let (edges, half_edges) = build_and_verify_edges(&vertices, &faces, diag, tols)?;
    verify_euler_and_vertex_cycles(vertices.len(), &faces, &edges, &half_edges)?;
    let (volume, interior_point) = compute_volume_and_interior(&vertices, &faces)?;
    (volume > 1.0e-12 * diag * diag * diag).then_some(ShrunkPolyhedron {
        vertices,
        faces,
        edges,
        interior_point,
    })
}

/// Clusters all clipped face vertices with bounded diameter via `CoincidenceClassSet`.
fn cluster_and_build_faces(
    clip_faces: &[ClipFace],
    diag: f64,
    tols: ConvexTolerances,
) -> Option<(Vec<Point3>, Vec<ShrunkFace>)> {
    let all_pts: Vec<Point3> = clip_faces
        .iter()
        .flat_map(|cf| cf.pts.iter().copied())
        .collect();
    let merge_tol = tols.merge_tol(diag);
    let (vertices, pt_to_vid) = cluster_points(&all_pts, merge_tol)?;
    let eps_area = 1.0e-12 * diag * diag;
    let mut faces = Vec::with_capacity(clip_faces.len());
    let mut offset = 0usize;
    for cf in clip_faces {
        let slice = &pt_to_vid[offset..offset + cf.pts.len()];
        offset += cf.pts.len();
        if let Some(face) = build_shrunk_face(cf, slice, &vertices, eps_area) {
            faces.push(face);
        }
    }
    Some((vertices, faces))
}

/// Transitive equivalence clustering; refuses chains that would exceed `2 * merge_tol`.
fn cluster_points(pts: &[Point3], merge_tol: f64) -> Option<(Vec<Point3>, Vec<usize>)> {
    let mut set = CoincidenceClassSet::new(2.0 * merge_tol);
    for &p in pts {
        set.add_point(p);
    }
    for i in 0..pts.len() {
        merge_against_tail(&mut set, pts, i, merge_tol)?;
    }
    assign_cluster_ids(&mut set, pts)
}

fn merge_against_tail(
    set: &mut CoincidenceClassSet,
    pts: &[Point3],
    i: usize,
    merge_tol: f64,
) -> Option<()> {
    for (j, pj) in pts.iter().enumerate().skip(i + 1) {
        if pts[i].distance(pj) <= merge_tol {
            set.try_merge(i, j).ok()?;
        }
    }
    Some(())
}

fn assign_cluster_ids(
    set: &mut CoincidenceClassSet,
    pts: &[Point3],
) -> Option<(Vec<Point3>, Vec<usize>)> {
    let mut buckets: BTreeMap<CoincidenceClassId, Vec<Point3>> = BTreeMap::new();
    let mut classes = Vec::with_capacity(pts.len());
    for (idx, &p) in pts.iter().enumerate() {
        let cid = set.class_of(idx);
        classes.push(cid);
        buckets.entry(cid).or_default().push(p);
    }
    let mut id_map: BTreeMap<CoincidenceClassId, usize> = BTreeMap::new();
    let mut vertices = Vec::with_capacity(buckets.len());
    for (cid, members) in buckets {
        id_map.insert(cid, vertices.len());
        vertices.push(average_points(&members));
    }
    let pt_to_vid = classes.into_iter().map(|cid| id_map[&cid]).collect();
    Some((vertices, pt_to_vid))
}

fn average_points(pts: &[Point3]) -> Point3 {
    let inv = 1.0 / (pts.len() as f64);
    let (mut sx, mut sy, mut sz) = (0.0, 0.0, 0.0);
    for p in pts {
        sx += p.x() * inv;
        sy += p.y() * inv;
        sz += p.z() * inv;
    }
    Point3::new(sx, sy, sz)
}

fn build_shrunk_face(
    cf: &ClipFace,
    raw_vids: &[usize],
    vertices: &[Point3],
    eps_area: f64,
) -> Option<ShrunkFace> {
    let vids = dedup_vertex_ring(raw_vids);
    if vids.len() < 3 || !has_distinct_vertices(&vids) {
        return None;
    }
    let poly_pts: Vec<Point3> = vids.iter().map(|&i| vertices[i]).collect();
    (signed_area2(cf.normal, &poly_pts) > eps_area).then_some(ShrunkFace {
        plane_index: cf.plane_index,
        normal: cf.normal,
        offset: cf.offset,
        vertices: vids,
    })
}

fn dedup_vertex_ring(raw_vids: &[usize]) -> Vec<usize> {
    let mut vids: Vec<usize> = Vec::with_capacity(raw_vids.len());
    for &vid in raw_vids {
        if vids.last().copied() != Some(vid) {
            vids.push(vid);
        }
    }
    if vids.len() >= 2 && vids[0] == vids[vids.len() - 1] {
        vids.pop();
    }
    vids
}

fn has_distinct_vertices(vids: &[usize]) -> bool {
    let mut seen = BTreeSet::new();
    vids.iter().all(|&v| seen.insert(v))
}

/// Drops vertices orphaned when degenerate faces are filtered out and compacts indices.
fn compact_vertices(vertices: &mut Vec<Point3>, faces: &mut [ShrunkFace]) {
    let mut remap: Vec<Option<usize>> = vec![None; vertices.len()];
    let mut compact: Vec<Point3> = Vec::with_capacity(vertices.len());
    for f in faces.iter_mut() {
        remap_face_vertices(f, vertices, &mut remap, &mut compact);
    }
    *vertices = compact;
}

fn remap_face_vertices(
    face: &mut ShrunkFace,
    old_verts: &[Point3],
    remap: &mut [Option<usize>],
    compact: &mut Vec<Point3>,
) {
    for vid in &mut face.vertices {
        let new_id = *remap[*vid].get_or_insert_with(|| {
            let id = compact.len();
            compact.push(old_verts[*vid]);
            id
        });
        *vid = new_id;
    }
}

/// Refines each vertex to the exact least-squares intersection of its incident planes
/// via 3x3 normal equations solved with `martensite_tkmath::math::Gauss`.
fn refine_vertices_on_planes(
    vertices: &mut [Point3],
    faces: &[ShrunkFace],
    diag: f64,
    tols: ConvexTolerances,
) -> Option<()> {
    let incident = collect_vertex_incidents(vertices.len(), faces);
    let plane_tol = (1.0e-6 * diag).max(tols.spatial);
    for (vi, inc) in incident.iter().enumerate() {
        vertices[vi] = solve_vertex_planes(inc, faces, plane_tol)?;
    }
    Some(())
}

fn collect_vertex_incidents(v_count: usize, faces: &[ShrunkFace]) -> Vec<Vec<usize>> {
    let mut incident = vec![Vec::new(); v_count];
    for (fi, f) in faces.iter().enumerate() {
        for &vi in &f.vertices {
            incident[vi].push(fi);
        }
    }
    incident
}

fn solve_vertex_planes(inc: &[usize], faces: &[ShrunkFace], plane_tol: f64) -> Option<Point3> {
    if inc.len() < 3 {
        return None;
    }
    let mut a = Matrix::filled(1, 3, 1, 3, 0.0).ok()?;
    let mut b = Vector::filled(1, 3, 0.0).ok()?;
    for &fi in inc {
        accumulate_normal_eq(&mut a, &mut b, faces[fi].normal, faces[fi].offset);
    }
    let sol = solve_linear_system(&a, &b, 1.0e-12)?;
    let pt = Point3::new(
        *sol.value(1).ok()?,
        *sol.value(2).ok()?,
        *sol.value(3).ok()?,
    );
    let within = inc
        .iter()
        .all(|&fi| (point_dot(faces[fi].normal, pt) - faces[fi].offset).abs() <= plane_tol);
    within.then_some(pt)
}

fn accumulate_normal_eq(a: &mut Matrix<'_>, b: &mut Vector<'_>, normal: Direction3, d: f64) {
    let n = normal.coordinates();
    for (r, &nr) in n.iter().enumerate() {
        let ri = (r + 1) as i32;
        b[ri] += d * nr;
        a[(ri, 1)] += nr * n[0];
        a[(ri, 2)] += nr * n[1];
        a[(ri, 3)] += nr * n[2];
    }
}

/// Builds manifold undirected edges and verifies opposite twins, length, and convexity.
fn build_and_verify_edges(
    vertices: &[Point3],
    faces: &[ShrunkFace],
    diag: f64,
    tols: ConvexTolerances,
) -> Option<(Vec<ShrunkEdge>, HalfEdgeMap)> {
    let half_edges = collect_half_edges(faces)?;
    let min_len = tols.min_edge_length(diag);
    let min_sin = tols.min_dihedral_sin();
    let mut edges = Vec::with_capacity(half_edges.len() / 2);
    for (&(a, b), &face_left) in &half_edges {
        let &face_right = half_edges.get(&(b, a))?;
        if face_left == face_right {
            return None;
        }
        if a < b {
            let edge = verify_single_edge(
                vertices,
                faces,
                (a, b, face_left, face_right),
                min_len,
                min_sin,
            )?;
            edges.push(edge);
        }
    }
    (edges.len() * 2 == half_edges.len()).then_some((edges, half_edges))
}

fn collect_half_edges(faces: &[ShrunkFace]) -> Option<HalfEdgeMap> {
    let mut half_edges = BTreeMap::new();
    for (fi, f) in faces.iter().enumerate() {
        insert_face_half_edges(fi, &f.vertices, &mut half_edges)?;
    }
    Some(half_edges)
}

fn insert_face_half_edges(fi: usize, verts: &[usize], half_edges: &mut HalfEdgeMap) -> Option<()> {
    let m = verts.len();
    for k in 0..m {
        let (a, b) = (verts[k], verts[(k + 1) % m]);
        if a == b || half_edges.insert((a, b), fi).is_some() {
            return None;
        }
    }
    Some(())
}

fn verify_single_edge(
    vertices: &[Point3],
    faces: &[ShrunkFace],
    (a, b, face_left, face_right): (usize, usize, usize, usize),
    min_len: f64,
    min_sin: f64,
) -> Option<ShrunkEdge> {
    let edge_vec = Vector3::between(vertices[a], vertices[b]);
    if edge_vec.magnitude() <= min_len {
        return None;
    }
    let dir = Direction3::from_vector(edge_vec).ok()?;
    let n_l = Vector3::from(faces[face_left].normal);
    let n_r = Vector3::from(faces[face_right].normal);
    let sin_theta = n_l.crossed(n_r).dot(Vector3::from(dir));
    (sin_theta > min_sin).then_some(ShrunkEdge {
        v_start: a,
        v_end: b,
        face_left,
        face_right,
    })
}

/// Checks Euler characteristic `V - E + F == 2` and verifies every vertex fan closes.
fn verify_euler_and_vertex_cycles(
    v_count: usize,
    faces: &[ShrunkFace],
    edges: &[ShrunkEdge],
    half_edges: &HalfEdgeMap,
) -> Option<()> {
    if v_count as isize - edges.len() as isize + faces.len() as isize != 2 {
        return None;
    }
    let incident = collect_vertex_incidents(v_count, faces);
    for (vi, inc) in incident.iter().enumerate() {
        if inc.len() < 3 {
            return None;
        }
        walk_vertex_fan(vi, inc[0], inc.len(), faces, half_edges)?;
    }
    Some(())
}

/// Computes the signed volume of `Q` and verifies the vertex centroid is strictly interior.
fn compute_volume_and_interior(vertices: &[Point3], faces: &[ShrunkFace]) -> Option<(f64, Point3)> {
    let centroid = average_points(vertices);
    let mut volume = 0.0;
    for f in faces {
        if point_dot(f.normal, centroid) >= f.offset {
            return None;
        }
        let poly_pts: Vec<Point3> = f.vertices.iter().map(|&i| vertices[i]).collect();
        let area = 0.5 * signed_area2(f.normal, &poly_pts);
        let height =
            Vector3::from(f.normal).dot(Vector3::between(centroid, vertices[f.vertices[0]]));
        volume += (1.0 / 3.0) * area * height;
    }
    Some((volume, centroid))
}
