//! Stack-only Hamiltonian cycle detector for simple polygonal wires ($3 \le k \le 16$ edges).
use super::explore::is_oriented;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{Edge, Shape, ShapeIterator, Vertex, Wire};
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::top_abs::ShapeEnum;

pub(super) const MAX_SIMPLE_CYCLE_EDGES: usize = 16;

pub(super) fn count_oriented_wire_edges(wire: &Wire) -> Result<(usize, Option<Edge>), Failure> {
    let mut oriented: usize = 0;
    let mut only_edge: Option<Edge> = None;
    let mut exp = Explorer::new(wire, ShapeEnum::Edge, ShapeEnum::Shape)?;
    while exp.more() {
        let current = exp.current();
        if is_oriented(current) {
            oriented += 1;
            only_edge = (oriented == 1).then(|| Edge::unchecked(current.clone()));
        }
        exp.next()?;
    }
    Ok((oriented, only_edge))
}

/// Certified simple head-to-tail cycle of $3 \le k \le 16$ direct oriented edges with
/// pairwise-distinct non-null vertices and $\max \text{tol}(V_i) \ge \text{Confusion}()$.
pub(super) struct SimpleWireCycle {
    pub(super) ordered_edges: [Edge; MAX_SIMPLE_CYCLE_EDGES],
    pub(super) first_vertex: Vertex,
    pub(super) end_vertex: Vertex,
    pub(super) count: usize,
}

pub(super) fn detect_simple_wire_cycle(wire: &Shape) -> Result<Option<SimpleWireCycle>, Failure> {
    let Some((edges, count)) = collect_direct_oriented_edges(wire)? else {
        return Ok(None);
    };
    let Some((starts, ends)) = collect_distinct_vertices(&edges, count)? else {
        return Ok(None);
    };
    if !max_vertex_tolerance_ok(&starts, count)? {
        return Ok(None);
    }
    let Some((ordered_edges, last_idx)) = trace_hamiltonian_cycle(&edges, &starts, &ends, count)
    else {
        return Ok(None);
    };
    Ok(Some(SimpleWireCycle {
        ordered_edges,
        first_vertex: starts[0].clone(),
        end_vertex: ends[last_idx].clone(),
        count,
    }))
}

fn collect_direct_oriented_edges(
    wire: &Shape,
) -> Result<Option<([Edge; MAX_SIMPLE_CYCLE_EDGES], usize)>, Failure> {
    let mut edges: [Edge; MAX_SIMPLE_CYCLE_EDGES] = std::array::from_fn(|_| Edge::default());
    let mut count = 0usize;
    let mut iter = ShapeIterator::new(wire, true, true);
    while let Ok(child) = iter.value() {
        if child.shape_type()? != ShapeEnum::Edge
            || !is_oriented(child)
            || count == MAX_SIMPLE_CYCLE_EDGES
        {
            return Ok(None);
        }
        edges[count] = Edge::unchecked(child.clone());
        count += 1;
        iter.next();
    }
    Ok((count >= 3).then_some((edges, count)))
}

type EndpointArrays = (
    [Vertex; MAX_SIMPLE_CYCLE_EDGES],
    [Vertex; MAX_SIMPLE_CYCLE_EDGES],
);

fn collect_distinct_vertices(
    edges: &[Edge; MAX_SIMPLE_CYCLE_EDGES],
    count: usize,
) -> Result<Option<EndpointArrays>, Failure> {
    let mut starts: [Vertex; MAX_SIMPLE_CYCLE_EDGES] = std::array::from_fn(|_| Vertex::default());
    let mut ends: [Vertex; MAX_SIMPLE_CYCLE_EDGES] = std::array::from_fn(|_| Vertex::default());
    for i in 0..count {
        let (s, e) = topexp::vertices(&edges[i], true);
        if s.is_null() || e.is_null() || s.is_same(&e) {
            return Ok(None);
        }
        if starts[..i].iter().any(|prev| s.is_same(prev)) {
            return Ok(None);
        }
        (starts[i], ends[i]) = (s, e);
    }
    Ok(Some((starts, ends)))
}

fn max_vertex_tolerance_ok(
    starts: &[Vertex; MAX_SIMPLE_CYCLE_EDGES],
    count: usize,
) -> Result<bool, Failure> {
    let mut max_tol = 0.0_f64;
    for vertex in &starts[..count] {
        max_tol = max_tol.max(BRepTool::vertex_tolerance(vertex)?);
    }
    Ok(max_tol >= precision::confusion())
}

fn trace_hamiltonian_cycle(
    edges: &[Edge; MAX_SIMPLE_CYCLE_EDGES],
    starts: &[Vertex; MAX_SIMPLE_CYCLE_EDGES],
    ends: &[Vertex; MAX_SIMPLE_CYCLE_EDGES],
    count: usize,
) -> Option<([Edge; MAX_SIMPLE_CYCLE_EDGES], usize)> {
    let mut ordered: [Edge; MAX_SIMPLE_CYCLE_EDGES] = std::array::from_fn(|_| Edge::default());
    let mut visited_mask = 0u32;
    let mut curr = 0usize;
    let mut last_idx = 0usize;
    for slot in &mut ordered[..count] {
        if (visited_mask & (1u32 << curr)) != 0 {
            return None;
        }
        visited_mask |= 1u32 << curr;
        last_idx = curr;
        *slot = edges[curr].clone();
        curr = (0..count).find(|&next| starts[next].is_same(&ends[curr]))?;
    }
    (curr == 0 && visited_mask == (1u32 << count) - 1).then_some((ordered, last_idx))
}
