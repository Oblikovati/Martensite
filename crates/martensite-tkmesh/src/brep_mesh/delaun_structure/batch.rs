//! Batched single-lock mesh queries and cavity edits for Delaunay triangulation.
use super::super::vertex_tool::inspector::read_vertex_from_array;
use super::*;
use martensite_tkernel::ncollection::DataMap;
use martensite_tkmath::gp::Xy;

impl DelaunConnectivity {
    pub(super) fn add_or_find_link(&mut self, edge: &BRepMeshEdge) -> Result<i32, Failure> {
        let key = MeshLinkKey::new(*edge);
        let found = self.links.find_index(&key);
        if found != 0 {
            let existing = self.links.find_key(found)?;
            let same =
                existing.first_node == edge.first_node() && existing.last_node == edge.last_node();
            return Ok(if same { found as i32 } else { -(found as i32) });
        }
        let index = self.insert_link(key)?;
        self.attach_link(index, edge)?;
        self.link_domain.add(index);
        Ok(index)
    }

    pub(super) fn append_and_attach_element(
        &mut self,
        element: &BRepMeshTriangle,
    ) -> Result<i32, Failure> {
        self.elements.append(*element);
        let index = self.elements.length();
        self.element_domain.add(index);
        self.attach_element(index, element)?;
        Ok(index)
    }

    #[inline]
    pub(super) fn element_nodes_and_movabilities(
        &self,
        element: &BRepMeshTriangle,
    ) -> Result<([i32; 3], [DegreeOfFreedom; 3]), Failure> {
        let first = self.links.find_key(element.edges[0] as usize)?;
        let second = self.links.find_key(element.edges[1] as usize)?;
        let third = self.links.find_key(element.edges[2] as usize)?;
        let mut nodes = [first.first_node, first.last_node, third.last_node];
        if !element.orientations[0] {
            nodes.swap(0, 1);
        }
        if element.orientations[2] {
            nodes[2] = third.first_node;
        }
        let movabilities = [first.movability(), second.movability(), third.movability()];
        Ok((nodes, movabilities))
    }

    pub(super) fn detach_and_delete_element(
        &mut self,
        index: i32,
    ) -> Result<BRepMeshTriangle, Failure> {
        let element = self.element(index)?;
        if element.movability != DegreeOfFreedom::Deleted {
            self.clean_element_in_place(index, &element)?;
            self.mark_deleted_in_place(index)?;
            self.element_domain.remove(index);
        }
        Ok(element)
    }

    fn mark_deleted_in_place(&mut self, index: i32) -> Result<(), Failure> {
        self.elements
            .change_value(index.wrapping_sub(1))
            .map_err(|e| e.into_failure("BRepMesh_DataStructureOfDelaun"))?
            .movability = DegreeOfFreedom::Deleted;
        Ok(())
    }

    fn clean_element_in_place(
        &mut self,
        index: i32,
        element: &BRepMeshTriangle,
    ) -> Result<(), Failure> {
        if element.movability != DegreeOfFreedom::Free {
            return Ok(());
        }
        for edge in element.edges {
            let pair = self.links.change_from_index(edge as usize)?;
            remove_from_pair(index, pair)?;
        }
        Ok(())
    }
}

fn remove_from_pair(index: i32, pair: &mut PairOfIndex) -> Result<(), Failure> {
    for position in 1..=pair.extent() {
        if pair.index(position)? == index {
            pair.remove_index(position)?;
            break;
        }
    }
    Ok(())
}

impl BRepMeshDataStructureOfDelaun {
    #[inline]
    pub(crate) fn with_nodes_read<R>(
        &self,
        f: impl FnOnce(&DynamicArray<BRepMeshVertex>) -> R,
    ) -> R {
        self.nodes.with_vertices_read(f)
    }

    #[inline]
    pub(crate) fn element_points_and_movabilities(
        &self,
        index: i32,
    ) -> Result<(BRepMeshTriangle, [Xy; 3], [DegreeOfFreedom; 3]), Failure> {
        let state = self.connectivity.read();
        let triangle = state.element(index)?;
        let (nodes, movabilities) = state.element_nodes_and_movabilities(&triangle)?;
        let points = self.with_nodes_read(|vertices| coords_of_3(vertices, nodes))?;
        Ok((triangle, points, movabilities))
    }

    pub(crate) fn find_containing_candidate(
        &self,
        candidates: &[i32],
        vertex: &BRepMeshVertex,
        squared_tolerance: f64,
    ) -> Result<Option<usize>, Failure> {
        let state = self.connectivity.read();
        let v_coord = *vertex.coord();
        let v_mov = vertex.movability();
        self.with_nodes_read(|vertices| {
            scan_candidates(
                &state,
                vertices,
                candidates,
                v_coord,
                v_mov,
                squared_tolerance,
            )
        })
    }

    pub(crate) fn snapshot_candidate_edges(
        &self,
        candidates: &[i32],
        skip_idx: usize,
        out: &mut [(i32, [i32; 3]); 8],
    ) -> Result<usize, Failure> {
        let state = self.connectivity.read();
        let mut count = 0;
        for (idx, &triangle_id) in candidates.iter().enumerate() {
            if idx != skip_idx {
                out[count] = (triangle_id, state.element(triangle_id)?.edges);
                count += 1;
            }
        }
        Ok(count)
    }

    pub(crate) fn remove_element_with_boundary(
        &self,
        index: i32,
        boundary: &mut DataMap<i32, bool>,
        exposed_neighbors: &mut [i32; 3],
    ) -> Result<(), Failure> {
        let mut state = self.connectivity.write();
        let element = state.detach_and_delete_element(index)?;
        toggle_boundary_links(&mut state, &element, boundary)?;
        *exposed_neighbors = exposed_boundary_neighbors(&state, &element.edges, boundary)?;
        Ok(())
    }

    #[inline]
    pub(crate) fn fan_edge_coords(
        &self,
        edge_id: i32,
        forward: bool,
    ) -> Result<([i32; 2], [Xy; 2]), Failure> {
        let nodes = self.oriented_link_endpoints(edge_id, forward)?;
        let coords = self.with_nodes_read(|vertices| coords_of_2(vertices, nodes))?;
        Ok((nodes, coords))
    }

    #[inline]
    fn oriented_link_endpoints(&self, edge_id: i32, forward: bool) -> Result<[i32; 2], Failure> {
        let state = self.connectivity.read();
        let link = state.links.find_key(edge_id as usize)?;
        Ok(if forward {
            [link.first_node, link.last_node]
        } else {
            [link.last_node, link.first_node]
        })
    }

    pub(crate) fn add_fan_links_and_element(
        &self,
        vertex: i32,
        nodes: [i32; 2],
        edge_id: i32,
        forward: bool,
        add_triangle: bool,
    ) -> Result<([i32; 3], i32), Failure> {
        let mut state = self.connectivity.write();
        let signed = add_fan_link_triple(&mut state, vertex, nodes, edge_id, forward)?;
        if !add_triangle {
            return Ok((signed, 0));
        }
        let tri = BRepMeshTriangle::new(
            signed.map(i32::wrapping_abs),
            signed.map(|id| id > 0),
            DegreeOfFreedom::Free,
        );
        Ok((signed, state.append_and_attach_element(&tri)?))
    }
}

fn toggle_boundary_links(
    state: &mut DelaunConnectivity,
    element: &BRepMeshTriangle,
    boundary: &mut DataMap<i32, bool>,
) -> Result<(), Failure> {
    for i in 0..3 {
        let edge = element.edges[i];
        if !boundary.bind(edge, element.orientations[i]) {
            boundary.unbind(&edge);
            state.remove_link(edge, false)?;
        }
    }
    Ok(())
}

fn exposed_boundary_neighbors(
    state: &DelaunConnectivity,
    edges: &[i32; 3],
    boundary: &DataMap<i32, bool>,
) -> Result<[i32; 3], Failure> {
    let mut exposed = [-1; 3];
    for i in 0..3 {
        if boundary.is_bound(&edges[i]) {
            let pair = *state.links.find_from_index(edges[i] as usize)?;
            exposed[i] = first_pair_neighbor(pair);
        }
    }
    Ok(exposed)
}

#[inline]
fn first_pair_neighbor(pair: PairOfIndex) -> i32 {
    if pair.is_empty() {
        return -1;
    }
    pair.first_index()
}

fn add_fan_link_triple(
    state: &mut DelaunConnectivity,
    vertex: i32,
    nodes: [i32; 2],
    edge_id: i32,
    forward: bool,
) -> Result<[i32; 3], Failure> {
    let e0 = state.add_or_find_link(&BRepMeshEdge::new(vertex, nodes[0], DegreeOfFreedom::Free))?;
    let e1 = if forward { edge_id } else { -edge_id };
    let e2 = state.add_or_find_link(&BRepMeshEdge::new(nodes[1], vertex, DegreeOfFreedom::Free))?;
    Ok([e0, e1, e2])
}

#[inline]
fn coords_of_2(
    vertices: &DynamicArray<BRepMeshVertex>,
    nodes: [i32; 2],
) -> Result<[Xy; 2], Failure> {
    Ok([
        *read_vertex_from_array(vertices, nodes[0])?.coord(),
        *read_vertex_from_array(vertices, nodes[1])?.coord(),
    ])
}

#[inline]
fn coords_of_3(
    vertices: &DynamicArray<BRepMeshVertex>,
    nodes: [i32; 3],
) -> Result<[Xy; 3], Failure> {
    Ok([
        *read_vertex_from_array(vertices, nodes[0])?.coord(),
        *read_vertex_from_array(vertices, nodes[1])?.coord(),
        *read_vertex_from_array(vertices, nodes[2])?.coord(),
    ])
}

fn scan_candidates(
    state: &DelaunConnectivity,
    vertices: &DynamicArray<BRepMeshVertex>,
    candidates: &[i32],
    v_coord: Xy,
    v_mov: DegreeOfFreedom,
    squared_tolerance: f64,
) -> Result<Option<usize>, Failure> {
    let p = martensite_tkernel::precision::p_confusion();
    let query = CandidateQuery::new(v_coord, v_mov, squared_tolerance, p * p);
    for (idx, &triangle_id) in candidates.iter().enumerate() {
        let triangle = state.element(triangle_id)?;
        let (nodes, movabilities) = state.element_nodes_and_movabilities(&triangle)?;
        let points = coords_of_3(vertices, nodes)?;
        if query.accepts(&points, &triangle.edges, &movabilities) {
            return Ok(Some(idx));
        }
    }
    Ok(None)
}

#[derive(Clone, Copy)]
struct CandidateQuery {
    coord: Xy,
    movability: DegreeOfFreedom,
    sq_tol: f64,
    sq_precision: f64,
}

impl CandidateQuery {
    #[inline]
    fn new(coord: Xy, movability: DegreeOfFreedom, sq_tol: f64, sq_precision: f64) -> Self {
        Self {
            coord,
            movability,
            sq_tol,
            sq_precision,
        }
    }

    #[inline]
    fn accepts(
        &self,
        points: &[Xy; 3],
        edge_ids: &[i32; 3],
        movabilities: &[DegreeOfFreedom; 3],
    ) -> bool {
        let Some((cross, sq_len)) = non_negative_half_planes(points, self.coord, self.sq_precision)
        else {
            return false;
        };
        let (n, sq_min) = nearest_triangle_edge(&cross, &sq_len);
        let constrained = movabilities[n] != DegreeOfFreedom::Free;
        if sq_min <= self.sq_tol {
            return !constrained;
        }
        !(constrained
            && edge_ids[n] != 0
            && self.movability == DegreeOfFreedom::Free
            && cross[n] < sq_len[n] / 5.0)
    }
}

// Negated `>=` rejects negative and NaN cross products in one branch.
#[inline]
#[allow(clippy::neg_cmp_op_on_partial_ord)]
fn non_negative_half_planes(
    points: &[Xy; 3],
    v_coord: Xy,
    sq_precision: f64,
) -> Option<([f64; 3], [f64; 3])> {
    let mut cross = [0.0; 3];
    let mut sq_len = [0.0; 3];
    for i in 0..3 {
        let edge = points[(i + 1) % 3] - points[i];
        sq_len[i] = edge.square_modulus();
        if sq_len[i] <= sq_precision {
            return None;
        }
        cross[i] = edge.crossed(v_coord - points[i]);
        if !(cross[i] >= 0.0) {
            return None;
        }
    }
    Some((cross, sq_len))
}

#[inline]
fn nearest_triangle_edge(cross: &[f64; 3], sq_len: &[f64; 3]) -> (usize, f64) {
    let mut nearest = 0;
    let mut squared_min = f64::MAX;
    for i in 0..3 {
        let dist = cross[i] * cross[i] / sq_len[i];
        if dist < squared_min {
            nearest = i;
            squared_min = dist;
        }
    }
    (nearest, squared_min)
}
