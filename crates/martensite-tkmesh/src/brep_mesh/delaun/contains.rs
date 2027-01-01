use super::{BRepMeshDelaun, BRepMeshVertex, DegreeOfFreedom};
use martensite_tkernel::standard::Failure;
use martensite_tkmath::gp::Xy;

struct TriangleDistances {
    cross: [f64; 3],
    squared_lengths: [f64; 3],
    nearest: usize,
    squared_min: f64,
}

impl BRepMeshDelaun {
    /// Native signed half-plane containment and nearest constrained edge; `triangulator.contains(1,&vertex,1e-18,&mut edge)?`.
    pub fn contains(
        &self,
        index: i32,
        vertex: &BRepMeshVertex,
        tolerance: f64,
        edge_on: &mut i32,
    ) -> Result<bool, Failure> {
        *edge_on = 0;
        let (tri, points, movs) = self.mesh_ref()?.element_points_and_movabilities(index)?;
        let Some(dist) = triangle_distances(&points, *vertex.coord()) else {
            return Ok(false);
        };
        Ok(contained_by_edges(
            &dist, tolerance, &movs, &tri.edges, edge_on,
        ))
    }
}

fn triangle_distances(points: &[Xy; 3], vertex: Xy) -> Option<TriangleDistances> {
    let sq_tol = {
        let p = martensite_tkernel::precision::p_confusion();
        p * p
    };
    let mut result = TriangleDistances {
        cross: [0.; 3],
        squared_lengths: [0.; 3],
        nearest: 0,
        squared_min: f64::MAX,
    };
    for i in 0..3 {
        let edge = points[(i + 1) % 3] - points[i];
        if !measure_triangle_edge(&mut result, i, edge, vertex - points[i], sq_tol) {
            return None;
        }
    }
    Some(result)
}

fn classify_nearest(
    distances: &TriangleDistances,
    tolerance: f64,
    constrained: bool,
    index: i32,
    edge_on: &mut i32,
) -> bool {
    let n = distances.nearest;
    if distances.squared_min > tolerance {
        if constrained && distances.cross[n] < distances.squared_lengths[n] / 5. {
            *edge_on = index;
        }
        return true;
    }
    if constrained {
        return false;
    }
    *edge_on = index;
    true
}

fn contained_by_edges(
    distances: &TriangleDistances,
    tolerance: f64,
    movabilities: &[DegreeOfFreedom; 3],
    indices: &[i32; 3],
    edge_on: &mut i32,
) -> bool {
    let nearest = distances.nearest;
    if !classify_nearest(
        distances,
        tolerance,
        movabilities[nearest] != DegreeOfFreedom::Free,
        indices[nearest],
        edge_on,
    ) {
        return false;
    }
    distances.cross.iter().all(|distance| *distance >= 0.)
}

fn measure_triangle_edge(
    result: &mut TriangleDistances,
    index: usize,
    edge: Xy,
    relative: Xy,
    tolerance: f64,
) -> bool {
    result.squared_lengths[index] = edge.square_modulus();
    if result.squared_lengths[index] <= tolerance {
        return false;
    }
    result.cross[index] = edge.crossed(relative);
    let distance = result.cross[index] * result.cross[index] / result.squared_lengths[index];
    if distance < result.squared_min {
        result.nearest = index;
        result.squared_min = distance;
    }
    true
}
