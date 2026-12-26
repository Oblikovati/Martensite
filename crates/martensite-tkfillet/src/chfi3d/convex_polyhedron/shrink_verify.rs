//! Topology assembly, exact plane-intersection vertex refinement, and manifold/Euler
//! verification for the shrunk convex polyhedron `Q = P ⊖ B_R`.
use super::shrink::{ClipFace, ShrunkEdge, ShrunkFace, ShrunkPolyhedron, signed_area2};
use super::vec3::{Vec3, add, cross, dot, norm, normalize, scale, solve_3x3, sub};
use std::collections::{BTreeMap, BTreeSet};

/// Merges coincident vertices, refines each vertex onto its incident planes, and
/// verifies Euler characteristic, manifold edge pairing, vertex cycles, and volume.
pub(super) fn assemble_and_verify(clip_faces: &[ClipFace], diag: f64) -> Option<ShrunkPolyhedron> {
    let eps_merge = 1.0e-8 * diag;
    let eps_area = 1.0e-12 * diag * diag;
    let mut vertices: Vec<Vec3> = Vec::new();
    let mut faces: Vec<ShrunkFace> = Vec::with_capacity(clip_faces.len());

    for cf in clip_faces {
        let mut vids: Vec<usize> = Vec::with_capacity(cf.pts.len());
        for &p in &cf.pts {
            let vid = intern_vertex(&mut vertices, p, eps_merge);
            if vids.last().copied() != Some(vid) {
                vids.push(vid);
            }
        }
        if vids.len() >= 2 && vids[0] == vids[vids.len() - 1] {
            vids.pop();
        }
        if vids.len() >= 3 && has_distinct_vertices(&vids) {
            let poly_pts: Vec<Vec3> = vids.iter().map(|&i| vertices[i]).collect();
            if signed_area2(cf.normal, &poly_pts) > eps_area {
                faces.push(ShrunkFace {
                    normal: cf.normal,
                    offset: cf.offset,
                    vertices: vids,
                });
            }
        }
    }
    if faces.len() < 4 || vertices.len() < 4 {
        return None;
    }
    compact_vertices(&mut vertices, &mut faces);
    if vertices.len() < 4 {
        return None;
    }
    refine_vertices_on_planes(&mut vertices, &faces, diag)?;
    let (edges, half_edges) = build_and_verify_edges(&vertices, &faces)?;
    verify_euler_and_vertex_cycles(vertices.len(), &faces, &edges, &half_edges)?;
    let (volume, interior_point) = compute_volume_and_interior(&vertices, &faces)?;
    if volume <= 1.0e-12 * diag * diag * diag {
        return None;
    }
    Some(ShrunkPolyhedron {
        vertices,
        faces,
        edges,
        interior_point,
    })
}

fn intern_vertex(vertices: &mut Vec<Vec3>, p: Vec3, tol: f64) -> usize {
    for (idx, &existing) in vertices.iter().enumerate() {
        if norm(sub(p, existing)) <= tol {
            return idx;
        }
    }
    vertices.push(p);
    vertices.len() - 1
}

fn has_distinct_vertices(vids: &[usize]) -> bool {
    let mut seen = BTreeSet::new();
    vids.iter().all(|&v| seen.insert(v))
}

/// Drops vertices orphaned when degenerate faces are filtered out and compacts indices.
fn compact_vertices(vertices: &mut Vec<Vec3>, faces: &mut [ShrunkFace]) {
    let mut remap: Vec<Option<usize>> = vec![None; vertices.len()];
    let mut compact: Vec<Vec3> = Vec::with_capacity(vertices.len());
    for f in faces.iter_mut() {
        for vid in &mut f.vertices {
            let new_id = match remap[*vid] {
                Some(id) => id,
                None => {
                    let id = compact.len();
                    compact.push(vertices[*vid]);
                    remap[*vid] = Some(id);
                    id
                }
            };
            *vid = new_id;
        }
    }
    *vertices = compact;
}

/// Refines each vertex to the exact least-squares intersection of its incident shifted planes
/// via the 3x3 normal equations `(\sum n n^T) x = \sum d n`.
fn refine_vertices_on_planes(vertices: &mut [Vec3], faces: &[ShrunkFace], diag: f64) -> Option<()> {
    let mut incident: Vec<Vec<usize>> = vec![Vec::new(); vertices.len()];
    for (fi, f) in faces.iter().enumerate() {
        for &vi in &f.vertices {
            incident[vi].push(fi);
        }
    }
    let plane_tol = 1.0e-6 * diag;
    for (vi, inc) in incident.iter().enumerate() {
        if inc.len() < 3 {
            return None;
        }
        let mut a = [[0.0; 3]; 3];
        let mut b = [0.0; 3];
        for &fi in inc {
            let n = faces[fi].normal;
            let d = faces[fi].offset;
            for r in 0..3 {
                b[r] += d * n[r];
                for c in 0..3 {
                    a[r][c] += n[r] * n[c];
                }
            }
        }
        let refined = solve_3x3(a, b)?;
        for &fi in inc {
            let resid = (dot(faces[fi].normal, refined) - faces[fi].offset).abs();
            if resid > plane_tol {
                return None;
            }
        }
        vertices[vi] = refined;
    }
    Some(())
}

type HalfEdgeMap = BTreeMap<(usize, usize), usize>;

/// Builds the manifold undirected edges and verifies every half-edge has an opposite twin,
/// non-degenerate length, and strictly convex dihedral angle.
fn build_and_verify_edges(
    vertices: &[Vec3],
    faces: &[ShrunkFace],
) -> Option<(Vec<ShrunkEdge>, HalfEdgeMap)> {
    let mut half_edges: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (fi, f) in faces.iter().enumerate() {
        let m = f.vertices.len();
        for k in 0..m {
            let a = f.vertices[k];
            let b = f.vertices[(k + 1) % m];
            if a == b || half_edges.insert((a, b), fi).is_some() {
                return None;
            }
        }
    }
    let mut edges = Vec::with_capacity(half_edges.len() / 2);
    for (&(a, b), &face_left) in &half_edges {
        let &face_right = half_edges.get(&(b, a))?;
        if face_left == face_right {
            return None;
        }
        if a > b {
            continue;
        }
        let edge_vec = sub(vertices[b], vertices[a]);
        let length = norm(edge_vec);
        if length <= 1.0e-7 {
            return None;
        }
        let dir = normalize(edge_vec)?;
        let n_l = faces[face_left].normal;
        let n_r = faces[face_right].normal;
        // Strict convexity along edge (a -> b): (n_L x n_R) · dir == sin(theta) > 0.
        let sin_theta = dot(cross(n_l, n_r), dir);
        if sin_theta <= 1.0e-6 {
            return None;
        }
        edges.push(ShrunkEdge {
            v_start: a,
            v_end: b,
            face_left,
            face_right,
        });
    }
    if edges.len() * 2 != half_edges.len() {
        return None;
    }
    Some((edges, half_edges))
}

/// Checks Euler characteristic `V - E + F == 2` and ensures every vertex has a single
/// closed fan of incident faces.
fn verify_euler_and_vertex_cycles(
    v_count: usize,
    faces: &[ShrunkFace],
    edges: &[ShrunkEdge],
    half_edges: &BTreeMap<(usize, usize), usize>,
) -> Option<()> {
    let chi = v_count as isize - edges.len() as isize + faces.len() as isize;
    if chi != 2 {
        return None;
    }
    let mut incident: Vec<Vec<usize>> = vec![Vec::new(); v_count];
    for (fi, f) in faces.iter().enumerate() {
        for &vi in &f.vertices {
            incident[vi].push(fi);
        }
    }
    for (vi, inc) in incident.iter().enumerate() {
        if inc.len() < 3 {
            return None;
        }
        let mut cur_face = inc[0];
        let mut visited = 0usize;
        for _ in 0..inc.len() {
            let f = &faces[cur_face];
            let pos = f.vertices.iter().position(|&v| v == vi)?;
            let prev_v = f.vertices[(pos + f.vertices.len() - 1) % f.vertices.len()];
            cur_face = *half_edges.get(&(vi, prev_v))?;
            visited += 1;
            if cur_face == inc[0] {
                break;
            }
        }
        if cur_face != inc[0] || visited != inc.len() {
            return None;
        }
    }
    Some(())
}

/// Computes the signed volume of `Q` and verifies the vertex centroid is strictly interior.
fn compute_volume_and_interior(vertices: &[Vec3], faces: &[ShrunkFace]) -> Option<(f64, Vec3)> {
    let inv_n = 1.0 / (vertices.len() as f64);
    let mut centroid = [0.0; 3];
    for &v in vertices {
        centroid = add(centroid, scale(v, inv_n));
    }
    let mut volume = 0.0;
    for f in faces {
        if dot(f.normal, centroid) >= f.offset {
            return None;
        }
        let p0 = vertices[f.vertices[0]];
        let poly_pts: Vec<Vec3> = f.vertices.iter().map(|&i| vertices[i]).collect();
        let area = 0.5 * signed_area2(f.normal, &poly_pts);
        volume += (1.0 / 3.0) * area * dot(f.normal, sub(p0, centroid));
    }
    Some((volume, centroid))
}
