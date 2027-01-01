//! The task layout shared by the parallel steps of `BRepExtrema_DistShapeShape`: the
//! index bands, the per-task solutions and the runner of `OSD_Parallel::For`.
use super::ShapeMaps;
use super::prepared::{PairPrepared, PreparedMapKind};
use crate::brep_extrema::BRepExtremaSolutionElem;
use martensite_tkbrep::toptools::IndexedMapOfShape;
use martensite_tkernel::message::{ProgressRange, ProgressScope};
use martensite_tkernel::osd::{Parallel, ThreadPool};
use martensite_tkernel::standard::Failure;
use martensite_tkmath::bnd::BoundingBox3;
use std::sync::{Mutex, MutexGuard};

/// One map-to-map step: the maps, the boxes and any prepared pools of both sides.
pub(super) struct MapPair<'a> {
    pub(super) map1: &'a IndexedMapOfShape,
    pub(super) map2: &'a IndexedMapOfShape,
    pub(super) boxes1: &'a [BoundingBox3],
    pub(super) boxes2: &'a [BoundingBox3],
    prepared1: Option<PreparedMapKind<'a>>,
    prepared2: Option<PreparedMapKind<'a>>,
}

impl<'a> MapPair<'a> {
    pub(super) fn prepared_pair(&self, i1: usize, i2: usize) -> PairPrepared<'a> {
        PairPrepared {
            first: self.prepared1.map(|kind| kind.at(i1)),
            second: self.prepared2.map(|kind| kind.at(i2)),
        }
    }

    pub(super) fn vertices_edges(maps1: &'a ShapeMaps, maps2: &'a ShapeMaps) -> Self {
        Self {
            map1: &maps1.vertices,
            map2: &maps2.edges,
            boxes1: &maps1.vertex_boxes,
            boxes2: &maps2.edge_boxes,
            prepared1: None,
            prepared2: Some(PreparedMapKind::Edges(&maps2.prepared)),
        }
    }

    pub(super) fn edges_vertices(maps1: &'a ShapeMaps, maps2: &'a ShapeMaps) -> Self {
        Self {
            map1: &maps1.edges,
            map2: &maps2.vertices,
            boxes1: &maps1.edge_boxes,
            boxes2: &maps2.vertex_boxes,
            prepared1: Some(PreparedMapKind::Edges(&maps1.prepared)),
            prepared2: None,
        }
    }

    pub(super) fn vertices_faces(maps1: &'a ShapeMaps, maps2: &'a ShapeMaps) -> Self {
        Self {
            map1: &maps1.vertices,
            map2: &maps2.faces,
            boxes1: &maps1.vertex_boxes,
            boxes2: &maps2.face_boxes,
            prepared1: None,
            prepared2: Some(PreparedMapKind::Faces(&maps2.prepared)),
        }
    }

    pub(super) fn faces_vertices(maps1: &'a ShapeMaps, maps2: &'a ShapeMaps) -> Self {
        Self {
            map1: &maps1.faces,
            map2: &maps2.vertices,
            boxes1: &maps1.face_boxes,
            boxes2: &maps2.vertex_boxes,
            prepared1: Some(PreparedMapKind::Faces(&maps1.prepared)),
            prepared2: None,
        }
    }

    pub(super) fn edges_edges(maps1: &'a ShapeMaps, maps2: &'a ShapeMaps) -> Self {
        Self {
            map1: &maps1.edges,
            map2: &maps2.edges,
            boxes1: &maps1.edge_boxes,
            boxes2: &maps2.edge_boxes,
            prepared1: None,
            prepared2: None,
        }
    }

    pub(super) fn edges_faces(maps1: &'a ShapeMaps, maps2: &'a ShapeMaps) -> Self {
        Self {
            map1: &maps1.edges,
            map2: &maps2.faces,
            boxes1: &maps1.edge_boxes,
            boxes2: &maps2.face_boxes,
            prepared1: None,
            prepared2: None,
        }
    }

    pub(super) fn faces_edges(maps1: &'a ShapeMaps, maps2: &'a ShapeMaps) -> Self {
        Self {
            map1: &maps1.faces,
            map2: &maps2.edges,
            boxes1: &maps1.face_boxes,
            boxes2: &maps2.edge_boxes,
            prepared1: None,
            prepared2: None,
        }
    }

    pub(super) fn faces_faces(maps1: &'a ShapeMaps, maps2: &'a ShapeMaps) -> Self {
        Self {
            map1: &maps1.faces,
            map2: &maps2.faces,
            boxes1: &maps1.face_boxes,
            boxes2: &maps2.face_boxes,
            prepared1: None,
            prepared2: None,
        }
    }
}

/// `BRepExtrema_CheckPair`: a pair of sub-shape indices and the distance of their boxes.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct CheckPair {
    pub(super) index1: i32,
    pub(super) index2: i32,
    pub(super) distance: f64,
}

/// One slot of `ThreadSolution`: the solutions of a task and its distance (DBL_MAX
/// until the task starts).
pub(super) struct TaskSolution {
    pub(super) shape1: Vec<BRepExtremaSolutionElem>,
    pub(super) shape2: Vec<BRepExtremaSolutionElem>,
    pub(super) dist: f64,
}

impl Default for TaskSolution {
    fn default() -> Self {
        Self {
            shape1: Vec::new(),
            shape2: Vec::new(),
            dist: f64::MAX,
        }
    }
}

impl TaskSolution {
    /// The solutions `pair` at `dist` offered to a task: a smaller distance (by more
    /// than `eps`) replaces the task solutions, an equal one (within it) is appended
    /// and lowers the task distance.
    pub(super) fn offer(
        &mut self,
        dist: f64,
        eps: f64,
        pair: impl FnOnce() -> (Vec<BRepExtremaSolutionElem>, Vec<BRepExtremaSolutionElem>),
    ) {
        if dist < self.dist - eps {
            (self.shape1, self.shape2) = pair();
            self.dist = dist;
        } else if (dist - self.dist).abs() < eps {
            let (shape1, shape2) = pair();
            self.shape1.extend(shape1);
            self.shape2.extend(shape2);
            if self.dist > dist {
                self.dist = dist;
            }
        }
    }
}

/// The lock of a slot; a poisoned slot is recovered (a task never panics while it holds
/// its slot, the failure transport panics after the slot is released).
pub(super) fn lock<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// The number of threads of the default pool (`OSD_ThreadPool::DefaultPool()->NbThreads()`),
/// which sizes the tasks whether the run is parallel or not.
pub(super) fn nb_threads() -> i32 {
    ThreadPool::default_pool(-1).nb_threads()
}

/// `(int)std::ceil((double)a / b)`.
fn ceil_div(a: i32, b: i32) -> i32 {
    (f64::from(a) / f64::from(b)).ceil() as i32
}

/// The bands `[First, Last]` (from 1) of `count` indices: one per thread, or bands of
/// `min(count, min_size)` indices when the thread bands would be smaller; the last band
/// is cut at `count` (the `IndexBand` arrays of DistanceVertVert and DistanceMapMap).
pub(super) fn index_bands(count: i32, min_size: i32) -> Vec<(i32, i32)> {
    let min_task_size: i32 = count.min(min_size);
    let mut nb_tasks: i32 = nb_threads();
    let mut task_size: i32 = ceil_div(count, nb_tasks);
    if task_size < min_task_size {
        task_size = min_task_size;
        nb_tasks = ceil_div(count, task_size);
    }
    let mut first: i32 = 1;
    let mut bands: Vec<(i32, i32)> = Vec::with_capacity(nb_tasks.max(0) as usize);
    for _ in 0..nb_tasks {
        if count < first + task_size - 1 {
            task_size = count - first + 1;
        }
        bands.push((first, first + task_size - 1));
        first += task_size;
    }
    bands
}

/// `OSD_Parallel::For(0, nbTasks, functor, !isMultiThread)`: in the caller, in order,
/// when forced or for a single task (a failure stops the loop and is returned as is);
/// on the default pool otherwise, where a failure is caught by the pool and returned
/// as Standard_ProgramError, as the native launcher does.
pub(super) fn run_tasks(
    nb_tasks: i32,
    is_multi_thread: bool,
    task: impl Fn(i32) -> Result<(), Failure> + Sync,
) -> Result<(), Failure> {
    if !is_multi_thread || nb_tasks <= 1 {
        for index in 0..nb_tasks {
            task(index)?;
        }
        return Ok(());
    }
    let pooled = |index: i32| {
        if let Err(failure) = task(index) {
            // The pool transports a task exception as a panic payload (OSD port).
            std::panic::panic_any(failure);
        }
    };
    Parallel::for_range(0, nb_tasks, pooled, false)
}

/// The scope of a functor (`Scope(theRange, name, n)`) is created by the caller; this
/// is its `Ranges` array: one step of the scope per task, each behind its own lock so
/// the tasks can open their scopes in parallel.
pub(super) fn task_ranges<'s>(
    scope: &'s ProgressScope<'s>,
    nb_tasks: usize,
) -> Vec<Mutex<ProgressRange<'s>>> {
    (0..nb_tasks).map(|_| Mutex::new(scope.next(1.0))).collect()
}
