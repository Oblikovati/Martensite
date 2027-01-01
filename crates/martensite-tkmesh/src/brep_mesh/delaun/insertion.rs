//! Temporary enclosing-triangle construction used before vertex insertion.
use super::triangle_build::loop_edges;
use super::{BRepMeshDelaun, BRepMeshEdge, BRepMeshVertex, DegreeOfFreedom};
use martensite_tkernel::{ncollection::DataMap, standard::Failure};
use martensite_tkmath::gp::Xy;

impl BRepMeshDelaun {
    /// Fan triangles from a node across free polygon edges; `delaun.create_triangles_probe(5,&mut edges)?`.
    #[doc(hidden)]
    pub fn create_triangles_probe(
        &mut self,
        vertex: i32,
        polygon: &mut DataMap<i32, bool>,
    ) -> Result<(), Failure> {
        self.create_triangles(vertex, polygon)
    }

    /// Build an enclosing triangle for a finite box; `delaun.build_super_mesh([0.,0.,2.,2.])?`.
    #[doc(hidden)]
    pub fn build_super_mesh(&mut self, bounds: [f64; 4]) -> Result<([i32; 3], [i32; 3]), Failure> {
        let points = super_vertices(bounds);
        let nodes = self.add_super_vertices(points)?;
        let edges = self.add_super_edges(nodes)?;
        Ok((nodes, edges))
    }

    /// Add the first interior point to the enclosing triangle; `delaun.build_super_fan([0.,0.,2.,2.], Xy::new(1.,1.))?`.
    #[doc(hidden)]
    pub fn build_super_fan(
        &mut self,
        bounds: [f64; 4],
        point: Xy,
    ) -> Result<(i32, [i32; 3]), Failure> {
        let vertex = self
            .mesh_ref()?
            .add_node(&BRepMeshVertex::new(point, 0, DegreeOfFreedom::Free), true)?;
        let (_, edges) = self.build_super_mesh(bounds)?;
        let mut boundary = loop_edges();
        bind_super_edges(edges, &mut boundary);
        self.add_fan_triangles(vertex, &boundary)?;
        Ok((vertex, edges))
    }

    fn add_fan_triangles(
        &mut self,
        vertex: i32,
        boundary: &DataMap<i32, bool>,
    ) -> Result<(), Failure> {
        for (edge, forward) in boundary.items() {
            self.add_fan_triangle(vertex, *edge, *forward)?;
        }
        Ok(())
    }

    pub(super) fn create_triangles(
        &mut self,
        vertex: i32,
        polygon: &mut DataMap<i32, bool>,
    ) -> Result<(), Failure> {
        let mut links = Vec::new();
        let mut external = Vec::new();
        self.fan_polygon_entries(vertex, polygon, &mut links, &mut external)?;
        polygon.clear(false);
        self.remove_external_triangle_fans(&external, polygon)?;
        self.remove_unattached_fan_edges(polygon)?;
        self.recover_fan_holes(&links)
    }

    fn fan_polygon_entries(
        &mut self,
        vertex: i32,
        polygon: &DataMap<i32, bool>,
        links: &mut Vec<i32>,
        external: &mut Vec<i32>,
    ) -> Result<(), Failure> {
        if polygon.is_empty() {
            return Ok(());
        }
        let point_coord = *self.get_vertex(vertex)?.coord();
        if polygon.extent() <= 16 {
            return self.fan_stack_entries((vertex, point_coord), polygon, links, external);
        }
        let entries: Vec<(i32, bool)> = polygon.items().map(|(e, f)| (*e, *f)).collect();
        for (edge, forward) in entries {
            self.create_polygon_fan((vertex, point_coord), (edge, forward), links, external)?;
        }
        Ok(())
    }

    fn fan_stack_entries(
        &mut self,
        center: (i32, Xy),
        polygon: &DataMap<i32, bool>,
        links: &mut Vec<i32>,
        external: &mut Vec<i32>,
    ) -> Result<(), Failure> {
        let mut stack_entries = [(0_i32, false); 16];
        for (dst, (&edge, &forward)) in stack_entries.iter_mut().zip(polygon.items()) {
            *dst = (edge, forward);
        }
        for &entry in &stack_entries[..polygon.extent()] {
            self.create_polygon_fan(center, entry, links, external)?;
        }
        Ok(())
    }

    fn create_polygon_fan(
        &mut self,
        (v, pt): (i32, Xy),
        (eid, fwd): (i32, bool),
        links: &mut Vec<i32>,
        ext: &mut Vec<i32>,
    ) -> Result<(), Failure> {
        let (nodes, coords) = self.mesh_ref()?.fan_edge_coords(eid, fwd)?;
        let m = compute_fan_metrics(pt, coords);
        if m.is_degenerate() {
            return Ok(());
        }
        let vis = m.first_side > 0. && m.last_side > 0.;
        let (fan, tri) = self.add_fan_links_or_triangle(v, nodes, eid, fwd, vis)?;
        if vis {
            return self.bind_fan_circle(tri, [coords[0], pt, coords[1]]);
        }
        record_external_fan(eid, fwd, fan, &m, links, ext);
        Ok(())
    }

    #[inline]
    fn add_fan_links_or_triangle(
        &self,
        v: i32,
        nodes: [i32; 2],
        eid: i32,
        fwd: bool,
        vis: bool,
    ) -> Result<([i32; 3], i32), Failure> {
        self.mesh_ref()?
            .add_fan_links_and_element(v, nodes, eid, fwd, vis)
    }

    #[inline]
    fn bind_fan_circle(&mut self, tri_index: i32, points: [Xy; 3]) -> Result<(), Failure> {
        if self.initialized_circles && !self.circles.bind_points(tri_index, &points)? {
            self.mesh_ref()?.remove_element(tri_index)?;
        }
        Ok(())
    }

    fn remove_external_triangle_fans(
        &mut self,
        external: &[i32],
        polygon: &mut DataMap<i32, bool>,
    ) -> Result<(), Failure> {
        for edge in external {
            let adjacent = self.mesh_ref()?.elements_connected_to(*edge)?;
            if !adjacent.is_empty() {
                self.delete_triangle(adjacent.first_index(), polygon)?;
            }
        }
        Ok(())
    }

    fn remove_unattached_fan_edges(&self, polygon: &DataMap<i32, bool>) -> Result<(), Failure> {
        for (&edge, _) in polygon.items() {
            if self.mesh_ref()?.elements_connected_to(edge)?.is_empty() {
                self.mesh_ref()?.remove_link(edge, false)?;
            }
        }
        Ok(())
    }

    fn recover_fan_holes(&mut self, links: &[i32]) -> Result<(), Failure> {
        for signed_link in links {
            let edge_id = signed_link.abs();
            if self.get_edge(edge_id)?.movability() != DegreeOfFreedom::Deleted {
                self.mesh_left_polygon(edge_id, *signed_link > 0, None)?;
            }
        }
        Ok(())
    }

    fn add_fan_triangle(&mut self, vertex: i32, edge: i32, forward: bool) -> Result<(), Failure> {
        let nodes = self.fan_nodes(edge, forward)?;
        let [point, first, last] = self.mesh_ref()?.get_nodes_3([vertex, nodes[0], nodes[1]])?;
        let direction = *last.coord() - *first.coord();
        let length = direction.modulus();
        if length < martensite_tkernel::precision::p_confusion() {
            return Ok(());
        }
        let unit = direction / length;
        let sides = [
            (*first.coord() - *point.coord()).crossed(unit),
            unit.crossed(*point.coord() - *last.coord()),
        ];
        self.add_visible_fan(vertex, nodes, edge, forward, sides)
    }

    fn fan_nodes(&self, edge: i32, forward: bool) -> Result<[i32; 2], Failure> {
        let link = self.get_edge(edge)?;
        Ok(if forward {
            [link.first_node(), link.last_node()]
        } else {
            [link.last_node(), link.first_node()]
        })
    }

    fn add_visible_fan(
        &mut self,
        vertex: i32,
        nodes: [i32; 2],
        edge: i32,
        forward: bool,
        sides: [f64; 2],
    ) -> Result<(), Failure> {
        if !validate_initial_fan_sides(sides)? {
            return Ok(());
        }
        let first = self.add_free_link(vertex, nodes[0])?;
        let last = self.add_free_link(nodes[1], vertex)?;
        let oriented_edge = if forward { edge } else { -edge };
        self.add_signed_triangle([first, oriented_edge, last], [nodes[0], vertex, nodes[1]])
    }

    fn add_super_vertices(&mut self, points: [Xy; 3]) -> Result<[i32; 3], Failure> {
        let mut nodes = [0; 3];
        for (slot, point) in nodes.iter_mut().zip(points) {
            *slot = self
                .mesh_ref()?
                .add_node(&BRepMeshVertex::new(point, 0, DegreeOfFreedom::Free), false)?;
            self.auxiliary.append(*slot);
        }
        Ok(nodes)
    }

    fn add_super_edges(&mut self, nodes: [i32; 3]) -> Result<[i32; 3], Failure> {
        for index in 0..3 {
            let next = (index + 1) % 3;
            self.super_edges[index] = self.mesh_ref()?.add_link(&BRepMeshEdge::new(
                nodes[index],
                nodes[next],
                DegreeOfFreedom::Free,
            ))?;
        }
        Ok(self.super_edges)
    }
}

struct PolygonFanMetrics {
    edge_length: f64,
    first_side: f64,
    last_side: f64,
    first_link_sq: f64,
    last_link_sq: f64,
}

impl PolygonFanMetrics {
    fn degenerate(edge_length: f64) -> Self {
        Self {
            edge_length,
            first_side: 0.,
            last_side: 0.,
            first_link_sq: 0.,
            last_link_sq: 0.,
        }
    }

    #[inline]
    fn is_degenerate(&self) -> bool {
        let tolerance = martensite_tkernel::precision::p_confusion();
        self.edge_length < tolerance
            || self.first_side.abs() < tolerance
            || self.last_side.abs() < tolerance
    }
}

#[inline]
fn compute_fan_metrics(point: Xy, [first, last]: [Xy; 2]) -> PolygonFanMetrics {
    let direction = last - first;
    let edge_length = direction.modulus();
    if edge_length < martensite_tkernel::precision::p_confusion() {
        return PolygonFanMetrics::degenerate(edge_length);
    }
    let unit = direction / edge_length;
    let first_link = first - point;
    let last_link = point - last;
    PolygonFanMetrics {
        edge_length,
        first_side: first_link.crossed(unit),
        last_side: unit.crossed(last_link),
        first_link_sq: first_link.square_modulus(),
        last_link_sq: last_link.square_modulus(),
    }
}

#[inline]
fn record_external_fan(
    edge_id: i32,
    forward: bool,
    fan_edges: [i32; 3],
    metrics: &PolygonFanMetrics,
    links: &mut Vec<i32>,
    external: &mut Vec<i32>,
) {
    links.push(if forward { edge_id } else { -edge_id });
    external.push(if metrics.first_link_sq > metrics.last_link_sq {
        fan_edges[0].abs()
    } else {
        fan_edges[2].abs()
    });
}

fn validate_initial_fan_sides(sides: [f64; 2]) -> Result<bool, Failure> {
    let tol = martensite_tkernel::precision::p_confusion();
    if sides[0].abs() < tol || sides[1].abs() < tol {
        return Ok(false);
    }
    if sides[0] < 0. || sides[1] < 0. {
        let msg = format!(
            "Delaun initial fan sides={sides:?}; expected a point inside the supertriangle"
        );
        return Err(Failure::with_type("Standard_DomainError", &msg, ""));
    }
    Ok(true)
}

fn bind_super_edges(edges: [i32; 3], boundary: &mut DataMap<i32, bool>) {
    for edge in edges {
        boundary.bind(edge.abs(), edge > 0);
    }
}

fn super_vertices([min_x, min_y, max_x, max_y]: [f64; 4]) -> [Xy; 3] {
    let delta_x = max_x - min_x;
    let delta_y = max_y - min_y;
    let delta_min = delta_x.min(delta_y);
    let delta_max = delta_x.max(delta_y);
    let delta = delta_x + delta_y;
    [
        Xy::new((min_x + max_x) / 2., max_y + delta_max),
        Xy::new(min_x - delta, min_y - delta_min),
        Xy::new(max_x + delta, min_y - delta_min),
    ]
}
