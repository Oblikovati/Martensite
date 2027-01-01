//! Collect live mesh connectivity and spatial nodes for face publication.
use super::base::{BaseMeshAlgoData, BaseMeshAlgoHooks, used_nodes, used_nodes_mut};
use crate::brep_mesh::vertex_tool::inspector::read_vertex_from_array;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkmath::poly::{Triangle, Triangulation};

/// Dense 1-based node renumbering table replacing `DataMap<i32, i32>` without hashing.
#[derive(Default)]
pub(super) struct UsedNodeTable {
    slots: Vec<i32>,
    count: i32,
}

impl UsedNodeTable {
    pub(super) fn clear(&mut self) {
        self.slots.clear();
        self.count = 0;
    }

    pub(super) fn prepare_for_nodes(&mut self, nb_nodes: usize) {
        if self.slots.len() < nb_nodes {
            self.slots.resize(nb_nodes, 0);
        }
    }

    #[inline]
    pub(super) fn extent(&self) -> i32 {
        self.count
    }

    #[inline]
    pub(super) fn bind(&mut self, node: i32, compact: i32) {
        let Ok(slot) = usize::try_from(node.wrapping_sub(1)) else {
            return;
        };
        if slot >= self.slots.len() {
            self.slots.resize(slot + 1, 0);
        }
        if self.slots[slot] == 0 {
            self.count += 1;
        }
        self.slots[slot] = compact;
    }

    #[inline]
    pub(super) fn seek(&self, node: i32) -> Option<i32> {
        let slot = usize::try_from(node.wrapping_sub(1)).ok()?;
        self.slots.get(slot).copied().filter(|&id| id != 0)
    }

    #[inline]
    pub(super) fn compact_or_insert(&mut self, node: i32) -> i32 {
        let Ok(slot) = usize::try_from(node.wrapping_sub(1)) else {
            return 0;
        };
        if slot >= self.slots.len() {
            self.slots.resize(slot + 1, 0);
        }
        let existing = self.slots[slot];
        if existing != 0 {
            return existing;
        }
        self.count += 1;
        self.slots[slot] = self.count;
        self.count
    }
}

/// `collectTriangles`: the domain triangles in packed-map order with their nodes
/// renumbered compactly (pre-bound frontier nodes keep their index, the others get
/// the next one on first use); `None` without domain triangle.
pub(super) fn collect_triangles(
    data: &mut BaseMeshAlgoData,
) -> Result<Option<Handle<Triangulation>>, Failure> {
    let structure = data.get_structure().clone();
    let triangle_count = structure.elements_of_domain_extent();
    if triangle_count == 0 {
        return Ok(None);
    }
    let result = Handle::new(Triangulation::new());
    result.resize_triangles(triangle_count, false)?;
    renumber_domain_triangles(data, &structure, &result)?;
    result.resize_nodes(used_nodes(data).extent(), false)?;
    result.add_uv_nodes()?;
    Ok(Some(result))
}

fn renumber_domain_triangles(
    data: &mut BaseMeshAlgoData,
    structure: &crate::brep_mesh::BRepMeshDataStructureOfDelaun,
    result: &Triangulation,
) -> Result<(), Failure> {
    let total_nodes = data.get_nodes_map().len();
    let used = used_nodes_mut(data);
    used.prepare_for_nodes(total_nodes);
    structure.for_each_domain_element_nodes(|offset, nodes| {
        let a = used.compact_or_insert(nodes[0]);
        let b = used.compact_or_insert(nodes[1]);
        let c = used.compact_or_insert(nodes[2]);
        result.set_triangle(offset as i32 + 1, Triangle::new(a, b, c))
    })
}

/// `collectNodes`: the 3d point and the (virtual) 2d point of every used node.
pub(super) fn collect_nodes<A: BaseMeshAlgoHooks + ?Sized>(
    algo: &A,
    triangulation: &Handle<Triangulation>,
) -> Result<(), Failure> {
    let data = algo.base_data();
    let Some(mesh_ref) = data.get_structure().get() else {
        return Ok(());
    };
    let used = used_nodes(data);
    let max_index = data.get_nodes_map().len() as i32;
    mesh_ref.with_nodes_read(|vertices| {
        for index in 1..=max_index {
            write_used_node(algo, data, used, vertices, index, triangulation)?;
        }
        Ok(())
    })
}

#[inline]
fn write_used_node<A: BaseMeshAlgoHooks + ?Sized>(
    algo: &A,
    data: &BaseMeshAlgoData,
    used: &UsedNodeTable,
    vertices: &martensite_tkernel::ncollection::DynamicArray<crate::brep_mesh::BRepMeshVertex>,
    index: i32,
    triangulation: &Triangulation,
) -> Result<(), Failure> {
    let Some(node_index) = used.seek(index) else {
        return Ok(());
    };
    let vertex = read_vertex_from_array(vertices, index)?;
    triangulation.set_node(node_index, node_point(data, vertex.location_3d())?)?;
    triangulation.set_uv_node(node_index, algo.get_node_point2d(&vertex))
}

/// `myNodesMap->Value(theLocation3d)`, Standard_OutOfRange outside the map.
fn node_point(
    data: &BaseMeshAlgoData,
    location: i32,
) -> Result<martensite_tkmath::gp::Point3, Failure> {
    usize::try_from(location)
        .ok()
        .and_then(|index| data.get_nodes_map().get(index).copied())
        .ok_or_else(|| {
            Failure::with_message(
                "Standard_OutOfRange",
                &format!(
                    "BRepMesh_BaseMeshAlgo::collectNodes: Location3d {location}; expected 0..{}",
                    data.get_nodes_map().len()
                ),
            )
        })
}
