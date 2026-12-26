//! Eligibility detector for the convex polyhedron exact offset-shrink-and-expand fast path.
use super::vec3::{Vec3, dot, from_point3, norm, normalize, sub};
use crate::blend_func::SectionShape;
use crate::chfi_ds::lock;
use crate::chfi3d::ChFi3dFilBuilder;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::{BRepAdaptorCurve, BRepAdaptorSurface};
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Edge, Face, Shape};
use martensite_tkbrep::toptools::IndexedMapOfShape;
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkmath::geom_abs::{CurveType, SurfaceType};

/// A closed half-space `{ x : normal · x <= offset }` with unit outward normal.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HalfSpace {
    pub normal: Vec3,
    pub offset: f64,
}

/// Verified convex polyhedron input ready for exact shrinking by `radius`.
pub(crate) struct ConvexPolyhedronInput {
    pub planes: Vec<HalfSpace>,
    pub bbox_min: Vec3,
    pub bbox_max: Vec3,
    pub radius: f64,
}

/// Checks whether `builder` asks for a constant-radius circular fillet on every edge
/// of a single closed, strictly convex polyhedron solid.
pub(crate) fn detect_convex_polyhedron(
    builder: &ChFi3dFilBuilder,
) -> Result<Option<ConvexPolyhedronInput>, Failure> {
    if builder.section_shape != SectionShape::Rational {
        return Ok(None);
    }
    let Some(radius) = uniform_constant_radius(builder)? else {
        return Ok(None);
    };
    let Some(solid) = single_clean_solid(&builder.base.my_shape)? else {
        return Ok(None);
    };
    if !all_solid_edges_in_contours(builder, &solid)? {
        return Ok(None);
    }
    let Some(raw_planes) = extract_planar_faces(&solid)? else {
        return Ok(None);
    };
    let Some((vertices, bbox_min, bbox_max, scale)) = collect_vertices_and_bbox(&solid)? else {
        return Ok(None);
    };
    let planes = deduplicate_half_spaces(&raw_planes, scale);
    if planes.len() < 4 {
        return Ok(None);
    }
    if !verify_strict_convexity(&planes, &vertices, scale) {
        return Ok(None);
    }
    Ok(Some(ConvexPolyhedronInput {
        planes,
        bbox_min,
        bbox_max,
        radius,
    }))
}

/// Returns the shared positive constant radius if every contour is a constant-radius
/// fillet spine with no custom law and the exact same radius.
fn uniform_constant_radius(builder: &ChFi3dFilBuilder) -> Result<Option<f64>, Failure> {
    if builder.base.my_list_stripe.is_empty() {
        return Ok(None);
    }
    let mut shared_radius: Option<f64> = None;
    for stripe in &builder.base.my_list_stripe {
        let Some(spine) = lock(stripe).spine().cloned() else {
            return Ok(None);
        };
        let guard = lock(&spine);
        let Some(fsp) = guard.as_fil_spine() else {
            return Ok(None);
        };
        if !fsp.laws().is_empty()
            || !fsp.is_constant()
            || !fsp.section_law().is_circular()
            || fsp.is_asymmetric()
            || fsp.nb_edges() < 1
            || fsp.setback(&fsp.first_vertex()?).is_some()
            || fsp.setback(&fsp.last_vertex()?).is_some()
        {
            return Ok(None);
        }
        let r = fsp.radius()?;
        if !r.is_finite() || r <= precision::confusion() {
            return Ok(None);
        }
        match shared_radius {
            None => shared_radius = Some(r),
            Some(prev) if (prev - r).abs() > precision::confusion() => return Ok(None),
            Some(_) => {}
        }
    }
    Ok(shared_radius)
}

/// Ensures `shape` contains exactly one solid and no stray shells/faces outside it.
fn single_clean_solid(shape: &Shape) -> Result<Option<Shape>, Failure> {
    let mut solids = Explorer::new(shape, ShapeEnum::Solid, ShapeEnum::Shape)?;
    if !solids.more() {
        return Ok(None);
    }
    let solid = solids.current().clone();
    solids.next()?;
    if solids.more() {
        return Ok(None);
    }
    let free_shells = Explorer::new(shape, ShapeEnum::Shell, ShapeEnum::Solid)?;
    if free_shells.more() {
        return Ok(None);
    }
    let free_faces = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shell)?;
    if free_faces.more() {
        return Ok(None);
    }
    Ok(Some(solid))
}

/// Verifies every edge of `solid` is non-degenerated, straight, and present in the
/// builder's contours, and that every contour edge belongs to `solid`.
fn all_solid_edges_in_contours(builder: &ChFi3dFilBuilder, solid: &Shape) -> Result<bool, Failure> {
    let mut solid_edges = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(solid, ShapeEnum::Edge, &mut solid_edges)?;
    if solid_edges.extent() < 6 {
        return Ok(false);
    }
    for idx in 1..=solid_edges.extent() {
        let edge = topods::edge(solid_edges.find_key(idx)?)?;
        if BRepTool::degenerated(&edge)? {
            return Ok(false);
        }
        if !edge_is_straight_line(&edge)? {
            return Ok(false);
        }
        if builder.base.contains(&edge)? == 0 {
            return Ok(false);
        }
    }
    // Reject if any contour references an edge outside this solid.
    for stripe in &builder.base.my_list_stripe {
        let Some(spine) = lock(stripe).spine().cloned() else {
            return Ok(false);
        };
        let sp = lock(&spine);
        for j in 1..=sp.nb_edges() {
            let e = sp.edges(j)?;
            if !solid_edges.contains(e.as_ref()) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Returns true when the edge's underlying 3D curve is a straight line.
fn edge_is_straight_line(edge: &Edge) -> Result<bool, Failure> {
    let curve = BRepAdaptorCurve::with_edge(edge)?;
    Ok(curve.get_type()? == CurveType::Line)
}

/// Extracts outward-oriented half-spaces for every face of `solid`.
/// Returns `None` if fewer than 4 faces exist, any face is non-planar, or any face
/// has interior hole wires.
fn extract_planar_faces(solid: &Shape) -> Result<Option<Vec<HalfSpace>>, Failure> {
    let mut faces = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(solid, ShapeEnum::Face, &mut faces)?;
    if faces.extent() < 4 {
        return Ok(None);
    }
    let mut planes = Vec::with_capacity(faces.extent());
    for idx in 1..=faces.extent() {
        let face = topods::face(faces.find_key(idx)?)?;
        if !has_single_wire(&face)? {
            return Ok(None);
        }
        let Some(hs) = face_outward_half_space(&face)? else {
            return Ok(None);
        };
        planes.push(hs);
    }
    Ok(Some(planes))
}

/// Returns true iff `face` has exactly one boundary wire (no interior holes).
fn has_single_wire(face: &Face) -> Result<bool, Failure> {
    let mut wires = Explorer::new(face.as_ref(), ShapeEnum::Wire, ShapeEnum::Shape)?;
    if !wires.more() {
        return Ok(false);
    }
    wires.next()?;
    Ok(!wires.more())
}

/// Returns the outward unit half-space of a planar face, or `None` if non-planar.
fn face_outward_half_space(face: &Face) -> Result<Option<HalfSpace>, Failure> {
    let surf = BRepAdaptorSurface::with_face(face, false)?;
    if surf.get_type()? != SurfaceType::Plane {
        return Ok(None);
    }
    // `Plane3::coefficients()` already accounts for left-handed Axis3 frames.
    let [mut nx, mut ny, mut nz, mut c] = surf.plane()?.coefficients()?;
    if face.orientation() == Orientation::Reversed {
        nx = -nx;
        ny = -ny;
        nz = -nz;
        c = -c;
    }
    let Some(normal) = normalize([nx, ny, nz]) else {
        return Ok(None);
    };
    let raw_len = norm([nx, ny, nz]);
    let offset = -c / raw_len;
    if !offset.is_finite() {
        return Ok(None);
    }
    Ok(Some(HalfSpace { normal, offset }))
}

type VertexBBox = (Vec<Vec3>, Vec3, Vec3, f64);

/// Collects all vertex coordinates of `solid`, their axis-aligned bounding box, and scale.
fn collect_vertices_and_bbox(solid: &Shape) -> Result<Option<VertexBBox>, Failure> {
    let mut vmap = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(solid, ShapeEnum::Vertex, &mut vmap)?;
    if vmap.extent() < 4 {
        return Ok(None);
    }
    let mut verts = Vec::with_capacity(vmap.extent());
    let mut bmin = [f64::INFINITY; 3];
    let mut bmax = [f64::NEG_INFINITY; 3];
    for idx in 1..=vmap.extent() {
        let v = topods::vertex(vmap.find_key(idx)?)?;
        let p = from_point3(BRepTool::pnt(&v)?);
        for k in 0..3 {
            bmin[k] = bmin[k].min(p[k]);
            bmax[k] = bmax[k].max(p[k]);
        }
        verts.push(p);
    }
    let diag = norm(sub(bmax, bmin));
    if !diag.is_finite() || diag <= 1.0e-7 {
        return Ok(None);
    }
    Ok(Some((verts, bmin, bmax, diag.max(1.0))))
}

/// Merges coplanar half-spaces with nearly identical outward normal and plane offset.
fn deduplicate_half_spaces(raw: &[HalfSpace], scale: f64) -> Vec<HalfSpace> {
    let dist_tol = 1.0e-6 * scale;
    let mut unique: Vec<HalfSpace> = Vec::with_capacity(raw.len());
    for &hs in raw {
        let duplicate = unique.iter().any(|prev| {
            dot(prev.normal, hs.normal) > 1.0 - 1.0e-10
                && (prev.offset - hs.offset).abs() <= dist_tol
        });
        if !duplicate {
            unique.push(hs);
        }
    }
    unique
}

/// Verifies every vertex lies inside every half-space (`n · v <= d + tol`) and every
/// half-space has at least one vertex strictly inside (`n · v < d - tol`).
fn verify_strict_convexity(planes: &[HalfSpace], vertices: &[Vec3], scale: f64) -> bool {
    let tol = 1.0e-6 * scale;
    for plane in planes {
        let mut has_strictly_inside = false;
        for &v in vertices {
            let signed = dot(plane.normal, v) - plane.offset;
            if signed > tol {
                return false;
            }
            if signed < -tol {
                has_strictly_inside = true;
            }
        }
        if !has_strictly_inside {
            return false;
        }
    }
    true
}
