//! Segment-tree checks for intersections in face boundary samples.
use crate::brep_mesh_data::MeshAllocator;
use crate::imesh_data::FaceHandle;
use martensite_tkernel::{
    impl_transient,
    ncollection::{Array1, Map, Shared},
    standard::{Failure, Handle, SharedState, StandardTransient},
};
mod collect;
mod intersect;
mod selector;
mod types;
pub use types::*;
type ShortWireSegments = (
    [(martensite_tkmath::gp::Point2, martensite_tkmath::gp::Point2); 4],
    usize,
);
/// Native self-intersection checker with live parameter ownership; `BRepMeshFaceChecker::new(&face,&parameters)`.
pub struct BRepMeshFaceChecker {
    face: FaceHandle,
    parameters: FaceCheckerParameters,
    scratch: MeshAllocator,
    wires: SharedState<WireCollections>,
    intersecting: SharedState<Handle<FaceEdgeSet>>,
}
#[derive(Clone, Default)]
struct WireCollections {
    segments: Handle<FaceSegmentArray>,
    trees: Handle<FaceBoundsTreeArray>,
    intersections: Handle<FaceEdgeSetArray>,
}
impl_transient!(
    BRepMeshFaceChecker,
    "BRepMesh_FaceChecker",
    StandardTransient
);
impl BRepMeshFaceChecker {
    /// Preserve the native parameter reference through a shared owner; `BRepMeshFaceChecker::new(&face,&parameters)`.
    pub fn new(face: &FaceHandle, parameters: &FaceCheckerParameters) -> Self {
        Self::with_scratch(face, parameters, MeshAllocator::default())
    }
    pub(crate) fn with_scratch(
        face: &FaceHandle,
        parameters: &FaceCheckerParameters,
        scratch: MeshAllocator,
    ) -> Self {
        Self {
            face: face.clone(),
            parameters: parameters.clone(),
            scratch,
            wires: SharedState::default(),
            intersecting: SharedState::default(),
        }
    }
    /// Check all wires, returning false for intersections; `checker.perform()?`.
    pub fn perform(&self) -> Result<bool, Failure> {
        *self.intersecting.write() = new_edge_set();
        if self.has_clean_short_single_wire()? {
            return Ok(true);
        }
        let outcome = self.perform_wires();
        *self.wires.write() = WireCollections::default();
        outcome?;
        Ok(self.intersecting.read().read().is_empty())
    }
    fn has_clean_short_single_wire(&self) -> Result<bool, Failure> {
        if self.face.wires_nb() != 1 {
            return Ok(false);
        }
        let Some((endpoints, count)) = self.collect_short_single_wire_segments()? else {
            return Ok(false);
        };
        Ok(!short_segments_cross(&endpoints[..count]))
    }
    fn collect_short_single_wire_segments(&self) -> Result<Option<ShortWireSegments>, Failure> {
        let wire = self.face.get_wire(0)?;
        if wire.edges_nb() > 4 {
            return Ok(None);
        }
        let mut endpoints = [(
            martensite_tkmath::gp::Point2::default(),
            martensite_tkmath::gp::Point2::default(),
        ); 4];
        let mut count = 0_usize;
        let face_ptr = self.face.downgrade();
        for edge_index in 0..wire.edges_nb() {
            let edge = wire.get_edge(edge_index)?.upgrade();
            let curve = edge.get_pcurve_for(&face_ptr, wire.get_edge_orientation(edge_index)?)?;
            let Some(next_count) = append_short_curve_segments(&curve, &mut endpoints, count)?
            else {
                return Ok(None);
            };
            count = next_count;
        }
        Ok(Some((endpoints, count)))
    }
    fn perform_wires(&self) -> Result<(), Failure> {
        self.collect_segments()?;
        crate::model_parallel::model_indices(self.face.wires_nb(), self.is_parallel(), |index| {
            self.process_wire(index)
        })?;
        self.collect_result()
    }
    /// Preserve the nullable result handle before Perform; `checker.get_intersecting_edges()`.
    pub fn get_intersecting_edges(&self) -> Handle<FaceEdgeSet> {
        self.intersecting.snapshot()
    }
    /// Native operator() entry point for prepared wire collections; `checker.process_wire(0)?`.
    pub fn process_wire(&self, index: i32) -> Result<(), Failure> {
        intersect::process(self, index)
    }
    fn is_parallel(&self) -> bool {
        self.parameters.read().in_parallel && self.face.wires_nb() > 1
    }
    fn collect_segments(&self) -> Result<(), Failure> {
        let segments = Handle::new(Shared::new(SharedState::new(
            Array1::with_bounds(0, self.face.wires_nb() - 1).map_err(array_failure)?,
        )));
        self.wires.write().segments = segments;
        let trees = Handle::new(Shared::new(SharedState::new(
            Array1::with_bounds(0, self.face.wires_nb() - 1).map_err(array_failure)?,
        )));
        self.wires.write().trees = trees;
        crate::model_parallel::model_indices(self.face.wires_nb(), self.is_parallel(), |index| {
            collect::wire(self, index)
        })?;
        self.wires.write().intersections = Handle::new(Shared::new(SharedState::new(
            Array1::with_bounds(0, self.face.wires_nb() - 1).map_err(array_failure)?,
        )));
        Ok(())
    }
    fn collect_result(&self) -> Result<(), Failure> {
        let collections = self.wires.snapshot();
        let destination = self.get_intersecting_edges();
        for index in 0..self.face.wires_nb() {
            let edges = collections
                .intersections
                .read()
                .value(index)
                .map_err(array_failure)?
                .clone();
            if edges.is_null() {
                continue;
            }
            martensite_tkernel::ncollection::map_algo::unite(
                &mut destination.write(),
                &edges.read(),
            );
        }
        Ok(())
    }
}
fn new_edge_set() -> Handle<FaceEdgeSet> {
    Handle::new(Shared::new(SharedState::new(Map::default())))
}

fn array_failure(error: martensite_tkernel::ncollection::ArrayError) -> Failure {
    error.into_failure("BRepMesh_FaceChecker")
}

fn shared_collection<T: Send + Sync + 'static>(value: T) -> Handle<Shared<SharedState<T>>> {
    Handle::new(Shared::new(SharedState::new(value)))
}

fn append_short_curve_segments(
    curve: &crate::imesh_data::PCurveHandle,
    endpoints: &mut [(martensite_tkmath::gp::Point2, martensite_tkmath::gp::Point2); 4],
    mut count: usize,
) -> Result<Option<usize>, Failure> {
    let params_nb = curve.parameters_nb();
    if params_nb <= 1 {
        return Ok(Some(count));
    }
    if count + (params_nb as usize - 1) > endpoints.len() {
        return Ok(None);
    }
    let discrete = curve.downcast_ref::<crate::brep_mesh_data::DiscretePCurve>();
    for index in 1..params_nb {
        endpoints[count] = match discrete {
            Some(pcurve) => pcurve.get_point_pair(index - 1, index)?,
            None => (curve.get_point(index - 1)?, curve.get_point(index)?),
        };
        count += 1;
    }
    Ok(Some(count))
}

fn short_segments_cross(
    segments: &[(martensite_tkmath::gp::Point2, martensite_tkmath::gp::Point2)],
) -> bool {
    for (i, &(a0, a1)) in segments.iter().enumerate() {
        for (j, &(b0, b1)) in segments.iter().enumerate() {
            if i != j && selector::segment_crossing([a0, a1, b0, b1]).is_some() {
                return true;
            }
        }
    }
    false
}
