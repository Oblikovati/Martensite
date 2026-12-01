//! The regularity queries of `BRep_Tool`.
use super::BRepTool;
use crate::brep::access::edge_tshape;
use crate::topods::{EdgeView, FaceView};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::GeomSurface;
use martensite_tkmath::geom_abs::Shape as Continuity;
use martensite_tkmath::toploc::Location;

/// Two surfaces of a regularity.
pub type SurfacePair<'a> = (&'a Handle<dyn GeomSurface>, &'a Handle<dyn GeomSurface>);
/// The locations of the two surfaces of a regularity.
pub type LocationPair<'a> = (&'a Location, &'a Location);

impl BRepTool {
    /// `HasContinuity(E, F1, F2)`: the edge has a regularity between the faces' located
    /// surfaces; `BRepTool::has_continuity_on_faces(&edge, &f1, &f2)?`.
    pub fn has_continuity_on_faces(
        edge: &EdgeView<'_>,
        face1: &FaceView<'_>,
        face2: &FaceView<'_>,
    ) -> Result<bool, Failure> {
        let (surface1, location1) = Self::surface_with_location(face1)?;
        let (surface2, location2) = Self::surface_with_location(face2)?;
        Self::has_continuity_on_surfaces(edge, (&surface1, &surface2), (&location1, &location2))
    }

    /// `Continuity(E, F1, F2)`: the continuity between the faces, C0 without a
    /// regularity; `BRepTool::continuity_on_faces(&edge, &f1, &f2)?`.
    pub fn continuity_on_faces(
        edge: &EdgeView<'_>,
        face1: &FaceView<'_>,
        face2: &FaceView<'_>,
    ) -> Result<Continuity, Failure> {
        let (surface1, location1) = Self::surface_with_location(face1)?;
        let (surface2, location2) = Self::surface_with_location(face2)?;
        Self::continuity_on_surfaces(edge, (&surface1, &surface2), (&location1, &location2))
    }

    /// `HasContinuity(E, S1, S2, L1, L2)`: the edge has a regularity between the located
    /// surfaces; `BRepTool::has_continuity_on_surfaces(&edge, (&s1, &s2), (&l1, &l2))?`.
    pub fn has_continuity_on_surfaces(
        edge: &EdgeView<'_>,
        surfaces: SurfacePair<'_>,
        locations: LocationPair<'_>,
    ) -> Result<bool, Failure> {
        let owned1;
        let owned2;
        let (relative1, relative2) = if edge.location().is_identity() {
            (locations.0, locations.1)
        } else {
            owned1 = locations.0.predivided(edge.location())?;
            owned2 = locations.1.predivided(edge.location())?;
            (&owned1, &owned2)
        };
        Ok(
            edge_tshape(edge, "BRep_Tool::HasContinuity")?.with_curves(|list| {
                list.iter()
                    .filter_map(|r| r.get())
                    .any(|r| r.is_regularity_between(surfaces.0, surfaces.1, relative1, relative2))
            }),
        )
    }

    /// `Continuity(E, S1, S2, L1, L2)`: the continuity of the first regularity between
    /// the located surfaces, C0 without one;
    /// `BRepTool::continuity_on_surfaces(&edge, (&s1, &s2), (&l1, &l2))?`.
    pub fn continuity_on_surfaces(
        edge: &EdgeView<'_>,
        surfaces: SurfacePair<'_>,
        locations: LocationPair<'_>,
    ) -> Result<Continuity, Failure> {
        let owned1;
        let owned2;
        let (relative1, relative2) = if edge.location().is_identity() {
            (locations.0, locations.1)
        } else {
            owned1 = locations.0.predivided(edge.location())?;
            owned2 = locations.1.predivided(edge.location())?;
            (&owned1, &owned2)
        };
        edge_tshape(edge, "BRep_Tool::Continuity")?.with_curves(|list| {
            let found = list
                .iter()
                .filter_map(|r| r.get())
                .find(|r| r.is_regularity_between(surfaces.0, surfaces.1, relative1, relative2));
            found.map_or(Ok(Continuity::C0), |r| r.continuity())
        })
    }

    /// `HasContinuity(E)`: the edge has a regularity on some two surfaces;
    /// `BRepTool::has_continuity(&edge)?`.
    pub fn has_continuity(edge: &EdgeView<'_>) -> Result<bool, Failure> {
        Ok(
            edge_tshape(edge, "BRep_Tool::HasContinuity")?.with_curves(|list| {
                list.iter()
                    .filter_map(|r| r.get())
                    .any(|r| r.is_regularity())
            }),
        )
    }

    /// `MaxContinuity(E)`: the highest continuity of the regularities, C0 without one;
    /// `BRepTool::max_continuity(&edge)?`.
    pub fn max_continuity(edge: &EdgeView<'_>) -> Result<Continuity, Failure> {
        edge_tshape(edge, "BRep_Tool::MaxContinuity")?.with_curves(|list| {
            let mut maximum = Continuity::C0;
            for representation in list {
                let Some(r) = representation.get().filter(|r| r.is_regularity()) else {
                    continue;
                };
                let continuity = r.continuity()?;
                if continuity as i32 > maximum as i32 {
                    maximum = continuity;
                }
            }
            Ok(maximum)
        })
    }
}
