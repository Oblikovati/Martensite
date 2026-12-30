use super::*;
impl BRepMeshDataStructureOfDelaun {
    /// Count all appended element slots; `mesh.nb_elements()`.
    pub fn nb_elements(&self) -> i32 {
        self.connectivity.read().elements.length()
    }
    /// Read an element by its one-based public index; `mesh.get_element(1)?`.
    pub fn get_element(&self, index: i32) -> Result<BRepMeshTriangle, Failure> {
        self.connectivity.read().element(index)
    }
    /// Snapshot of the domain indices, which walks as the domain itself does;
    /// `mesh.elements_of_domain()`.
    pub fn elements_of_domain(&self) -> PackedMap<i32> {
        self.connectivity
            .read()
            .element_domain
            .to_same_walk_packed_map()
    }
    /// Count active elements in the domain without cloning the packed map.
    pub(crate) fn elements_of_domain_extent(&self) -> i32 {
        self.connectivity.read().element_domain.extent()
    }
    /// Visit the three node indices of every domain triangle under a single read lock.
    pub(crate) fn for_each_domain_element_nodes(
        &self,
        mut visit: impl FnMut(usize, [i32; 3]) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let state = self.connectivity.read();
        for (offset, element_id) in state.element_domain.iter().enumerate() {
            let element = state.element(element_id)?;
            let nodes = state.element_nodes(&element)?;
            visit(offset, nodes)?;
        }
        Ok(())
    }
    /// Append before registering adjacent pairs, retaining partial changes on failure; `mesh.add_element(&triangle)?`.
    pub fn add_element(&self, element: &BRepMeshTriangle) -> Result<i32, Failure> {
        let mut state = self.connectivity.write();
        state.elements.append(*element);
        let index = state.elements.length();
        state.element_domain.add(index);
        state.attach_element(index, element)?;
        Ok(index)
    }
    /// Replace a triangle at its zero-based backing offset; `mesh.substitute_element(1,&triangle)?`.
    pub fn substitute_element(
        &self,
        index: i32,
        element: &BRepMeshTriangle,
    ) -> Result<bool, Failure> {
        let mut state = self.connectivity.write();
        let old = state.element(index)?;
        if old.movability == DegreeOfFreedom::Deleted {
            state.write_native_replacement(index, *element)?;
            return Ok(true);
        }
        state.clean_element(index, &old)?;
        state.write_native_replacement(index, *element)?;
        state.attach_element(index, element)?;
        Ok(true)
    }
    /// Unregister free elements before marking the stored triangle; `mesh.remove_element(1)?`.
    pub fn remove_element(&self, index: i32) -> Result<(), Failure> {
        let mut state = self.connectivity.write();
        let element = state.element(index)?;
        if element.movability == DegreeOfFreedom::Deleted {
            return Ok(());
        }
        state.clean_element(index, &element)?;
        state.mark_element_deleted(index)?;
        state.element_domain.remove(index);
        Ok(())
    }
    /// Derive nodes solely from the first and third oriented edges; `mesh.element_nodes(&triangle)?`.
    pub fn element_nodes(&self, element: &BRepMeshTriangle) -> Result<[i32; 3], Failure> {
        self.connectivity.read().element_nodes(element)
    }
    /// Clear active elements and then remove their unattached free links; `mesh.clear_domain()?`.
    pub fn clear_domain(&self) -> Result<(), Failure> {
        let mut state = self.connectivity.write();
        let mut free_edges = PackedMap::<i32>::default();
        let indices: Vec<i32> = state.element_domain.iter().collect();
        for index in indices {
            let element = state.element(index)?;
            for edge in element.edges {
                free_edges.add(edge);
            }
            state.clean_element(index, &element)?;
            state.mark_element_deleted(index)?;
        }
        state.element_domain.clear();
        for edge in free_edges.iter() {
            state.remove_link(edge, false)?;
        }
        Ok(())
    }
}
impl DelaunConnectivity {
    pub(super) fn element_nodes(&self, element: &BRepMeshTriangle) -> Result<[i32; 3], Failure> {
        let first = self.links.find_key(element.edges[0] as usize)?;
        let third = self.links.find_key(element.edges[2] as usize)?;
        let mut nodes = [first.first_node, first.last_node, third.last_node];
        if !element.orientations[0] {
            nodes.swap(0, 1);
        }
        if element.orientations[2] {
            nodes[2] = third.first_node;
        }
        Ok(nodes)
    }
    pub(super) fn element(&self, index: i32) -> Result<BRepMeshTriangle, Failure> {
        self.elements
            .value(index.wrapping_sub(1))
            .copied()
            .map_err(|e| e.into_failure("BRepMesh_DataStructureOfDelaun"))
    }
    fn mark_element_deleted(&mut self, index: i32) -> Result<(), Failure> {
        self.elements
            .change_value(index.wrapping_sub(1))
            .map_err(|e| e.into_failure("BRepMesh_DataStructureOfDelaun"))?
            .movability = DegreeOfFreedom::Deleted;
        Ok(())
    }
    pub(super) fn write_native_replacement(
        &mut self,
        index: i32,
        element: BRepMeshTriangle,
    ) -> Result<(), Failure> {
        // Replacement addresses the backing slot directly; public element lookup subtracts one.
        *self
            .elements
            .change_value(index)
            .map_err(|e| e.into_failure("BRepMesh_DataStructureOfDelaun replacement"))? = element;
        Ok(())
    }
    fn attach_element(&mut self, index: i32, element: &BRepMeshTriangle) -> Result<(), Failure> {
        for edge in element.edges {
            self.links.change_from_index(edge as usize)?.append(index)?;
        }
        Ok(())
    }
    fn clean_element(&mut self, index: i32, element: &BRepMeshTriangle) -> Result<(), Failure> {
        if element.movability != DegreeOfFreedom::Free {
            return Ok(());
        }
        for edge in element.edges {
            remove_element_index(index, self.links.change_from_index(edge as usize)?)?;
        }
        Ok(())
    }
}
fn remove_element_index(index: i32, pair: &mut PairOfIndex) -> Result<(), Failure> {
    for position in 1..=pair.extent() {
        if pair.index(position)? == index {
            pair.remove_index(position)?;
            break;
        }
    }
    Ok(())
}
