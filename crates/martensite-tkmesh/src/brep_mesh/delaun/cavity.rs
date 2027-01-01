//! Order-preserving connected circumcircle cavity expansion (`O(C log C)` for large cavities).
use super::BRepMeshDelaun;
use super::triangle_build::LoopEdges;
use martensite_tkernel::standard::Failure;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Default)]
pub(super) struct CavityScratch {
    stamp: Vec<u32>,
    pos: Vec<u32>,
    generation: u32,
    heap: BinaryHeap<Reverse<usize>>,
}

impl CavityScratch {
    pub(super) fn reset_for_reuse(&mut self) {
        self.heap.clear();
    }

    fn next_generation(&mut self, max_element: usize) -> u32 {
        if self.stamp.len() <= max_element {
            self.stamp.resize(max_element + 1, 0);
            self.pos.resize(max_element + 1, 0);
        }
        if self.generation == u32::MAX {
            self.stamp.fill(0);
            self.generation = 1;
        } else {
            self.generation += 1;
        }
        self.generation
    }

    fn prepare_candidates(&mut self, candidates: &[i32], skip: usize, max_id: i32) -> bool {
        if max_id <= 0 {
            return false;
        }
        let epoch = self.next_generation(max_id as usize);
        self.heap.clear();
        for (idx, &tid) in candidates.iter().enumerate() {
            if idx != skip && !self.stamp_candidate(tid, idx, max_id, epoch) {
                return false;
            }
        }
        true
    }

    #[inline]
    fn stamp_candidate(&mut self, tid: i32, idx: usize, max_id: i32, epoch: u32) -> bool {
        if tid <= 0 || tid > max_id || self.stamp[tid as usize] == epoch {
            return false;
        }
        self.stamp[tid as usize] = epoch;
        self.pos[tid as usize] = idx as u32;
        true
    }

    #[inline]
    fn enqueue_exposed(&mut self, exposed: [i32; 3]) {
        let epoch = self.generation;
        for neighbor in exposed {
            if neighbor <= 0 {
                continue;
            }
            let slot = neighbor as usize;
            if slot < self.stamp.len() && self.stamp[slot] == epoch {
                self.stamp[slot] = 0;
                self.heap.push(Reverse(self.pos[slot] as usize));
            }
        }
    }

    #[inline]
    fn pop_next(&mut self) -> Option<usize> {
        self.heap.pop().map(|Reverse(idx)| idx)
    }
}

impl BRepMeshDelaun {
    pub(super) fn expand_cavity_from(
        &mut self,
        insert_idx: usize,
        candidates: &mut Vec<i32>,
        boundary: &mut LoopEdges,
    ) -> Result<(), Failure> {
        let initial_exposed = self.delete_triangle_exposing(candidates[insert_idx], boundary)?;
        if candidates.len() <= 1 {
            return Ok(());
        }
        if candidates.len() <= 9 {
            return self.expand_small_cavity(insert_idx, candidates, boundary);
        }
        let max_id = self.mesh_ref()?.nb_elements();
        if self
            .scratch_cavity
            .prepare_candidates(candidates, insert_idx, max_id)
        {
            return self.expand_indexed_cavity(candidates, boundary, initial_exposed);
        }
        self.expand_fallback_cavity(insert_idx, candidates, boundary)
    }

    fn delete_triangle_exposing(
        &mut self,
        triangle_id: i32,
        boundary: &mut LoopEdges,
    ) -> Result<[i32; 3], Failure> {
        if self.initialized_circles {
            self.circles.delete(triangle_id)?;
        }
        let mut exposed = [-1; 3];
        self.mesh_ref()?
            .remove_element_with_boundary(triangle_id, boundary, &mut exposed)?;
        Ok(exposed)
    }

    fn expand_small_cavity(
        &mut self,
        insert_idx: usize,
        candidates: &[i32],
        boundary: &mut LoopEdges,
    ) -> Result<(), Failure> {
        let mut stack_cands = [(0_i32, [0_i32; 3]); 8];
        let count =
            self.mesh_ref()?
                .snapshot_candidate_edges(candidates, insert_idx, &mut stack_cands)?;
        let remaining = &mut stack_cands[..count];
        while let Some(slot) = next_bound_slot(remaining, boundary) {
            let victim = remaining[slot].0;
            remaining[slot].0 = 0;
            self.delete_triangle(victim, boundary)?;
        }
        Ok(())
    }

    fn expand_indexed_cavity(
        &mut self,
        candidates: &[i32],
        boundary: &mut LoopEdges,
        initial_exposed: [i32; 3],
    ) -> Result<(), Failure> {
        self.scratch_cavity.enqueue_exposed(initial_exposed);
        while let Some(idx) = self.scratch_cavity.pop_next() {
            let exposed = self.delete_triangle_exposing(candidates[idx], boundary)?;
            self.scratch_cavity.enqueue_exposed(exposed);
        }
        Ok(())
    }

    fn expand_fallback_cavity(
        &mut self,
        insert_idx: usize,
        candidates: &mut Vec<i32>,
        boundary: &mut LoopEdges,
    ) -> Result<(), Failure> {
        candidates.remove(insert_idx);
        while let Some((index, victim)) = self.find_adjacent_fallback(candidates, boundary)? {
            self.delete_triangle(victim, boundary)?;
            candidates.remove(index);
        }
        Ok(())
    }

    fn find_adjacent_fallback(
        &self,
        candidates: &[i32],
        boundary: &LoopEdges,
    ) -> Result<Option<(usize, i32)>, Failure> {
        for (index, &triangle_id) in candidates.iter().enumerate() {
            let triangle = self.get_triangle(triangle_id)?;
            if triangle.edges.iter().any(|edge| boundary.is_bound(edge)) {
                return Ok(Some((index, triangle_id)));
            }
        }
        Ok(None)
    }
}

#[inline]
fn next_bound_slot(remaining: &[(i32, [i32; 3])], boundary: &LoopEdges) -> Option<usize> {
    remaining
        .iter()
        .position(|(tid, edges)| *tid != 0 && edges.iter().any(|edge| boundary.is_bound(edge)))
}
