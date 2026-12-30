//! Populate discrete topology using native geometric wire analysis and edge identities.
use crate::{
    imesh_data::{FaceHandle, MeshModel, Status},
    imesh_tools::ShapeVisitor,
};
use martensite_tkbrep::{
    brep_tools,
    topexp::Explorer,
    topods::{self, Edge, Face, Shape, ShapeIterator, Wire},
    toptools::ShapeMapHasher,
};
use martensite_tkernel::{
    impl_transient,
    ncollection::DataMap,
    precision,
    standard::{Failure, Handle, SharedState},
};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkshhealing::{
    shape_analysis::{ShapeAnalysis, ShapeAnalysisWire, ShapeAnalysisWireOrder},
    shape_extend::{ShapeExtendStatus, ShapeExtendWireData},
};
#[path = "shape_visitor/planar_wire.rs"]
mod planar_wire;
/// Native visitor building face/wire/pcurve incidence; `BRepMeshShapeVisitor::new(&model)`.
pub struct BRepMeshShapeVisitor {
    model: Handle<dyn MeshModel>,
    edge_indices: SharedState<DataMap<Shape, i32, ShapeMapHasher>>,
}
impl_transient!(BRepMeshShapeVisitor,"BRepMesh_ShapeVisitor",dyn ShapeVisitor,interfaces:[dyn ShapeVisitor]);
impl BRepMeshShapeVisitor {
    /// Retain the model and allocate the edge lookup map; `BRepMeshShapeVisitor::new(&model)`.
    pub fn new(model: &Handle<dyn MeshModel>) -> Self {
        let indices = DataMap::with_hasher(ShapeMapHasher, 1);
        Self {
            model: model.clone(),
            edge_indices: SharedState::new(indices),
        }
    }
    fn add_wire(&self, wire: &Wire, face: &FaceHandle) -> Result<bool, Failure> {
        if wire.is_null() {
            return Ok(false);
        }
        let topo_face = face.get_face()?;
        if let Some((edges, count)) = planar_wire::collect_ordered_planar_edges(wire, &topo_face)? {
            self.append_direct_edges(wire, face, &edges[..count])?;
            return Ok(true);
        }
        let wire_data = Handle::new(ShapeExtendWireData::from_wire(wire, true, false)?);
        let analysis =
            ShapeAnalysisWire::from_wire_data(&wire_data, &topo_face, precision::confusion())?;
        let mut order = ShapeAnalysisWireOrder::new();
        analysis.check_order_with(&mut order, true, false, false)?;
        if analysis.last_check_status(ShapeExtendStatus::Fail) {
            return Ok(false);
        }
        if analysis.last_check_status(ShapeExtendStatus::Done3) {
            face.status().set_status(Status::UnorientedWire);
        }
        if order.nb_edges() != wire_data.nb_edges() {
            return Ok(false);
        }
        self.append_ordered_wire(wire, face, &wire_data, &order)?;
        Ok(true)
    }
    fn append_direct_edges(
        &self,
        wire: &Wire,
        face: &FaceHandle,
        edges: &[Option<Edge>],
    ) -> Result<(), Failure> {
        let discrete_wire = face.add_wire(wire, edges.len() as i32);
        let face_ptr = face.downgrade();
        for edge in edges.iter().flatten() {
            let edge_index = *self.edge_indices.read().find(edge)?;
            let discrete_edge = self.model.get_edge(edge_index)?;
            discrete_edge.add_pcurve(face_ptr.clone(), edge.orientation());
            discrete_wire.add_edge(discrete_edge.downgrade(), edge.orientation());
        }
        Ok(())
    }
    fn append_ordered_wire(
        &self,
        wire: &Wire,
        face: &FaceHandle,
        wire_data: &Handle<ShapeExtendWireData>,
        order: &ShapeAnalysisWireOrder,
    ) -> Result<(), Failure> {
        let discrete_wire = face.add_wire(wire, order.nb_edges());
        for index in 1..=order.nb_edges() {
            let edge = wire_data.edge(order.ordered(index)?)?;
            if edge.orientation() == Orientation::External {
                continue;
            }
            let edge_index = *self.edge_indices.read().find(&edge)?;
            let discrete_edge = self.model.get_edge(edge_index)?;
            discrete_edge.add_pcurve(face.downgrade(), edge.orientation());
            discrete_wire.add_edge(discrete_edge.downgrade(), edge.orientation());
        }
        Ok(())
    }
}
impl ShapeVisitor for BRepMeshShapeVisitor {
    fn visit_edge(&self, edge: &Edge) -> Result<(), Failure> {
        if self.edge_indices.read().is_bound(edge) {
            return Ok(());
        }
        self.model.add_edge(edge)?;
        self.edge_indices
            .write()
            .bind(edge.clone().into_shape(), self.model.edges_nb() - 1);
        Ok(())
    }
    fn visit_face(&self, face: &Face) -> Result<(), Failure> {
        brep_tools::update_face(face)?;
        let discrete_face = self.model.add_face(face)?;
        if let Some(only_wire) = single_direct_wire(face)? {
            if !self.add_wire(&only_wire, &discrete_face)? {
                discrete_face.status().set_status(Status::Failure);
            }
            return Ok(());
        }
        let outer = ShapeAnalysis::outer_wire(face)?;
        if !self.add_wire(&outer, &discrete_face)? {
            discrete_face.status().set_status(Status::Failure);
            return Ok(());
        }
        for candidate in Explorer::new(face, ShapeEnum::Wire, ShapeEnum::Shape)? {
            let wire = topods::wire(&candidate)?;
            if wire.is_same(&outer) {
                continue;
            }
            if !self.add_wire(&wire, &discrete_face)? {
                discrete_face.status().set_status(Status::UnorientedWire);
            }
        }
        Ok(())
    }
}

fn single_direct_wire(face: &Face) -> Result<Option<Wire>, Failure> {
    let mut iter = ShapeIterator::new(face, true, true);
    if !iter.more() {
        return Ok(None);
    }
    let first = iter.value()?.clone();
    iter.next();
    if iter.more() || first.shape_type()? != ShapeEnum::Wire {
        return Ok(None);
    }
    Ok(Some(topods::wire(&first)?.clone()))
}
