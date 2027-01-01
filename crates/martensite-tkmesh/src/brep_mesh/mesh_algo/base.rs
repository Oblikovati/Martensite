//! Shared face meshing stages and boundary-constraint hooks.
use super::collect::UsedNodeTable;
use crate::brep_mesh::{
    BRepMeshDataStructureOfDelaun, BRepMeshDelaun, BRepMeshEdge, BRepMeshVertex, DegreeOfFreedom,
};
use crate::brep_mesh_data::MeshAllocator;
use crate::imesh_data::{EdgeHandle, FaceHandle, PCurveHandle, Status};
use crate::imesh_tools::MeshParameters;
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::ncollection::{INC_DEFAULT_BLOCK_SIZE, IncrementalAllocatorObject};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkmath::gp::{Point2, Point3};

/// The protected and private data of `BaseMeshAlgo`, live during one Perform.
#[derive(Default)]
pub struct BaseMeshAlgoData {
    face: FaceHandle,
    parameters: MeshParameters,
    allocator: MeshAllocator,
    scratch_allocator: MeshAllocator,
    structure: Handle<BRepMeshDataStructureOfDelaun>,
    scratch_structure: Handle<BRepMeshDataStructureOfDelaun>,
    scratch_delaun: Option<BRepMeshDelaun>,
    /// `VectorOfPnt`: the 3d points, indexed from 0 by `Location3d`.
    nodes_map: Vec<Point3>,
    /// `DMapOfIntegerInteger myUsedNodes`: structure node to triangulation node.
    used_nodes: UsedNodeTable,
}

impl BaseMeshAlgoData {
    /// `getDFace()`; `data.get_dface()`.
    pub fn get_dface(&self) -> &FaceHandle {
        &self.face
    }
    /// `getParameters()`; `data.get_parameters().deflection`.
    pub fn get_parameters(&self) -> &MeshParameters {
        &self.parameters
    }
    /// `getAllocator()`; `data.get_allocator()`.
    pub fn get_allocator(&self) -> &MeshAllocator {
        &self.allocator
    }
    /// `getStructure()`; `data.get_structure().nb_nodes()`.
    pub fn get_structure(&self) -> &Handle<BRepMeshDataStructureOfDelaun> {
        &self.structure
    }
    /// `getNodesMap()`: the registered 3d points; `data.get_nodes_map().len()`.
    pub fn get_nodes_map(&self) -> &[Point3] {
        &self.nodes_map
    }

    /// The Perform prologue: reuse or create an arena, structure, nodes map and used nodes.
    fn start(&mut self, face: &FaceHandle, parameters: &MeshParameters) {
        self.face = face.clone();
        self.parameters = *parameters;
        let initial_nodes = estimate_face_nodes(face);
        self.init_or_reuse_structure(initial_nodes);
        self.nodes_map.clear();
        self.nodes_map.reserve(initial_nodes as usize);
        self.used_nodes.clear();
    }

    fn init_or_reuse_structure(&mut self, initial_nodes: i32) {
        let reused_alloc = std::mem::take(&mut self.scratch_allocator);
        let reused_struct = std::mem::take(&mut self.scratch_structure);
        if !reused_alloc.is_null() && !reused_struct.is_null() {
            self.allocator = reused_alloc;
            self.structure = reused_struct;
            return;
        }
        self.scratch_delaun = None;
        self.allocator = Handle::new(IncrementalAllocatorObject::new(INC_DEFAULT_BLOCK_SIZE));
        self.structure = Handle::new(BRepMeshDataStructureOfDelaun::new(
            &self.allocator,
            initial_nodes,
        ));
    }

    /// The Perform epilogue: no link to the face or the structure is kept.
    fn finish(&mut self) {
        self.face = FaceHandle::default();
        self.parameters = MeshParameters::default();
        self.nodes_map.clear();
        self.used_nodes.clear();
        if let Some(delaun) = self.scratch_delaun.as_mut() {
            delaun.reset_for_reuse();
        }
        let structure = std::mem::take(&mut self.structure);
        let allocator = std::mem::take(&mut self.allocator);
        if !self.try_stash_structure(structure, allocator) {
            self.scratch_delaun = None;
        }
    }

    fn try_stash_structure(
        &mut self,
        structure: Handle<BRepMeshDataStructureOfDelaun>,
        allocator: MeshAllocator,
    ) -> bool {
        if structure.ref_count() != 1 {
            return false;
        }
        let (Some(mesh_ref), Some(arena)) = (structure.get(), allocator.get()) else {
            return false;
        };
        mesh_ref.reset_for_reuse();
        if arena.resource().reset(false).is_err() {
            return false;
        }
        self.scratch_allocator = allocator;
        self.scratch_structure = structure;
        true
    }

    pub(super) fn take_scratch_delaun(&mut self) -> Option<BRepMeshDelaun> {
        self.scratch_delaun.take()
    }

    pub(super) fn recycle_scratch_delaun(&mut self, mut delaun: BRepMeshDelaun) {
        delaun.reset_for_reuse();
        self.scratch_delaun = Some(delaun);
    }
}

fn wire_sample_count(face: &FaceHandle, wire_index: i32) -> i32 {
    let Ok(wire) = face.get_wire(wire_index) else {
        return 0;
    };
    let mut total = 0_i32;
    for edge_index in 0..wire.edges_nb() {
        let points = wire
            .get_edge(edge_index)
            .map(|ptr| ptr.upgrade().get_curve().parameters_nb().saturating_sub(1))
            .unwrap_or(1);
        total = total.saturating_add(points.max(1));
    }
    total
}

fn estimate_face_nodes(face: &FaceHandle) -> i32 {
    let mut count = 0_i32;
    for wire_index in 0..face.wires_nb() {
        count = count.saturating_add(wire_sample_count(face, wire_index));
    }
    count.clamp(4, 100)
}

/// Overridable face meshing stages over shared base state.
/// The `base_*` functions expose the default implementations to specialized stages.
pub trait BaseMeshAlgoHooks {
    /// The base data; `algo.base_data().get_structure()`.
    fn base_data(&self) -> &BaseMeshAlgoData;
    /// The base data, mutable; `algo.base_data_mut()`.
    fn base_data_mut(&mut self) -> &mut BaseMeshAlgoData;

    /// `registerNode`; `algo.register_node(point, uv, DegreeOfFreedom::Free, false)?`.
    fn register_node(
        &mut self,
        point: Point3,
        point_2d: Point2,
        movability: DegreeOfFreedom,
        force: bool,
    ) -> Result<i32, Failure> {
        base_register_node(self, point, point_2d, movability, force)
    }
    /// `addNodeToStructure`; `algo.add_node_to_structure(uv, 0, DegreeOfFreedom::Free, false)?`.
    fn add_node_to_structure(
        &mut self,
        point: Point2,
        location_3d: i32,
        movability: DegreeOfFreedom,
        force: bool,
    ) -> Result<i32, Failure> {
        let vertex = BRepMeshVertex::new(point.xy(), location_3d, movability);
        self.base_data().structure.add_node(&vertex, force)
    }
    /// `getNodePoint2d`: the node coordinates; `algo.get_node_point2d(&vertex)`.
    fn get_node_point2d(&self, vertex: &BRepMeshVertex) -> Point2 {
        Point2::from(*vertex.coord())
    }
    /// `initDataStructure`; `algo.init_data_structure()?`.
    fn init_data_structure(&mut self) -> Result<bool, Failure> {
        base_init_data_structure(self)
    }
    /// `generateMesh` (pure virtual); `algo.generate_mesh(&range)?`.
    fn generate_mesh(&mut self, range: &ProgressRange<'_>) -> Result<(), Failure>;
}

/// The two virtual members `ConstrainedBaseMeshAlgo` adds, with their native
/// defaults.
pub trait ConstrainedBaseMeshAlgoHooks: BaseMeshAlgoHooks {
    /// `getCellsCount`: `(-1, -1)`, the default circle grid; `algo.get_cells_count(10)?`.
    fn get_cells_count(&mut self, _vertices_nb: i32) -> Result<(i32, i32), Failure> {
        Ok((-1, -1))
    }
    /// `postProcessMesh`: nothing; `algo.post_process_mesh(&mut mesher, &range)?`.
    fn post_process_mesh(
        &mut self,
        _mesher: &mut BRepMeshDelaun,
        _range: &ProgressRange<'_>,
    ) -> Result<(), Failure> {
        Ok(())
    }
    /// Complete post-processing without instantiating `BRepMeshDelaun` when no refinement applies.
    fn try_skip_post_process(&mut self, _range: &ProgressRange<'_>) -> Result<bool, Failure> {
        Ok(false)
    }
}

/// Run meshing stages, preserving their face status and releasing the face link even on failure;
/// `base_perform(&mut algo, &face, &parameters, &range)`.
pub fn base_perform<A: BaseMeshAlgoHooks + ?Sized>(
    algo: &mut A,
    face: &FaceHandle,
    parameters: &MeshParameters,
    range: &ProgressRange<'_>,
) {
    algo.base_data_mut().start(face, parameters);
    // A failed stage leaves its face status available to the caller; no
    // triangulation is published from that failed stage.
    let _caught: Result<(), Failure> = perform_steps(algo, range);
    algo.base_data_mut().finish();
}

fn perform_steps<A: BaseMeshAlgoHooks + ?Sized>(
    algo: &mut A,
    range: &ProgressRange<'_>,
) -> Result<(), Failure> {
    if !algo.init_data_structure()? || !range.more() {
        return Ok(());
    }
    algo.generate_mesh(range)?;
    commit_surface_triangulation(algo)
}

/// `base_register_node`: frontier and fixed nodes are pre-bound to
/// their own index so pcurve indices stay valid in the compact triangulation.
pub fn base_register_node<A: BaseMeshAlgoHooks + ?Sized>(
    algo: &mut A,
    point: Point3,
    point_2d: Point2,
    movability: DegreeOfFreedom,
    force: bool,
) -> Result<i32, Failure> {
    let length = algo.base_data().nodes_map.len() as i32;
    let node_index = algo.add_node_to_structure(point_2d, length, movability, force)?;
    if node_index > length {
        let data = algo.base_data_mut();
        data.nodes_map.push(point);
        if movability != DegreeOfFreedom::Free {
            data.used_nodes.bind(node_index, node_index);
        }
    }
    Ok(node_index)
}

/// `base_init_data_structure`: the frontier nodes and links of every
/// wire that does not self-intersect.
pub fn base_init_data_structure<A: BaseMeshAlgoHooks + ?Sized>(
    algo: &mut A,
) -> Result<bool, Failure> {
    let face = algo.base_data().face.clone();
    for wire_index in 0..face.wires_nb() {
        let wire = face.get_wire(wire_index)?;
        if wire.status().is_set(Status::SelfIntersectingWire) {
            continue;
        }
        for edge_index in 0..wire.edges_nb() {
            let edge = wire.get_edge(edge_index)?.upgrade();
            let orientation = wire.get_edge_orientation(edge_index)?;
            let pcurve = edge.get_pcurve_for(&face.downgrade(), orientation)?;
            register_wire_pcurve(algo, &edge, &pcurve, wire_index)?;
            register_other_pcurves(algo, &edge, &pcurve)?;
        }
    }
    Ok(true)
}

/// The nodes and constraint links of the pcurve of one wire occurrence of an edge.
fn register_wire_pcurve<A: BaseMeshAlgoHooks + ?Sized>(
    algo: &mut A,
    edge: &EdgeHandle,
    pcurve: &PCurveHandle,
    wire_index: i32,
) -> Result<(), Failure> {
    let orientation = fix_seam_edge_orientation(algo.base_data(), edge, pcurve)?;
    let curve = edge.get_curve();
    let mut previous = -1;
    for idx in 0..pcurve.parameters_nb() {
        let node = register_pcurve_sample(algo, &curve, pcurve, idx)?;
        if previous != -1 && previous != node {
            add_wire_link(algo.base_data(), previous, node, orientation, wire_index)?;
        }
        previous = node;
    }
    Ok(())
}

fn register_pcurve_sample<A: BaseMeshAlgoHooks + ?Sized>(
    algo: &mut A,
    curve: &crate::imesh_data::CurveHandle,
    pcurve: &PCurveHandle,
    point_index: i32,
) -> Result<i32, Failure> {
    let node = algo.register_node(
        curve.get_point(point_index)?,
        pcurve.get_point(point_index)?,
        DegreeOfFreedom::Frontier,
        false,
    )?;
    pcurve.set_index(point_index, node)?;
    Ok(node)
}

/// A link of a wire; a link that already existed in an inner wire becomes fixed
/// ("prevent holes around wire of zero area").
fn add_wire_link(
    data: &BaseMeshAlgoData,
    first: i32,
    last: i32,
    orientation: Orientation,
    wire_index: i32,
) -> Result<(), Failure> {
    let links_nb = data.structure.nb_links();
    let link = add_link_to_mesh(&data.structure, first, last, orientation)?;
    if wire_index != 0 && link <= links_nb {
        data.structure
            .set_link_movability(link, DegreeOfFreedom::Fixed)?;
    }
    Ok(())
}

/// The other pcurves of the edge on this face get node indices (for their polygons
/// on triangulation) but no constraint.
fn register_other_pcurves<A: BaseMeshAlgoHooks + ?Sized>(
    algo: &mut A,
    edge: &EdgeHandle,
    pcurve: &PCurveHandle,
) -> Result<(), Failure> {
    let face = algo.base_data().face.downgrade();
    let curve = edge.get_curve();
    for other_index in edge.get_pcurves(&face)? {
        let other = edge.get_pcurve(other_index)?;
        if other.object_address() != pcurve.object_address() {
            register_all_pcurve_samples(algo, &curve, &other)?;
        }
    }
    Ok(())
}

fn register_all_pcurve_samples<A: BaseMeshAlgoHooks + ?Sized>(
    algo: &mut A,
    curve: &crate::imesh_data::CurveHandle,
    pcurve: &PCurveHandle,
) -> Result<(), Failure> {
    for idx in 0..pcurve.parameters_nb() {
        register_pcurve_sample(algo, curve, pcurve, idx)?;
    }
    Ok(())
}

/// `addLinkToMesh`: reversed frontier, internal fixed or forward frontier link; the
/// absolute link index.
fn add_link_to_mesh(
    structure: &Handle<BRepMeshDataStructureOfDelaun>,
    first: i32,
    last: i32,
    orientation: Orientation,
) -> Result<i32, Failure> {
    let edge = match orientation {
        Orientation::Reversed => BRepMeshEdge::new(last, first, DegreeOfFreedom::Frontier),
        Orientation::Internal => BRepMeshEdge::new(first, last, DegreeOfFreedom::Fixed),
        _ => BRepMeshEdge::new(first, last, DegreeOfFreedom::Frontier),
    };
    Ok(structure.add_link(&edge)?.abs())
}

/// `fixSeamEdgeOrientation`: INTERNAL when another pcurve of the edge on this face
/// has both ends within Precision::Confusion() of the ends of this one.
fn fix_seam_edge_orientation(
    data: &BaseMeshAlgoData,
    edge: &EdgeHandle,
    pcurve: &PCurveHandle,
) -> Result<Orientation, Failure> {
    for index in 0..edge.pcurves_nb() {
        let other = edge.get_pcurve(index)?;
        if other.get_face().object_address() != data.face.object_address()
            || other.object_address() == pcurve.object_address()
        {
            continue;
        }
        if ends_coincide(pcurve, &other)? {
            return Ok(Orientation::Internal);
        }
    }
    Ok(pcurve.get_orientation())
}

/// Both ends of `first` within the square confusion of an end of `second`.
fn ends_coincide(first: &PCurveHandle, second: &PCurveHandle) -> Result<bool, Failure> {
    let (a1, a2) = (
        first.get_point(0)?,
        first.get_point(first.parameters_nb() - 1)?,
    );
    let (b1, b2) = (
        second.get_point(0)?,
        second.get_point(second.parameters_nb() - 1)?,
    );
    let dist1 = a1.square_distance(b1).min(a1.square_distance(b2));
    let dist2 = a2.square_distance(b1).min(a2.square_distance(b2));
    let tolerance = precision::square_confusion();
    Ok(dist1 < tolerance && dist2 < tolerance)
}

/// `commitSurfaceTriangulation`: Failure status without domain triangle, else the
/// triangulation stored in the face.
fn commit_surface_triangulation<A: BaseMeshAlgoHooks + ?Sized>(
    algo: &mut A,
) -> Result<(), Failure> {
    let Some(triangulation) = super::collect::collect_triangles(algo.base_data_mut())? else {
        algo.base_data().face.status().set_status(Status::Failure);
        return Ok(());
    };
    super::collect::collect_nodes(algo, &triangulation)?;
    let face = algo.base_data().face.get_face()?;
    crate::brep_mesh::ShapeTool::add_in_face(&face, &triangulation)
}

/// Mutable access to the used-node map for the collection step.
pub(super) fn used_nodes_mut(data: &mut BaseMeshAlgoData) -> &mut UsedNodeTable {
    &mut data.used_nodes
}

/// Read access to the used-node map for the collection step.
pub(super) fn used_nodes(data: &BaseMeshAlgoData) -> &UsedNodeTable {
    &data.used_nodes
}
