//! The face queries of `BRep_Tool`.
use super::BRepTool;
use crate::brep::access::face_tshape;
use crate::topods::FaceView;
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::GeomSurface;
use martensite_tkmath::poly::Triangulation;
use martensite_tkmath::poly::mesh_purpose::MeshPurpose;
use martensite_tkmath::toploc::Location;

/// `max(p, Precision::Confusion())`, written as the native `p > pMin ? p : pMin`.
pub(super) fn floored_tolerance(tolerance: f64) -> f64 {
    let minimum = precision::confusion();
    if tolerance > minimum {
        tolerance
    } else {
        minimum
    }
}

impl BRepTool {
    /// `Surface(F, L)`: the stored surface and the face location composed with the
    /// TFace location; `let (surface, location) = BRepTool::surface_with_location(&face)?;`.
    pub fn surface_with_location(
        face: &FaceView<'_>,
    ) -> Result<(Handle<dyn GeomSurface>, Location), Failure> {
        let tface = face_tshape(face, "BRep_Tool::Surface")?;
        let (surface, tface_loc) = tface.surface_and_location();
        let location = if face.location().is_identity() {
            tface_loc
        } else if tface_loc.is_identity() {
            face.location().clone()
        } else {
            (face.location() * &tface_loc)?
        };
        Ok((surface, location))
    }

    /// `Surface(F)`: the surface, transformed into a copy when the composed location
    /// is not the identity; `BRepTool::surface(&face)?`.
    pub fn surface(face: &FaceView<'_>) -> Result<Handle<dyn GeomSurface>, Failure> {
        let tface = face_tshape(face, "BRep_Tool::Surface")?;
        let (surface, tface_loc) = tface.surface_and_location();
        let Some(stored) = surface.get() else {
            return Ok(surface);
        };
        if face.location().is_identity() && tface_loc.is_identity() {
            return Ok(surface);
        }
        let location = if face.location().is_identity() {
            tface_loc
        } else if tface_loc.is_identity() {
            face.location().clone()
        } else {
            (face.location() * &tface_loc)?
        };
        if location.is_identity() {
            return Ok(surface);
        }
        Ok(stored
            .transformed(location.transformation())?
            .cast::<dyn GeomSurface>())
    }

    /// `Triangulation(F, L, thePurpose)`: the triangulation for the purpose and the
    /// face location (the TFace location is not composed);
    /// `BRepTool::triangulation(&face, mesh_purpose::NONE)?`.
    pub fn triangulation(
        face: &FaceView<'_>,
        purpose: MeshPurpose,
    ) -> Result<(Handle<Triangulation>, Location), Failure> {
        let tface = face_tshape(face, "BRep_Tool::Triangulation")?;
        Ok((tface.triangulation(purpose), face.location().clone()))
    }

    /// `Triangulations(F, L)`: every triangulation and the face location;
    /// `BRepTool::triangulations(&face)?`.
    pub fn triangulations(
        face: &FaceView<'_>,
    ) -> Result<(Vec<Handle<Triangulation>>, Location), Failure> {
        let tface = face_tshape(face, "BRep_Tool::Triangulations")?;
        Ok((tface.triangulations(), face.location().clone()))
    }

    /// `Tolerance(F)`: the stored tolerance, at least `Precision::Confusion()`;
    /// `BRepTool::face_tolerance(&face)?`.
    pub fn face_tolerance(face: &FaceView<'_>) -> Result<f64, Failure> {
        let tface = face_tshape(face, "BRep_Tool::Tolerance")?;
        Ok(floored_tolerance(tface.tolerance()))
    }

    /// `NaturalRestriction(F)`; `BRepTool::natural_restriction(&face)?`.
    pub fn natural_restriction(face: &FaceView<'_>) -> Result<bool, Failure> {
        Ok(face_tshape(face, "BRep_Tool::NaturalRestriction")?.natural_restriction())
    }

    /// `IsGeometric(F)`: the face has a surface; `BRepTool::is_geometric_face(&face)?`.
    pub fn is_geometric_face(face: &FaceView<'_>) -> Result<bool, Failure> {
        Ok(face_tshape(face, "BRep_Tool::IsGeometric")?
            .surface()
            .is_some())
    }
}
