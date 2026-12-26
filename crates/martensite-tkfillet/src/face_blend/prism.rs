//! The conditioned fast path of the corner region of a face-face blend between two
//! planar faces (#698): their guide is straight and every section is the same, so the
//! region is the extrusion of its first section along the guide. It gives the faces,
//! the volume and the validity of the general region within 1e-6 (the test
//! `prism_fast_path_matches_the_general_region`).
use super::{FaceBlend, FacePair, face_blend_decline};
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topods::{Face, Shape, Wire};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::geom::{GeomCurve, GeomSurface};
use martensite_tkmath::geom_abs::SurfaceType;
use martensite_tkmath::gp::{Point3, Vector3};
use martensite_tkprim::brep_prim_api::BRepPrimAPIMakePrism;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakeShape,
    BRepBuilderAPIMakeVertex, BRepBuilderAPIMakeWire,
};

/// The unit normal of a planar face's plane; None for any other surface, whose
/// sections change along the guide.
fn plane_normal(face: &Face) -> Result<Option<Vector3>, Failure> {
    let a = BRepAdaptorSurface::with_face(face, true)?;
    if a.get_type()? != SurfaceType::Plane {
        return Ok(None);
    }
    Ok(Some(Vector3::from(a.plane()?.axis().direction())))
}

/// The first section of the blend (`u` runs across it) and its parameter range.
fn first_section(blend: &FaceBlend) -> Result<(Handle<dyn GeomCurve>, [f64; 4]), Failure> {
    let s = blend.surface.get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            "FaceBlend: blend surface handle is null in prism fast path, expected a GeomBSplineSurface",
        )
    })?;
    let (u0, u1, v0, v1) = s.bounds();
    Ok((s.v_iso(v0)?, [u0, u1, v0, v1]))
}

/// The apex of the end tangents: on the tangent at `p1` where it meets the plane of
/// normal `n2` through `p2`; a decline when the tangent is parallel to that plane.
fn apex(p1: Point3, d1: Vector3, p2: Point3, n2: Vector3) -> Result<Point3, Failure> {
    let speed = d1.magnitude();
    let den = d1.dot(n2);
    if speed <= precision::confusion() || den.abs() <= precision::angular() * speed {
        return Err(face_blend_decline(&format!(
            "section tangent dot second face normal = {den} (tangent magnitude = {speed}), expected |dot| > {} * magnitude (faces opening below 180 degrees)",
            precision::angular()
        )));
    }
    let k = Vector3::between(p1, p2).dot(n2) / den;
    Ok(p1.translated(d1 * k))
}

/// Builds the closed three-edge wire of the first section and its two tangent legs.
fn section_wire(
    curve: &Handle<dyn GeomCurve>,
    (u0, u1): (f64, f64),
    n2: Vector3,
) -> Result<Wire, Failure> {
    let c = curve.get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            &format!(
                "FaceBlend: section curve handle is null on [{u0}, {u1}], expected a GeomCurve"
            ),
        )
    })?;
    let ((p1, d1), p2) = (c.d1(u0)?, c.value(u1)?);
    let t = apex(p1, d1, p2, n2)?;
    let (a, b, apex_v) = (
        BRepBuilderAPIMakeVertex::new(p1)?.vertex()?,
        BRepBuilderAPIMakeVertex::new(p2)?.vertex()?,
        BRepBuilderAPIMakeVertex::new(t)?.vertex()?,
    );
    let arc = BRepBuilderAPIMakeEdge::from_curve_vertices_params(curve, &a, &b, u0, u1)?.edge()?;
    let leg2 = BRepBuilderAPIMakeEdge::from_vertices(&b, &apex_v)?.edge()?;
    let leg1 = BRepBuilderAPIMakeEdge::from_vertices(&apex_v, &a)?.edge()?;
    BRepBuilderAPIMakeWire::from_three_edges(&arc, &leg2, &leg1)?.wire()
}

/// The planar face between the first section and the two tangent legs, plus the guide vector.
fn corner_section(blend: &FaceBlend, n2: Vector3) -> Result<(Face, Vector3), Failure> {
    let (curve, [u0, u1, v0, v1]) = first_section(blend)?;
    let wire = section_wire(&curve, (u0, u1), n2)?;
    let face = BRepBuilderAPIMakeFace::from_wire(&wire, true)?.face()?;
    let s = blend.surface.get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            "FaceBlend: blend surface handle is null while computing extrusion vector, expected a GeomBSplineSurface",
        )
    })?;
    Ok((face, Vector3::between(s.value(u0, v0)?, s.value(u0, v1)?)))
}

/// The corner region of `blend` as the extrusion of its first section when both faces
/// are planar; None otherwise, for the general region.
pub(super) fn constant_section_region(
    blend: &FaceBlend,
    pair: &FacePair<'_>,
) -> Result<Option<Shape>, Failure> {
    let (Some(_), Some(n2)) = (plane_normal(pair.faces[0])?, plane_normal(pair.faces[1])?) else {
        return Ok(None);
    };
    let (section, along) = corner_section(blend, n2)?;
    let mut prism = BRepPrimAPIMakePrism::new(&section.into_shape(), along, false, true)?;
    Ok(Some(prism.shape()?.clone()))
}
