//! Native indexed-vertex ordering used before Delaunay insertion.
use super::BRepMeshDelaun;
use martensite_tkernel::standard::Failure;
use std::cmp::Ordering;

#[derive(Clone, Copy)]
struct ProjectedIndex {
    index: i32,
    projection: f64,
}

impl BRepMeshDelaun {
    /// Sort vertex IDs by `(x + y)` heap order; `delaun.sort_vertex_indices(&mut [1,2])?`.
    #[doc(hidden)]
    pub fn sort_vertex_indices(&self, indices: &mut [i32]) -> Result<(), Failure> {
        if indices.len() <= 16 {
            let mut stack = [ProjectedIndex {
                index: 0,
                projection: 0.0,
            }; 16];
            let slice = &mut stack[..indices.len()];
            self.fill_projected_indices(indices, slice)?;
            sort_projected_in_place(indices, slice);
            return Ok(());
        }
        let mut projected = vec![
            ProjectedIndex {
                index: 0,
                projection: 0.0,
            };
            indices.len()
        ];
        self.fill_projected_indices(indices, &mut projected)?;
        sort_projected_in_place(indices, &mut projected);
        Ok(())
    }

    fn fill_projected_indices(
        &self,
        indices: &[i32],
        out: &mut [ProjectedIndex],
    ) -> Result<(), Failure> {
        let mesh = self.mesh_ref()?;
        for (&index, dst) in indices.iter().zip(out.iter_mut()) {
            let coord = *mesh.get_node(index)?.coord();
            *dst = ProjectedIndex {
                index,
                projection: coord.x() + coord.y(),
            };
        }
        Ok(())
    }
}

fn sort_projected_in_place(indices: &mut [i32], projected: &mut [ProjectedIndex]) {
    make_native_heap(projected);
    sort_native_heap(projected);
    for (index, entry) in indices.iter_mut().zip(projected.iter()) {
        *index = entry.index;
    }
}

fn make_native_heap(entries: &mut [ProjectedIndex]) {
    if entries.len() < 2 {
        return;
    }
    let mut parent = (entries.len() - 2) / 2;
    loop {
        let value = entries[parent];
        adjust_heap(entries, parent, entries.len(), value);
        if parent == 0 {
            return;
        }
        parent -= 1;
    }
}

fn sort_native_heap(entries: &mut [ProjectedIndex]) {
    let mut end = entries.len();
    while end > 1 {
        end -= 1;
        let value = entries[end];
        entries[end] = entries[0];
        adjust_heap(entries, 0, end, value);
    }
}

fn adjust_heap(entries: &mut [ProjectedIndex], hole: usize, length: usize, value: ProjectedIndex) {
    let top = hole;
    let mut hole = hole;
    let mut child = 2 * (hole + 1);
    while child < length {
        if entries[child].projection < entries[child - 1].projection {
            child -= 1;
        }
        entries[hole] = entries[child];
        hole = child;
        child = 2 * (hole + 1);
    }
    if child == length {
        entries[hole] = entries[child - 1];
        hole = child - 1;
    }
    while hole > top {
        let parent = (hole - 1) / 2;
        if entries[parent].projection.partial_cmp(&value.projection) != Some(Ordering::Less) {
            break;
        }
        entries[hole] = entries[parent];
        hole = parent;
    }
    entries[hole] = value;
}
