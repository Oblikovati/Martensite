//! Delaunay node insertion with constrained face boundaries.
use super::base::{BaseMeshAlgoData, ConstrainedBaseMeshAlgoHooks};
use super::generator::MeshGenerator;
use super::node_insertion::{
    NodeInsertionData, NodeInsertionHooks, node_insertion_hooks, node_insertion_init_data_structure,
};
use super::surface_eval::FastSurfaceEval;
use crate::brep_mesh::classifier::BatchWireClassifier;
use crate::brep_mesh::{BRepMeshDelaun, DegreeOfFreedom, GeomTool, RangeSplitter, SurfaceNodes};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::top_abs::State;
use martensite_tkmath::gp::Point2;
use std::marker::PhantomData;

/// The node-insertion algorithms that add surface nodes to the Delaunay mesh.
pub trait DelaunayInsertionHooks: NodeInsertionHooks {
    /// `IsPreProcessSurfaceNodes()`; `algo.is_pre_process_surface_nodes()`.
    fn is_pre_process_surface_nodes(&self) -> bool;
}

/// `delaunay_insertion_init_data_structure`: the node-insertion
/// structure, then (when pre-processing) the surface nodes registered before meshing.
pub fn delaunay_insertion_init_data_structure<A: DelaunayInsertionHooks + ?Sized>(
    algo: &mut A,
) -> Result<bool, Failure> {
    if !node_insertion_init_data_structure(algo)? {
        return Ok(false);
    }
    if algo.is_pre_process_surface_nodes() {
        let nodes = generate_surface_nodes(algo)?;
        register_surface_nodes(algo, &nodes)?;
    }
    Ok(true)
}

/// Compute `GeomTool::cells_count` for the face surface, deflection and
/// splitter.
pub fn delaunay_insertion_cells_count<A: DelaunayInsertionHooks + ?Sized>(
    algo: &A,
    vertices_nb: i32,
) -> Result<(i32, i32), Failure> {
    let face = algo.base_data().get_dface();
    GeomTool::cells_count(
        &face.get_surface().into_upcast(),
        vertices_nb,
        face.get_deflection(),
        Some(algo.insertion().get_range_splitter().range_state()),
    )
}

/// `delaunay_insertion_post_process`: the base post-process
/// (with a default range, as natively), then the surface nodes inserted into the mesh
/// unless they were registered beforehand.
pub fn delaunay_insertion_post_process<A: DelaunayInsertionHooks + ?Sized, G: MeshGenerator>(
    algo: &mut A,
    mesher: &mut BRepMeshDelaun,
    range: &ProgressRange<'_>,
) -> Result<(), Failure> {
    if !range.more() {
        return Ok(());
    }
    G::post_process_mesh(algo, mesher, &ProgressRange::default())?;
    if !algo.is_pre_process_surface_nodes() {
        let nodes = generate_surface_nodes(algo)?;
        insert_nodes(algo, &nodes, mesher, range)?;
    }
    Ok(())
}

fn generate_surface_nodes<A: DelaunayInsertionHooks + ?Sized>(
    algo: &mut A,
) -> Result<SurfaceNodes, Failure> {
    let parameters = *algo.base_data().get_parameters();
    algo.insertion_mut()
        .range_splitter_mut()
        .generate_surface_nodes(&parameters)
}

/// `insertNodes`: the nodes classified inside registered as free nodes and inserted
/// into the mesh; whether any was (false on a user break).
pub fn insert_nodes<A: DelaunayInsertionHooks + ?Sized>(
    algo: &mut A,
    nodes: &SurfaceNodes,
    mesher: &mut BRepMeshDelaun,
    range: &ProgressRange<'_>,
) -> Result<bool, Failure> {
    let Some(list) = nodes.get().filter(|list| !list.is_empty()) else {
        return Ok(false);
    };
    let mut indices = collect_inside_indices(algo, list)?;
    mesher.add_vertices(&mut indices, range)?;
    if !range.more() {
        return Ok(false);
    }
    Ok(!indices.is_empty())
}

fn collect_inside_indices<A: DelaunayInsertionHooks + ?Sized>(
    algo: &mut A,
    list: &martensite_tkernel::ncollection::List<Point2>,
) -> Result<Vec<i32>, Failure> {
    let eval = FastSurfaceEval::from_face(algo.base_data().get_dface())?;
    let classifier = algo.insertion().get_classifier().clone();
    let Some(classifier_ref) = classifier.get() else {
        return Ok(Vec::new());
    };
    let mut indices = Vec::with_capacity(list.len());
    classifier_ref
        .with_batch(|batch| push_inside_indices(algo, batch, &eval, list, &mut indices))?;
    Ok(indices)
}

fn push_inside_indices<A: DelaunayInsertionHooks + ?Sized>(
    algo: &mut A,
    batch: &BatchWireClassifier<'_>,
    eval: &FastSurfaceEval,
    list: &martensite_tkernel::ncollection::List<Point2>,
    indices: &mut Vec<i32>,
) -> Result<(), Failure> {
    for point in list.iter() {
        if let Some(index) = register_inside_fast(algo, batch, eval, *point)? {
            indices.push(index);
        }
    }
    Ok(())
}

/// `registerSurfaceNodes`: the nodes classified inside registered as free nodes.
fn register_surface_nodes<A: DelaunayInsertionHooks + ?Sized>(
    algo: &mut A,
    nodes: &SurfaceNodes,
) -> Result<bool, Failure> {
    let Some(list) = nodes.get().filter(|list| !list.is_empty()) else {
        return Ok(false);
    };
    let eval = FastSurfaceEval::from_face(algo.base_data().get_dface())?;
    let classifier = algo.insertion().get_classifier().clone();
    let Some(classifier_ref) = classifier.get() else {
        return Ok(false);
    };
    classifier_ref.with_batch(|batch| {
        let mut added = false;
        for point in list.iter() {
            added |= register_inside_fast(algo, batch, &eval, *point)?.is_some();
        }
        Ok(added)
    })
}

/// A free node at `point` (and its surface point) when the classifier keeps it.
#[inline]
fn register_inside_fast<A: DelaunayInsertionHooks + ?Sized>(
    algo: &mut A,
    classifier: &BatchWireClassifier<'_>,
    eval: &FastSurfaceEval,
    point: Point2,
) -> Result<Option<i32>, Failure> {
    if classifier.perform(point) != State::In {
        return Ok(None);
    }
    let point_3d = eval.value(point)?;
    algo.register_node(point_3d, point, DegreeOfFreedom::Free, false)
        .map(Some)
}

/// `DelaunayNodeInsertionMeshAlgo<RangeSplitter, BaseAlgo>`: node insertion
/// with the surface nodes of the splitter added after (or before) the base mesh;
/// `DelaunayNodeInsertionMeshAlgo::<SphereRangeSplitter, DelaunayGenerator>::default()`.
pub struct DelaunayNodeInsertionMeshAlgo<R: RangeSplitter, G: MeshGenerator> {
    data: BaseMeshAlgoData,
    insertion: NodeInsertionData<R>,
    pre_process_surface_nodes: bool,
    generator: PhantomData<G>,
}

impl<R: RangeSplitter + Default, G: MeshGenerator> Default for DelaunayNodeInsertionMeshAlgo<R, G> {
    fn default() -> Self {
        Self {
            data: BaseMeshAlgoData::default(),
            insertion: NodeInsertionData::default(),
            pre_process_surface_nodes: false,
            generator: PhantomData,
        }
    }
}

impl<R: RangeSplitter, G: MeshGenerator> DelaunayNodeInsertionMeshAlgo<R, G> {
    /// `SetPreProcessSurfaceNodes`: register the surface nodes before the base mesh
    /// instead of inserting them after it; `algo.set_pre_process_surface_nodes(true)`.
    pub fn set_pre_process_surface_nodes(&mut self, value: bool) {
        self.pre_process_surface_nodes = value;
    }
    fn init_structure(&mut self) -> Result<bool, Failure> {
        delaunay_insertion_init_data_structure(self)
    }
}

node_insertion_hooks!(DelaunayNodeInsertionMeshAlgo);

impl<R: RangeSplitter, G: MeshGenerator> DelaunayInsertionHooks
    for DelaunayNodeInsertionMeshAlgo<R, G>
{
    fn is_pre_process_surface_nodes(&self) -> bool {
        self.pre_process_surface_nodes
    }
}

impl<R: RangeSplitter, G: MeshGenerator> ConstrainedBaseMeshAlgoHooks
    for DelaunayNodeInsertionMeshAlgo<R, G>
{
    fn get_cells_count(&mut self, vertices_nb: i32) -> Result<(i32, i32), Failure> {
        delaunay_insertion_cells_count(self, vertices_nb)
    }
    fn post_process_mesh(
        &mut self,
        mesher: &mut BRepMeshDelaun,
        range: &ProgressRange<'_>,
    ) -> Result<(), Failure> {
        delaunay_insertion_post_process::<Self, G>(self, mesher, range)
    }
    fn try_skip_post_process(&mut self, range: &ProgressRange<'_>) -> Result<bool, Failure> {
        if !range.more() {
            return Ok(true);
        }
        if !G::is_noop_post_process() {
            return Ok(false);
        }
        if self.pre_process_surface_nodes {
            return Ok(true);
        }
        let nodes = generate_surface_nodes(self)?;
        Ok(nodes.get().is_none_or(|list| list.is_empty()))
    }
}
