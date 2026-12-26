//! Shapes that mesh readers make: a face that carries a triangulation, and compounds of them.
//!
//! Moved here from the 3MF reader so that the 3MF and glTF readers build the same shapes (#696).
use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topods::{Compound, Face, Shape};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkmath::gp::Point3;
use martensite_tkmath::poly::{Triangle, Triangulation};

/// A face without geometry that carries a triangulation of the nodes (numbered from 1).
///
/// ```
/// use martensite_tkmath::gp::Point3;
/// use martensite_tkmath::poly::Triangle;
/// use martensite_tkrwmesh::rw_mesh::rw_mesh_triangulated_face;
/// let nodes = [Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 0.0, 0.0), Point3::new(0.0, 1.0, 0.0)];
/// let face = rw_mesh_triangulated_face(&nodes, &[Triangle::new(1, 2, 3)]).unwrap();
/// assert!(!face.is_null());
/// ```
pub fn rw_mesh_triangulated_face(
    nodes: &[Point3],
    triangles: &[Triangle],
) -> Result<Shape, Failure> {
    let too_many = |what: &str, count: usize| {
        Failure::with_type(
            "Standard_OutOfRange",
            &format!("a face has {count} {what}; expected at most {}", i32::MAX),
            "",
        )
    };
    let node_count = i32::try_from(nodes.len()).map_err(|_| too_many("nodes", nodes.len()))?;
    let triangle_count =
        i32::try_from(triangles.len()).map_err(|_| too_many("triangles", triangles.len()))?;
    let mesh = Triangulation::with_sizes(node_count, triangle_count, false, false)?;
    for (index, node) in (1..).zip(nodes) {
        mesh.set_node(index, *node)?;
    }
    for (index, triangle) in (1..).zip(triangles) {
        mesh.set_triangle(index, *triangle)?;
    }
    let mut face = Face::default();
    BRepBuilder::default().make_face_with_triangulation(&mut face, &Handle::new(mesh))?;
    Ok(face.into_shape())
}

/// A compound of the shapes, null without any; `rw_mesh_compound_of(&shapes)?`.
///
/// ```
/// use martensite_tkrwmesh::rw_mesh::rw_mesh_compound_of;
/// assert!(rw_mesh_compound_of(&[]).unwrap().is_null());
/// ```
pub fn rw_mesh_compound_of(shapes: &[Shape]) -> Result<Shape, Failure> {
    if shapes.is_empty() {
        return Ok(Shape::default());
    }
    let builder = BRepBuilder::default();
    let mut compound = Compound::default();
    builder.make_compound(&mut compound);
    for shape in shapes {
        builder.add(&mut compound, shape)?;
    }
    Ok(compound.into_shape())
}

/// The only shape as it is, or a compound of several; `rw_mesh_joined(shapes)?`.
///
/// ```
/// use martensite_tkrwmesh::rw_mesh::rw_mesh_joined;
/// assert!(rw_mesh_joined(Vec::new()).unwrap().is_null());
/// ```
pub fn rw_mesh_joined(mut shapes: Vec<Shape>) -> Result<Shape, Failure> {
    if shapes.len() == 1 {
        return Ok(shapes.pop().unwrap_or_default());
    }
    rw_mesh_compound_of(&shapes)
}
