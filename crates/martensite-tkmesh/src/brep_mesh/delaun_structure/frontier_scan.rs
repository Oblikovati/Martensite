//! Stack-first frontier-reachability walk under a single connectivity read lock.
use super::*;

impl BRepMeshDataStructureOfDelaun {
    pub(crate) fn is_link_bound_to_frontier(&self, node: i32, link: i32) -> Result<bool, Failure> {
        let state = self.connectivity.read();
        let mut stack = SmallIntStack::with_first(link);
        let mut visited = SmallIntSet::default();
        while let Some(current) = stack.pop() {
            let adjacent = *state.links.find_from_index(current as usize)?;
            if adjacent.is_empty() {
                return Ok(false);
            }
            if visit_adjacent_links(&state, node, current, adjacent, &mut visited, &mut stack)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn visit_adjacent_links(
    state: &DelaunConnectivity,
    node: i32,
    current: i32,
    adjacent: PairOfIndex,
    visited: &mut SmallIntSet,
    stack: &mut SmallIntStack,
) -> Result<bool, Failure> {
    for position in 1..=adjacent.extent() {
        let tri_id = adjacent.index(position)?;
        if tri_id >= 0 && visit_triangle_edges(state, node, current, tri_id, visited, stack)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn visit_triangle_edges(
    state: &DelaunConnectivity,
    node: i32,
    current: i32,
    tri_id: i32,
    visited: &mut SmallIntSet,
    stack: &mut SmallIntStack,
) -> Result<bool, Failure> {
    for edge_id in state.element(tri_id)?.edges {
        if edge_id != current && inspect_incident_edge(state, node, edge_id, visited, stack)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn inspect_incident_edge(
    state: &DelaunConnectivity,
    node: i32,
    edge_id: i32,
    visited: &mut SmallIntSet,
    stack: &mut SmallIntStack,
) -> Result<bool, Failure> {
    let key = state.links.find_key(edge_id as usize)?;
    if key.first_node != node && key.last_node != node {
        return Ok(false);
    }
    if key.movability() != DegreeOfFreedom::Free {
        return Ok(true);
    }
    if visited.insert(edge_id) {
        stack.push(edge_id);
    }
    Ok(false)
}

#[derive(Default)]
struct SmallIntStack {
    inline: [i32; 16],
    len: usize,
    spill: Vec<i32>,
}

impl SmallIntStack {
    fn with_first(first: i32) -> Self {
        let mut stack = Self::default();
        stack.inline[0] = first;
        stack.len = 1;
        stack
    }

    fn push(&mut self, value: i32) {
        if self.spill.is_empty() && self.len < self.inline.len() {
            self.inline[self.len] = value;
            self.len += 1;
            return;
        }
        if self.spill.is_empty() {
            self.spill.extend_from_slice(&self.inline[..self.len]);
        }
        self.spill.push(value);
    }

    fn pop(&mut self) -> Option<i32> {
        if !self.spill.is_empty() {
            return self.spill.pop();
        }
        if self.len == 0 {
            return None;
        }
        self.len -= 1;
        Some(self.inline[self.len])
    }
}

#[derive(Default)]
struct SmallIntSet {
    inline: [i32; 16],
    len: usize,
    spill: Vec<i32>,
}

impl SmallIntSet {
    fn insert(&mut self, value: i32) -> bool {
        if self.contains(value) {
            return false;
        }
        if self.spill.is_empty() && self.len < self.inline.len() {
            self.inline[self.len] = value;
            self.len += 1;
            return true;
        }
        if self.spill.is_empty() {
            self.spill.extend_from_slice(&self.inline[..self.len]);
        }
        self.spill.push(value);
        true
    }

    fn contains(&self, value: i32) -> bool {
        if self.spill.is_empty() {
            return self.inline[..self.len].contains(&value);
        }
        self.spill.contains(&value)
    }
}
