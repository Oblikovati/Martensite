//! `BRepLib::ContinuityOfFaces`: the continuity between two faces along an edge,
//! sampled at 21 points.
mod properties;
mod samples;

use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{Edge, Face};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::Geom2dCurve;
use martensite_tkg3d::geom::{GeomElementarySurface, GeomRectangularTrimmedSurface, GeomSurface};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkmath::geom_abs::Shape as Continuity;
use martensite_tkmath::toploc::Location;
use properties::SurfaceProperties;

/// The edge as seen from each face and its curves on them.
struct EdgeCurves {
    in_face2: Edge,
    curve1: Handle<dyn Geom2dCurve>,
    curve2: Handle<dyn Geom2dCurve>,
}

/// The FORWARD-face occurrence of the edge in the first face (null when absent).
fn edge_in_face(edge: &Edge, face: &Face) -> Result<Edge, Failure> {
    let mut explorer = Explorer::new(face, ShapeEnum::Edge, ShapeEnum::Shape)?;
    while explorer.more() {
        if explorer.current().is_same(edge) {
            return Ok(Edge::unchecked(explorer.current().clone()));
        }
        explorer.next()?;
    }
    Ok(Edge::default())
}

/// The curves of the edge on both faces: on two distinct faces for which the edge is a
/// seam, the occurrence found in the first face (and its reverse on the second face);
/// otherwise the edge itself (reversed on the second face for a seam of one face).
/// None when the first face lacks the seam edge.
fn edge_curves(edge: &Edge, face1: &Face, face2: &Face) -> Result<Option<EdgeCurves>, Failure> {
    let seam_on_both = !face1.is_same(face2)
        && BRepTool::is_closed_on_face(edge, face1)?
        && BRepTool::is_closed_on_face(edge, face2)?;
    if seam_on_both {
        // Find the edge in the face 1: this edge will have correct orientation
        let forward1 = Face::unchecked(face1.oriented(Orientation::Forward));
        let in_face1 = edge_in_face(edge, &forward1)?;
        if in_face1.is_null() {
            return Ok(None);
        }
        let curve1 = BRepTool::curve_on_face(&in_face1, &forward1)?.pcurve;
        let forward2 = Face::unchecked(face2.oriented(Orientation::Forward));
        let in_face2 = Edge::unchecked(in_face1.reversed());
        let curve2 = BRepTool::curve_on_face(&in_face2, &forward2)?.pcurve;
        return Ok(Some(EdgeCurves {
            in_face2,
            curve1,
            curve2,
        }));
    }
    // Obtaining of pcurves of edge on two faces.
    let curve1 = BRepTool::curve_on_face(edge, face1)?.pcurve;
    // For the case of seam edge
    let in_face2 = if face1.is_same(face2) {
        Edge::unchecked(edge.reversed())
    } else {
        edge.clone()
    };
    let curve2 = BRepTool::curve_on_face(&in_face2, face2)?.pcurve;
    Ok(Some(EdgeCurves {
        in_face2,
        curve1,
        curve2,
    }))
}

type BasisSurfaceInfo = (
    Handle<dyn GeomSurface>,
    Location,
    Option<samples::TrimBounds>,
);

/// The surface of the face without its rectangular trimming, its location, and optional trim.
fn basis_surface(face: &Face) -> Result<BasisSurfaceInfo, Failure> {
    let (surface, location) = BRepTool::surface_with_location(face)?;
    if let Some(trimmed) = surface.cast::<GeomRectangularTrimmedSurface>().get() {
        return Ok((trimmed.basis_surface(), location, Some(trimmed.bounds())));
    }
    Ok((surface, location, None))
}

/// `BRepLib::ContinuityOfFaces(theEdge, theFace1, theFace2, theAngleTol)`: C0 when a
/// curve on surface is missing or the faces fold back; CN for a seam of one elementary
/// surface; otherwise the lowest continuity (G1, C1, G2, C2) found at 21 samples of the
/// edge range shrunk by 1%, starting from C2 (CN for two elementary surfaces, where C2
/// also becomes CN); `brep_lib::continuity_of_faces(&edge, &f1, &f2, 1e-10)?`.
pub fn continuity_of_faces(
    edge: &Edge,
    face1: &Face,
    face2: &Face,
    angle_tol: f64,
) -> Result<Continuity, Failure> {
    let Some(curves) = edge_curves(edge, face1, face2)? else {
        return Ok(Continuity::C0);
    };
    if curves.curve1.is_null() || curves.curve2.is_null() {
        return Ok(Continuity::C0);
    }
    let (s1, loc1, trim1) = basis_surface(face1)?;
    let (s2, loc2, trim2) = basis_surface(face2)?;
    let is_elem = s1.cast::<dyn GeomElementarySurface>().is_some()
        && s2.cast::<dyn GeomElementarySurface>().is_some();
    if face1.is_equal(face2) && is_elem {
        return Ok(Continuity::CN);
    }
    eval_face_continuity(
        edge,
        (face1, face2, &curves),
        ((&s1, &loc1, trim1), (&s2, &loc2, trim2)),
        (angle_tol, is_elem),
    )
}

type FacePlaneSpec<'a> = (
    &'a Handle<dyn GeomSurface>,
    &'a Location,
    Option<samples::TrimBounds>,
);

fn eval_face_continuity(
    edge: &Edge,
    (face1, face2, curves): (&Face, &Face, &EdgeCurves),
    (spec1, spec2): (FacePlaneSpec<'_>, FacePlaneSpec<'_>),
    (angle_tol, is_elementary): (f64, bool),
) -> Result<Continuity, Failure> {
    let rev = (
        face1.orientation() == Orientation::Reversed,
        face2.orientation() == Orientation::Reversed,
    );
    let sp1 = SurfaceProperties::new(spec1.0, spec1.1.transformation(), &curves.curve1, rev.0)?;
    let sp2 = SurfaceProperties::new(spec2.0, spec2.1.transformation(), &curves.curve2, rev.1)?;
    let p1 = (spec1, &curves.curve1);
    let p2 = (spec2, &curves.curve2);
    let single_sample = samples::is_constant_linear_plane_pair(edge, p1, p2)?;
    let sampler = samples::Sampler {
        edge,
        face2,
        in_face2: &curves.in_face2,
        angle_tol,
        faces_reversed: rev,
        single_sample,
    };
    promote_elementary_c2(sampler.run(sp1, sp2, is_elementary)?, is_elementary)
}

fn promote_elementary_c2(cont: Continuity, is_elementary: bool) -> Result<Continuity, Failure> {
    if is_elementary && cont == Continuity::C2 {
        return Ok(Continuity::CN);
    }
    Ok(cont)
}
