//! Eligibility detector for the convex polyhedron exact offset-shrink-and-expand fast path.
use super::convex_round_decline;
use super::geom::point_dot;
use super::history::{map_original_edges, map_original_vertices};
use super::types::{ConvexPolyhedronInput, ConvexTolerances, HalfSpace};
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
use martensite_tkmath::gp::{Direction3, Point3};

/// Raw planar face paired with its outward normal and offset before coplanar merging.
struct RawPlanarFace {
    face: Face,
    normal: Direction3,
    offset: f64,
}

/// Checks whether `builder` specifies a constant-radius circular fillet on every edge
/// of a single closed, strictly convex polyhedron solid.
pub(crate) fn detect_convex_polyhedron(
    builder: &ChFi3dFilBuilder,
) -> Result<Option<ConvexPolyhedronInput>, Failure> {
    let Some(radius) = uniform_constant_radius(builder)? else {
        return Ok(None);
    };
    let Some(solid) = single_clean_solid(&builder.base.my_shape)? else {
        return Ok(None);
    };
    if !all_solid_edges_in_contours(builder, &solid)? {
        return Ok(None);
    }
    let Some(raw_faces) = extract_planar_faces(&solid)? else {
        return Ok(None);
    };
    build_polyhedron_input(builder, &solid, &raw_faces, radius)
}

fn build_polyhedron_input(
    builder: &ChFi3dFilBuilder,
    solid: &Shape,
    raw_faces: &[RawPlanarFace],
    radius: f64,
) -> Result<Option<ConvexPolyhedronInput>, Failure> {
    let Some((vertices, bbox_min, bbox_max, diag)) = collect_vertices_and_bbox(solid)? else {
        return Ok(None);
    };
    let tolerances = ConvexTolerances::from_builder(builder);
    let (planes, face_planes) = merge_coplanar_faces(raw_faces, diag, tolerances);
    if planes.len() < 4 || !verify_strict_convexity(&planes, &vertices, diag, tolerances) {
        return Ok(None);
    }
    if !check_section_shape_policy(builder, solid)? {
        return Ok(None);
    }
    let original_edges = map_original_edges(builder, solid, &face_planes)?;
    let original_vertices = map_original_vertices(builder, solid, &face_planes)?;
    Ok(Some(ConvexPolyhedronInput {
        planes,
        vertices,
        original_edges,
        original_vertices,
        bbox_min,
        bbox_max,
        diag,
        radius,
        tolerances,
    }))
}

/// Enforces section-shape policy: declines non-`Rational` shapes on 4+-valent polyhedron
/// apices instead of falling back to `GeomPlate`, while allowing `ChFi3d` on 3-valent solids.
fn check_section_shape_policy(builder: &ChFi3dFilBuilder, solid: &Shape) -> Result<bool, Failure> {
    if builder.section_shape == SectionShape::Rational {
        return Ok(true);
    }
    let max_valence = max_vertex_valence(builder, solid)?;
    if max_valence < 4 {
        return Ok(false);
    }
    Err(convex_round_decline(&format!(
        "section_shape = {:?} on convex polyhedron with {max_valence}-valent apex, expected SectionShape::Rational",
        builder.section_shape
    )))
}

/// Maximum number of distinct non-degenerated edges meeting at any vertex of `solid`.
fn max_vertex_valence(builder: &ChFi3dFilBuilder, solid: &Shape) -> Result<usize, Failure> {
    let mut vmap = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(solid, ShapeEnum::Vertex, &mut vmap)?;
    let mut max_val = 0usize;
    for idx in 1..=vmap.extent() {
        let v = vmap.find_key(idx)?;
        let count = distinct_edge_count(builder, v)?;
        max_val = max_val.max(count);
    }
    Ok(max_val)
}

fn distinct_edge_count(builder: &ChFi3dFilBuilder, v: &Shape) -> Result<usize, Failure> {
    let mut seen: Vec<Shape> = Vec::new();
    for e in builder.base.my_ve_map.find_from_key(v)?.iter() {
        if !seen.iter().any(|prev| prev.is_same(e)) {
            seen.push(e.clone());
        }
    }
    Ok(seen.len())
}

/// Returns the shared positive constant radius if every contour is a constant-radius
/// circular fillet spine without setbacks or custom laws (tolerating `simulate()` laws).
fn uniform_constant_radius(builder: &ChFi3dFilBuilder) -> Result<Option<f64>, Failure> {
    if builder.base.my_list_stripe.is_empty() {
        return Ok(None);
    }
    let mut shared_radius: Option<f64> = None;
    for stripe in &builder.base.my_list_stripe {
        let Some(r) = stripe_constant_radius(stripe)? else {
            return Ok(None);
        };
        if shared_radius.is_some_and(|prev| (prev - r).abs() > precision::confusion()) {
            return Ok(None);
        }
        shared_radius = Some(r);
    }
    Ok(shared_radius)
}

/// Extracts a single contour's constant circular radius, or `None` if ineligible.
fn stripe_constant_radius(stripe: &crate::chfi_ds::StripeHandle) -> Result<Option<f64>, Failure> {
    let Some(spine) = lock(stripe).spine().cloned() else {
        return Ok(None);
    };
    let guard = lock(&spine);
    let Some(fsp) = guard.as_fil_spine() else {
        return Ok(None);
    };
    // `is_constant()` already rejects caller-supplied spine/edge laws while allowing
    // cached `laws` populated by `simulate()` on constant-radius spines (#699).
    let ineligible = !fsp.is_constant()
        || !fsp.section_law().is_circular()
        || fsp.is_asymmetric()
        || fsp.nb_edges() < 1
        || fsp.setback(&fsp.first_vertex()?).is_some()
        || fsp.setback(&fsp.last_vertex()?).is_some();
    if ineligible {
        return Ok(None);
    }
    let r = fsp.radius()?;
    Ok((r.is_finite() && r > precision::confusion()).then_some(r))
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
    let has_stray = Explorer::new(shape, ShapeEnum::Shell, ShapeEnum::Solid)?.more()
        || Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shell)?.more();
    Ok((!has_stray).then_some(solid))
}

/// Verifies every edge of `solid` is non-degenerated, straight, and present in the
/// builder's contours, and that every contour edge belongs to `solid`.
fn all_solid_edges_in_contours(builder: &ChFi3dFilBuilder, solid: &Shape) -> Result<bool, Failure> {
    let mut solid_edges = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(solid, ShapeEnum::Edge, &mut solid_edges)?;
    if solid_edges.extent() < 6 || !every_solid_edge_listed(builder, &solid_edges)? {
        return Ok(false);
    }
    every_contour_edge_in_solid(builder, &solid_edges)
}

fn every_solid_edge_listed(
    builder: &ChFi3dFilBuilder,
    solid_edges: &IndexedMapOfShape,
) -> Result<bool, Failure> {
    for idx in 1..=solid_edges.extent() {
        let edge = topods::edge(solid_edges.find_key(idx)?)?;
        let straight = !BRepTool::degenerated(&edge)? && edge_is_straight_line(&edge)?;
        if !straight || builder.base.contains(&edge)? == 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

fn every_contour_edge_in_solid(
    builder: &ChFi3dFilBuilder,
    solid_edges: &IndexedMapOfShape,
) -> Result<bool, Failure> {
    for stripe in &builder.base.my_list_stripe {
        let Some(spine) = lock(stripe).spine().cloned() else {
            return Ok(false);
        };
        if !spine_edges_in_map(&spine, solid_edges)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn spine_edges_in_map(
    spine: &crate::chfi_ds::SpineHandle,
    solid_edges: &IndexedMapOfShape,
) -> Result<bool, Failure> {
    let sp = lock(spine);
    for j in 1..=sp.nb_edges() {
        if !solid_edges.contains(sp.edges(j)?.as_ref()) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn edge_is_straight_line(edge: &Edge) -> Result<bool, Failure> {
    Ok(BRepAdaptorCurve::with_edge(edge)?.get_type()? == CurveType::Line)
}

/// Extracts outward-oriented half-spaces for every face of `solid`.
fn extract_planar_faces(solid: &Shape) -> Result<Option<Vec<RawPlanarFace>>, Failure> {
    let mut faces = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(solid, ShapeEnum::Face, &mut faces)?;
    if faces.extent() < 4 {
        return Ok(None);
    }
    let mut raw = Vec::with_capacity(faces.extent());
    for idx in 1..=faces.extent() {
        let face = topods::face(faces.find_key(idx)?)?;
        let Some((normal, offset)) = face_outward_plane(&face)? else {
            return Ok(None);
        };
        raw.push(RawPlanarFace {
            face,
            normal,
            offset,
        });
    }
    Ok(Some(raw))
}

/// Returns `(normal, offset)` for a single-wire planar face, or `None` otherwise.
fn face_outward_plane(face: &Face) -> Result<Option<(Direction3, f64)>, Failure> {
    if !has_single_wire(face)? {
        return Ok(None);
    }
    let surf = BRepAdaptorSurface::with_face(face, false)?;
    if surf.get_type()? != SurfaceType::Plane {
        return Ok(None);
    }
    let [mut nx, mut ny, mut nz, mut c] = surf.plane()?.coefficients()?;
    if face.orientation() == Orientation::Reversed {
        (nx, ny, nz, c) = (-nx, -ny, -nz, -c);
    }
    let len = (nx * nx + ny * ny + nz * nz).sqrt();
    let offset = -c / len;
    if !offset.is_finite() || len <= precision::confusion() {
        return Ok(None);
    }
    Ok(Direction3::new(nx, ny, nz).ok().map(|n| (n, offset)))
}

fn has_single_wire(face: &Face) -> Result<bool, Failure> {
    let mut wires = Explorer::new(face.as_ref(), ShapeEnum::Wire, ShapeEnum::Shape)?;
    if !wires.more() {
        return Ok(false);
    }
    wires.next()?;
    Ok(!wires.more())
}

type VertexBBox = (Vec<Point3>, Point3, Point3, f64);

/// Collects all vertex coordinates of `solid`, their bounding box, and diagonal scale.
fn collect_vertices_and_bbox(solid: &Shape) -> Result<Option<VertexBBox>, Failure> {
    let mut vmap = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(solid, ShapeEnum::Vertex, &mut vmap)?;
    if vmap.extent() < 4 {
        return Ok(None);
    }
    let mut verts = Vec::with_capacity(vmap.extent());
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for idx in 1..=vmap.extent() {
        let p = BRepTool::pnt(&topods::vertex(vmap.find_key(idx)?)?)?;
        update_bbox(&mut lo, &mut hi, p);
        verts.push(p);
    }
    let (bmin, bmax) = (
        Point3::new(lo[0], lo[1], lo[2]),
        Point3::new(hi[0], hi[1], hi[2]),
    );
    let diag = bmin.distance(&bmax);
    Ok(
        (diag.is_finite() && diag > precision::confusion()).then_some((
            verts,
            bmin,
            bmax,
            diag.max(1.0),
        )),
    )
}

fn update_bbox(lo: &mut [f64; 3], hi: &mut [f64; 3], p: Point3) {
    for ((l, h), &v) in lo.iter_mut().zip(hi.iter_mut()).zip(p.coordinates()) {
        *l = l.min(v);
        *h = h.max(v);
    }
}

/// Groups coplanar faces into unique half-spaces and records each face's plane index.
fn merge_coplanar_faces(
    raw: &[RawPlanarFace],
    diag: f64,
    tols: ConvexTolerances,
) -> (Vec<HalfSpace>, Vec<(Face, usize)>) {
    let dist_tol = (1.0e-6 * diag)
        .min(tols.spatial)
        .max(precision::confusion());
    let ang_tol = tols.angular.min(1.0e-5).max(precision::angular());
    let mut planes: Vec<HalfSpace> = Vec::with_capacity(raw.len());
    let mut face_planes: Vec<(Face, usize)> = Vec::with_capacity(raw.len());
    for item in raw {
        let pid = assign_coplanar_plane(&mut planes, item, dist_tol, ang_tol);
        face_planes.push((item.face.clone(), pid));
    }
    (planes, face_planes)
}

fn assign_coplanar_plane(
    planes: &mut Vec<HalfSpace>,
    item: &RawPlanarFace,
    dist_tol: f64,
    ang_tol: f64,
) -> usize {
    let existing = planes.iter().position(|p| {
        p.normal.is_equal(&item.normal, ang_tol) && (p.offset - item.offset).abs() <= dist_tol
    });
    if let Some(idx) = existing {
        planes[idx].source_faces.push(item.face.clone());
        return idx;
    }
    let idx = planes.len();
    planes.push(HalfSpace {
        normal: item.normal,
        offset: item.offset,
        source_faces: vec![item.face.clone()],
    });
    idx
}

/// Verifies every vertex lies inside every half-space and each half-space has a strictly
/// interior vertex.
fn verify_strict_convexity(
    planes: &[HalfSpace],
    vertices: &[Point3],
    diag: f64,
    tols: ConvexTolerances,
) -> bool {
    let tol = (1.0e-6 * diag).max(tols.spatial);
    planes
        .iter()
        .all(|plane| plane_encloses_vertices(plane, vertices, tol))
}

fn plane_encloses_vertices(plane: &HalfSpace, vertices: &[Point3], tol: f64) -> bool {
    let mut has_strictly_inside = false;
    for &v in vertices {
        let signed = point_dot(plane.normal, v) - plane.offset;
        if signed > tol {
            return false;
        }
        if signed < -tol {
            has_strictly_inside = true;
        }
    }
    has_strictly_inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_cube_planes() -> Vec<HalfSpace> {
        let defs = [
            (-1.0, 0.0, 0.0, 0.0),
            (1.0, 0.0, 0.0, 1.0),
            (0.0, -1.0, 0.0, 0.0),
            (0.0, 1.0, 0.0, 1.0),
            (0.0, 0.0, -1.0, 0.0),
            (0.0, 0.0, 1.0, 1.0),
        ];
        defs.into_iter()
            .map(|(nx, ny, nz, offset)| HalfSpace {
                normal: Direction3::new(nx, ny, nz).unwrap(),
                offset,
                source_faces: Vec::new(),
            })
            .collect()
    }

    #[test]
    fn strict_convexity_accepts_cube_and_rejects_outside_vertex() {
        let planes = unit_cube_planes();
        let tols = ConvexTolerances {
            spatial: 1.0e-4,
            param_2d: 1.0e-5,
            approx_3d: 1.0e-4,
            angular: 1.0e-2,
        };
        let mut verts = vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1.0, 0.0, 0.0),
            Point3::new(0.0, 1.0, 0.0),
            Point3::new(0.0, 0.0, 1.0),
            Point3::new(1.0, 1.0, 1.0),
        ];
        assert!(verify_strict_convexity(&planes, &verts, 2.0, tols));
        verts.push(Point3::new(1.5, 0.5, 0.5));
        assert!(!verify_strict_convexity(&planes, &verts, 2.0, tols));
    }
}
