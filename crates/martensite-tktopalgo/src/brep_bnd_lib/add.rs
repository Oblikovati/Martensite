//! `BRepBndLib::Add` and `AddClose`, and the polygon node loops that `AddOptimal`
//! shares with `Add`.
use super::BRepBndLib;
use super::add_fast::AddWalk;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Edge, EdgeView, Shape};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::bnd::BoundingBox3;
use martensite_tkmath::gp::Point3;
use martensite_tkmath::poly::{Polygon3D, PolygonOnTriangulation, Triangulation};
use martensite_tkmath::toploc::Location;

impl BRepBndLib {
    /// `Add(S, B, useTriangulation)`: adds each face of `shape` (its triangulation
    /// when it has one and `use_triangulation`, or when it has no surface; else its
    /// surface, or the 3d curves of its edges for a plane), then each edge outside a
    /// face (its 3d polygon, its polygon on a triangulation, or its curve), then each
    /// vertex outside an edge, each enlarged by its tolerance (and the deflection of
    /// its mesh); `BRepBndLib::add(&shape, &mut bounds, true)?`.
    pub fn add(
        shape: &Shape,
        bounds: &mut BoundingBox3,
        use_triangulation: bool,
    ) -> Result<(), Failure> {
        if shape.is_null() {
            return Ok(());
        }
        let mut walk = AddWalk::new(bounds, use_triangulation);
        walk.visit_node(shape, shape.location(), shape.orientation())?;
        if walk.saw_non_face_branch {
            walk.add_free_edges(shape)?;
        }
        if walk.saw_non_face_branch || walk.saw_face_free_vertex {
            add_free_vertices(shape, walk.bounds, true)?;
        }
        Ok(())
    }

    /// `AddClose(S, B)`: adds the exact 3d curve of each edge of `shape` and each
    /// vertex outside an edge, without any tolerance; the faces themselves are not
    /// added (only right for polygonal planar faces, as natively);
    /// `BRepBndLib::add_close(&shape, &mut bounds)?`.
    pub fn add_close(shape: &Shape, bounds: &mut BoundingBox3) -> Result<(), Failure> {
        if shape.is_null() {
            return Ok(());
        }
        let mut walk = AddWalk::new(bounds, false);
        walk.visit_close_node(shape, shape.location(), shape.orientation())?;
        if walk.saw_face_free_vertex {
            add_free_vertices(shape, walk.bounds, false)?;
        }
        Ok(())
    }
}

/// One edge outside a face in `Add`: the curve when meshes are not wanted, else its
/// 3d polygon, its first polygon on a triangulation, or its curve.
pub(super) fn add_free_edge_shape(
    walk: &mut AddWalk<'_>,
    edge_shape: &Shape,
) -> Result<(), Failure> {
    let (loc, ori) = (edge_shape.location(), edge_shape.orientation());
    if !walk.use_triangulation && walk.try_bound_3d_edge(edge_shape, loc, ori, true)? {
        return Ok(());
    }
    if Edge::with_shape_reference(edge_shape, |edge| try_add_edge_polygons(edge, walk.bounds))? {
        return Ok(());
    }
    if walk.use_triangulation {
        walk.try_bound_3d_edge(edge_shape, loc, ori, true)?;
    }
    Ok(())
}

/// Bounds `edge` from its 3D polygon or first polygon on a triangulation when non-empty.
fn try_add_edge_polygons(edge: &EdgeView<'_>, bounds: &mut BoundingBox3) -> Result<bool, Failure> {
    let (polygon, location) = BRepTool::polygon3d(edge)?;
    if let Some(polygon) = polygon.get().filter(|p| p.nb_nodes() > 0) {
        add_polygon3d_nodes(polygon, &location, bounds);
        bounds.enlarge(polygon.deflection() + BRepTool::edge_tolerance(edge)?);
        return Ok(true);
    }
    let (polygon, mesh, location) = BRepTool::first_polygon_on_triangulation(edge)?;
    if let Some((polygon, mesh)) = mesh_polygon(&polygon, &mesh) {
        add_mesh_polygon_nodes(polygon, mesh, &location, bounds)?;
        bounds.enlarge(polygon.deflection() + BRepTool::edge_tolerance(edge)?);
        return Ok(true);
    }
    Ok(false)
}

/// `!Poly.IsNull() && !T.IsNull() && T->NbNodes() > 0`: the polygon and its mesh.
pub(super) fn mesh_polygon<'m>(
    polygon: &'m Handle<PolygonOnTriangulation>,
    mesh: &'m Handle<Triangulation>,
) -> Option<(&'m PolygonOnTriangulation, &'m Triangulation)> {
    let polygon = polygon.get()?;
    let mesh = mesh.get().filter(|mesh| mesh.nb_nodes() > 0)?;
    Some((polygon, mesh))
}

/// The nodes of a 3d polygon, moved by `location` unless it is the identity.
pub(super) fn add_polygon3d_nodes(
    polygon: &Polygon3D,
    location: &Location,
    bounds: &mut BoundingBox3,
) {
    let nodes = polygon.nodes();
    for i in 1..=polygon.nb_nodes() {
        bounds.add_point(located(nodes[i], location));
    }
}

/// The mesh nodes of a polygon on a triangulation, moved by `location` unless it is the
/// identity; Standard_OutOfRange for a node index outside the mesh.
pub(super) fn add_mesh_polygon_nodes(
    polygon: &PolygonOnTriangulation,
    mesh: &Triangulation,
    location: &Location,
    bounds: &mut BoundingBox3,
) -> Result<(), Failure> {
    let indices = polygon.nodes();
    for i in 1..=indices.length() {
        bounds.add_point(located(mesh.node(indices[i])?, location));
    }
    Ok(())
}

/// `l.IsIdentity() ? P : P.Transformed(l)`.
pub(super) fn located(point: Point3, location: &Location) -> Point3 {
    if location.is_identity() {
        point
    } else {
        point.transformed(location.transformation())
    }
}

/// The vertices outside an edge, each enlarged by its tolerance when `enlarge`.
fn add_free_vertices(
    shape: &Shape,
    bounds: &mut BoundingBox3,
    enlarge: bool,
) -> Result<(), Failure> {
    let mut explorer = Explorer::new(shape, ShapeEnum::Vertex, ShapeEnum::Edge)?;
    while explorer.more() {
        let vertex = topods::vertex(explorer.current())?;
        bounds.add_point(BRepTool::pnt(&vertex)?);
        if enlarge {
            bounds.enlarge(BRepTool::vertex_tolerance(&vertex)?);
        }
        explorer.next()?;
    }
    Ok(())
}
