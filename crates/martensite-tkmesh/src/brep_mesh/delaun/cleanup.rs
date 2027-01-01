use super::super::delaun_structure::LocalIndexSet;
use super::BRepMeshDelaun;
use martensite_tkernel::{ncollection::DataMap, standard::Failure};

impl BRepMeshDelaun {
    /// Delete triangles attached to auxiliary nodes, then dangling links/nodes; `triangulator.remove_aux_elements()?`.
    pub fn remove_aux_elements(&mut self) -> Result<(), Failure> {
        let elements = self.collect_aux_elements()?;
        let mut boundary = self.take_scratch_loop();
        let outcome = self.delete_aux_elements(&elements, &mut boundary);
        self.recycle_scratch_loop(boundary);
        outcome?;
        for index in self.auxiliary.iter() {
            self.mesh_ref()?.remove_node(*index, false)?;
        }
        Ok(())
    }

    fn collect_aux_elements(&self) -> Result<LocalIndexSet, Failure> {
        let mesh_ref = self.mesh.get().ok_or_else(|| {
            Failure::with_type(
                "Standard_NullObject",
                "BRepMesh selector mesh is null; expected an initialized mesh handle",
                "",
            )
        })?;
        let mut elements = LocalIndexSet::default();
        for index in self.auxiliary.iter() {
            mesh_ref.for_each_element_around_node(*index, |element| {
                elements.add(element);
            })?;
        }
        Ok(elements)
    }

    fn delete_aux_elements(
        &mut self,
        elements: &LocalIndexSet,
        boundary: &mut DataMap<i32, bool>,
    ) -> Result<(), Failure> {
        for index in elements.iter() {
            self.delete_triangle(index, boundary)?;
        }
        self.remove_auxiliary_boundary(boundary)
    }

    pub(super) fn delete_triangle(
        &mut self,
        index: i32,
        boundary: &mut DataMap<i32, bool>,
    ) -> Result<(), Failure> {
        if self.initialized_circles {
            self.circles.delete(index)?;
        }
        let mut unused = [-1; 3];
        self.mesh_ref()?
            .remove_element_with_boundary(index, boundary, &mut unused)
    }

    pub(super) fn remove_auxiliary_boundary(
        &self,
        boundary: &DataMap<i32, bool>,
    ) -> Result<(), Failure> {
        for (index, _) in boundary.items() {
            if self.mesh_ref()?.elements_connected_to(*index)?.is_empty() {
                self.mesh_ref()?.remove_link(*index, false)?;
            }
        }
        Ok(())
    }
}
