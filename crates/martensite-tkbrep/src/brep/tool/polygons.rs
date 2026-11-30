//! The edge polygon queries of `BRep_Tool`: 2D polygons on surfaces and polygons on
//! triangulations.
use super::BRepTool;
use crate::brep::BRepCurveRepresentation;
use crate::brep::access::edge_tshape;
use crate::topods::{EdgeView, FaceView};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::GeomSurface;
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkmath::poly::{Polygon2D, PolygonOnTriangulation, Triangulation};
use martensite_tkmath::toploc::Location;

/// A 2D polygon of an edge with its surface and composed location.
pub type EdgePolygonOnSurface = (Handle<Polygon2D>, Handle<dyn GeomSurface>, Location);
/// A polygon on triangulation of an edge with its triangulation and composed location.
pub type EdgePolygonOnTriangulation = (
    Handle<PolygonOnTriangulation>,
    Handle<Triangulation>,
    Location,
);

/// The representation of rank `index` (1-based) among those accepted by `kind`; the
/// search stops once the count passes `index`.
fn ranked(
    list: &[Handle<dyn BRepCurveRepresentation>],
    index: i32,
    kind: impl Fn(&dyn BRepCurveRepresentation) -> bool,
) -> Option<&dyn BRepCurveRepresentation> {
    let mut rank = 0;
    for representation in list.iter().filter_map(|r| r.get()) {
        if !kind(representation) {
            continue;
        }
        rank += 1;
        if rank > index {
            return None;
        }
        if rank == index {
            return Some(representation);
        }
    }
    None
}

/// The outputs for a found 2D polygon on surface.
fn polygon_on_surface_of(
    edge: &EdgeView<'_>,
    representation: &dyn BRepCurveRepresentation,
) -> Result<EdgePolygonOnSurface, Failure> {
    Ok((
        representation.polygon()?,
        representation.surface()?,
        (edge.location() * &representation.location())?,
    ))
}

/// The outputs for a found polygon on triangulation.
fn polygon_on_triangulation_of(
    edge: &EdgeView<'_>,
    representation: &dyn BRepCurveRepresentation,
) -> Result<EdgePolygonOnTriangulation, Failure> {
    Ok((
        representation.polygon_on_triangulation()?,
        representation.triangulation()?,
        (edge.location() * &representation.location())?,
    ))
}

impl BRepTool {
    /// `PolygonOnSurface(E, F)`: the 2D polygon on the face's surface, for the edge
    /// reversed when the face is REVERSED; `BRepTool::polygon_on_face(&edge, &face)?`.
    pub fn polygon_on_face(
        edge: &EdgeView<'_>,
        face: &FaceView<'_>,
    ) -> Result<Handle<Polygon2D>, Failure> {
        let (surface, location) = Self::surface_with_location(face)?;
        if face.orientation() != Orientation::Reversed {
            return Self::polygon_on_surface(edge, &surface, &location);
        }
        let mut local = edge.to_edge();
        local.reverse();
        Self::polygon_on_surface(&local, &surface, &location)
    }

    /// `PolygonOnSurface(E, S, L)`: the 2D polygon on (`surface`, `location`), the second
    /// one of a seam for a REVERSED edge; `BRepTool::polygon_on_surface(&edge, &surface, &location)?`.
    pub fn polygon_on_surface(
        edge: &EdgeView<'_>,
        surface: &Handle<dyn GeomSurface>,
        location: &Location,
    ) -> Result<Handle<Polygon2D>, Failure> {
        let owned;
        let relative = if edge.location().is_identity() {
            location
        } else {
            owned = location.predivided(edge.location())?;
            &owned
        };
        let reversed = edge.orientation() == Orientation::Reversed;
        edge_tshape(edge, "BRep_Tool::PolygonOnSurface")?.with_curves(|list| {
            for representation in list {
                let Some(r) = representation
                    .get()
                    .filter(|r| r.is_polygon_on_surface_at(surface, relative))
                else {
                    continue;
                };
                return if r.is_polygon_on_closed_surface() && reversed {
                    r.polygon2()
                } else {
                    r.polygon()
                };
            }
            Ok(Handle::default())
        })
    }

    /// `PolygonOnSurface(E, C, S, L)`: the first 2D polygon of the edge;
    /// `BRepTool::first_polygon_on_surface(&edge)?`.
    pub fn first_polygon_on_surface(edge: &EdgeView<'_>) -> Result<EdgePolygonOnSurface, Failure> {
        edge_tshape(edge, "BRep_Tool::PolygonOnSurface")?.with_curves(|list| {
            match list
                .iter()
                .filter_map(|r| r.get())
                .find(|r| r.is_polygon_on_surface())
            {
                Some(r) => polygon_on_surface_of(edge, r),
                None => Ok((Handle::default(), Handle::default(), Location::default())),
            }
        })
    }

    /// `PolygonOnSurface(E, C, S, L, Index)`: the 2D polygon of rank `index` (a seam
    /// counts once); `BRepTool::polygon_on_surface_by_index(&edge, 1)?`.
    pub fn polygon_on_surface_by_index(
        edge: &EdgeView<'_>,
        index: i32,
    ) -> Result<EdgePolygonOnSurface, Failure> {
        edge_tshape(edge, "BRep_Tool::PolygonOnSurface")?.with_curves(|list| {
            match ranked(list, index, |r| r.is_polygon_on_surface()) {
                Some(r) => polygon_on_surface_of(edge, r),
                None => Ok((Handle::default(), Handle::default(), Location::default())),
            }
        })
    }

    /// `PolygonOnTriangulation(E, T, L)`: the node array on (`triangulation`,
    /// `location`), the second one of a seam for a REVERSED edge;
    /// `BRepTool::polygon_on_triangulation(&edge, &triangulation, &location)?`.
    pub fn polygon_on_triangulation(
        edge: &EdgeView<'_>,
        triangulation: &Handle<Triangulation>,
        location: &Location,
    ) -> Result<Handle<PolygonOnTriangulation>, Failure> {
        let owned;
        let relative = if edge.location().is_identity() {
            location
        } else {
            owned = location.predivided(edge.location())?;
            &owned
        };
        let reversed = edge.orientation() == Orientation::Reversed;
        edge_tshape(edge, "BRep_Tool::PolygonOnTriangulation")?.with_curves(|list| {
            for representation in list {
                let Some(r) = representation
                    .get()
                    .filter(|r| r.is_polygon_on_triangulation_at(triangulation, relative))
                else {
                    continue;
                };
                return if r.is_polygon_on_closed_triangulation() && reversed {
                    r.polygon_on_triangulation2()
                } else {
                    r.polygon_on_triangulation()
                };
            }
            Ok(Handle::default())
        })
    }

    /// `PolygonOnTriangulation(E, P, T, L)`: the first polygon on triangulation of the
    /// edge; `BRepTool::first_polygon_on_triangulation(&edge)?`.
    pub fn first_polygon_on_triangulation(
        edge: &EdgeView<'_>,
    ) -> Result<EdgePolygonOnTriangulation, Failure> {
        edge_tshape(edge, "BRep_Tool::PolygonOnTriangulation")?.with_curves(|list| {
            match list
                .iter()
                .filter_map(|r| r.get())
                .find(|r| r.is_polygon_on_triangulation())
            {
                Some(r) => polygon_on_triangulation_of(edge, r),
                None => Ok((Handle::default(), Handle::default(), Location::default())),
            }
        })
    }

    /// `PolygonOnTriangulation(E, P, T, L, Index)`: the polygon on triangulation of rank
    /// `index` (a seam counts once); `BRepTool::polygon_on_triangulation_by_index(&edge, 1)?`.
    pub fn polygon_on_triangulation_by_index(
        edge: &EdgeView<'_>,
        index: i32,
    ) -> Result<EdgePolygonOnTriangulation, Failure> {
        edge_tshape(edge, "BRep_Tool::PolygonOnTriangulation")?.with_curves(|list| {
            match ranked(list, index, |r| r.is_polygon_on_triangulation()) {
                Some(r) => polygon_on_triangulation_of(edge, r),
                None => Ok((Handle::default(), Handle::default(), Location::default())),
            }
        })
    }
}
