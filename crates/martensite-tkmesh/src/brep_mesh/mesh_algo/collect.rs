//! Collect live mesh connectivity and spatial nodes for face publication.
use super::base::{BaseMeshAlgoData, BaseMeshAlgoHooks, used_nodes, used_nodes_mut};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkmath::poly::{Triangle, Triangulation};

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
    let used = used_nodes_mut(data);
    structure.for_each_domain_element_nodes(|offset, mut nodes| {
        for node in &mut nodes {
            *node = compact_index(used, *node);
        }
        result.set_triangle(
            offset as i32 + 1,
            Triangle::new(nodes[0], nodes[1], nodes[2]),
        )
    })?;
    result.resize_nodes(used_nodes(data).extent() as i32, false)?;
    result.add_uv_nodes()?;
    Ok(Some(result))
}

/// The compact index of a structure node, bound to the next index on first use.
fn compact_index(used: &mut martensite_tkernel::ncollection::DataMap<i32, i32>, node: i32) -> i32 {
    if let Some(&existing) = used.seek(&node) {
        return existing;
    }
    let next = used.extent() as i32 + 1;
    used.bind(node, next);
    next
}

/// `collectNodes`: the 3d point and the (virtual) 2d point of every used node.
pub(super) fn collect_nodes<A: BaseMeshAlgoHooks + ?Sized>(
    algo: &A,
    triangulation: &Handle<Triangulation>,
) -> Result<(), Failure> {
    let data = algo.base_data();
    let structure = data.get_structure();
    let used = used_nodes(data);
    for index in 1..=data.get_nodes_map().len() as i32 {
        let Some(&node_index) = used.seek(&index) else {
            continue;
        };
        let vertex = structure.get_node(index)?;
        let point = node_point(data, vertex.location_3d())?;
        triangulation.set_node(node_index, point)?;
        triangulation.set_uv_node(node_index, algo.get_node_point2d(&vertex))?;
    }
    Ok(())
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
