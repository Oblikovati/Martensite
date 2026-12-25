//! The face-face blend put into a solid (#698): the region between the blend section
//! and the corner of the two faces, swept along the straight guide of two planar faces,
//! is added to the solid (ball outside the material) or removed from it (ball inside).
use super::revolution;
use super::{FaceBlend, FaceBlendOptions, face_blend_decline};
use martensite_tkbo::brep_algo_api::{BRepAlgoAPICut, BRepAlgoAPIFuse};
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topods::{Face, Shape};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::geom::{GeomCurve, GeomSurface};
use martensite_tkmath::geom_abs::SurfaceType;
use martensite_tkmath::gp::Axis1;
use martensite_tkmath::gp::{Point3, Vector3};
use martensite_tkprim::brep_prim_api::{BRepPrimAPIMakePrism, BRepPrimAPIMakeRevol};
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakeShape,
    BRepBuilderAPIMakeVertex, BRepBuilderAPIMakeWire,
};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;

/// Where the rolling ball is with respect to the material of the solid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BallSide {
    /// On the side of the outer normals: the blend adds material between the faces.
    #[default]
    Outside,
    /// On the side of the inner normals: the blend removes material between the faces.
    Inside,
}

/// The unit normal of a planar face's plane; a decline for any other surface, since the
/// sweep of a constant section needs the straight guide of two planes.
fn plane_normal(face: &Face) -> Result<Vector3, Failure> {
    let a = BRepAdaptorSurface::with_face(face, true)?;
    if a.get_type()? != SurfaceType::Plane {
        return Err(face_blend_decline(&format!(
            "face of type {:?} in a solid face blend, expected planar faces",
            a.get_type()?
        )));
    }
    Ok(Vector3::from(a.plane()?.axis().direction()))
}

/// The first section of the blend (`u` runs across it) and its parameter range.
fn first_section(blend: &FaceBlend) -> Result<(Handle<dyn GeomCurve>, [f64; 4]), Failure> {
    let s = blend
        .surface
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null surface"))?;
    let (u0, u1, v0, v1) = s.bounds();
    Ok((s.v_iso(v0)?, [u0, u1, v0, v1]))
}

/// The apex of the end tangents: on the tangent at `p1` where it meets the plane of
/// normal `n2` through `p2`; a decline when the tangent is parallel to that plane.
fn apex(p1: Point3, d1: Vector3, p2: Point3, n2: Vector3) -> Result<Point3, Failure> {
    let den = d1.dot(n2);
    if den == 0. {
        return Err(face_blend_decline(
            "the section tangent is parallel to the second face, expected faces that open below 180 degrees",
        ));
    }
    let k = Vector3::between(p1, p2).dot(n2) / den;
    Ok(p1.translated(d1 * k))
}

/// The planar face between the first section and the two tangent legs to the apex.
fn corner_section(blend: &FaceBlend, n2: Vector3) -> Result<(Face, Vector3), Failure> {
    let (curve, [u0, u1, v0, v1]) = first_section(blend)?;
    let c = curve
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null section"))?;
    let ((p1, d1), p2) = (c.d1(u0)?, c.value(u1)?);
    let t = apex(p1, d1, p2, n2)?;
    let vertex = |p: Point3| BRepBuilderAPIMakeVertex::new(p)?.vertex();
    let (a, b, apex_v) = (vertex(p1)?, vertex(p2)?, vertex(t)?);
    let arc = BRepBuilderAPIMakeEdge::from_curve_vertices_params(&curve, &a, &b, u0, u1)?.edge()?;
    let leg2 = BRepBuilderAPIMakeEdge::from_vertices(&b, &apex_v)?.edge()?;
    let leg1 = BRepBuilderAPIMakeEdge::from_vertices(&apex_v, &a)?.edge()?;
    let wire = BRepBuilderAPIMakeWire::from_three_edges(&arc, &leg2, &leg1)?.wire()?;
    let face = BRepBuilderAPIMakeFace::from_wire(&wire, true)?.face()?;
    let s = blend
        .surface
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null surface"))?;
    Ok((face, Vector3::between(s.value(u0, v0)?, s.value(u0, v1)?)))
}

/// The solid with the corner region added (ball outside) or removed (ball inside);
/// Standard_Failure naming the operation when the boolean fails.
fn combined(shape: &Shape, region: &Shape, side: BallSide) -> Result<Shape, Failure> {
    let (done, result) = match side {
        BallSide::Outside => {
            let op = BRepAlgoAPIFuse::from_shapes(shape, region)?;
            (op.is_done(), op.shape().to_shape())
        }
        BallSide::Inside => {
            let op = BRepAlgoAPICut::from_shapes(shape, region)?;
            (op.is_done(), op.shape().to_shape())
        }
    };
    if done {
        return Ok(result);
    }
    Err(Failure::with_message(
        "Standard_Failure",
        &format!(
            "face blend: the {side:?} boolean with the corner region failed, expected a done boolean"
        ),
    ))
}

/// The corner region of the blend: extruded along the straight guide of two planes, or
/// revolved about the common axis of two surfaces of revolution; a decline for any other
/// pair, whose sections change along the guide.
fn corner_region(blend: &FaceBlend, faces: [&Face; 2], tol: f64) -> Result<Shape, Failure> {
    let Some(axis) = revolution::common_axis(faces)? else {
        plane_normal(faces[0])?;
        let n2 = plane_normal(faces[1])?;
        let (section, along) = corner_section(blend, n2)?;
        return Ok(
            BRepPrimAPIMakePrism::new(&section.into_shape(), along, false, true)?
                .shape()?
                .clone(),
        );
    };
    revolved_region(blend, faces, &axis, tol)
}

/// The section face bounded by the first blend section and the meridians of both faces
/// to their corner, revolved about `axis` over the span of the blend.
fn revolved_region(
    blend: &FaceBlend,
    faces: [&Face; 2],
    axis: &Axis1,
    tol: f64,
) -> Result<Shape, Failure> {
    let (curve, [u0, u1, _, v1]) = first_section(blend)?;
    let c = curve
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null section"))?;
    let (p1, p2) = (c.value(u0)?, c.value(u1)?);
    let m1 = revolution::meridian(faces[0], axis, p1)?;
    let m2 = revolution::meridian(faces[1], axis, p2)?;
    let k = revolution::meridian_corner(&m1, &m2, tol)?;
    let vertex = |p: Point3| BRepBuilderAPIMakeVertex::new(p)?.vertex();
    let (a, b, kv) = (vertex(p1)?, vertex(p2)?, vertex(k)?);
    let arc = BRepBuilderAPIMakeEdge::from_curve_vertices_params(&curve, &a, &b, u0, u1)?.edge()?;
    let side2 = BRepBuilderAPIMakeEdge::from_curve_vertices(&m2, &b, &kv)?.edge()?;
    let side1 = BRepBuilderAPIMakeEdge::from_curve_vertices(&m1, &kv, &a)?.edge()?;
    let wire = BRepBuilderAPIMakeWire::from_three_edges(&arc, &side2, &side1)?.wire()?;
    let face = BRepBuilderAPIMakeFace::from_wire(&wire, true)?
        .face()?
        .into_shape();
    let s = blend
        .surface
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null surface"))?;
    let end = s.value(u0, v1)?;
    if end.distance(&p1) <= tol {
        return Ok(BRepPrimAPIMakeRevol::full(&face, axis.clone(), false)?
            .shape()?
            .clone());
    }
    let angle = angle_about(axis, p1, end)?;
    Ok(
        BRepPrimAPIMakeRevol::new(&face, axis.clone(), angle, false)?
            .shape()?
            .clone(),
    )
}

/// The signed angle about `axis` that takes `from` to `to`, in `]-2 pi, 2 pi[`.
fn angle_about(axis: &Axis1, from: Point3, to: Point3) -> Result<f64, Failure> {
    let d = Vector3::from(axis.direction());
    let radial = |p: Point3| {
        let v = Vector3::between(axis.location(), p);
        v - d * v.dot(d)
    };
    let (a, b) = (radial(from), radial(to));
    Ok(d.dot(a.crossed(b)).atan2(a.dot(b)))
}

/// `BRepFilletAPIMakeFaceBlend`: the solid `shape` with a face-face blend of radius
/// `radius` between its faces `face1` and `face2`, which share no edge: two planes, or two
/// coaxial surfaces of revolution (plane normal to the axis, cylinder, cone, sphere,
/// torus).
///
/// ```ignore
/// let made = BRepFilletAPIMakeFaceBlend::new(&solid, &floor, &wall, 2.0, FaceBlendOptions::default())?;
/// let result = made.shape();
/// ```
pub struct BRepFilletAPIMakeFaceBlend {
    blend: FaceBlend,
    shape: Shape,
}

impl BRepFilletAPIMakeFaceBlend {
    /// The blended solid; a decline named `FACE_BLEND_DECLINE` for a case it cannot
    /// build, and Standard_Failure naming the check when the result is not valid.
    pub fn new(
        shape: &Shape,
        face1: &Face,
        face2: &Face,
        radius: f64,
        options: FaceBlendOptions,
    ) -> Result<Self, Failure> {
        let blend = FaceBlend::compute(face1, face2, radius, options)?;
        let region = corner_region(&blend, [face1, face2], options.tol3d)?;
        let result = combined(shape, &region, options.side)?;
        if !BRepCheckAnalyzer::new(&result, true, false, false)?.is_valid()? {
            return Err(Failure::with_message(
                "Standard_Failure",
                &format!(
                    "face blend of radius {radius}: the result fails BRepCheck, expected a valid solid"
                ),
            ));
        }
        Ok(Self {
            blend,
            shape: result,
        })
    }

    /// The blended solid; `made.shape()`.
    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    /// The blend surface and its contact curves; `made.blend().tolerance`.
    pub fn blend(&self) -> &FaceBlend {
        &self.blend
    }
}
