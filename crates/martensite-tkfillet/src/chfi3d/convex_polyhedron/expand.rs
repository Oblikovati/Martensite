//! Exact analytic B-Rep expansion `Q ⊕ B_R` into planar, cylindrical, and spherical faces.
use super::shrink::{ShrunkEdge, ShrunkFace, ShrunkPolyhedron};
use super::sphere_face::{ArcEdgeInfo, build_sphere_face};
use super::vec3::{Vec3, add, cross, dot, norm, normalize, scale, sub, to_dir3, to_point3};
use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topods::{Edge, Face, Shape, Shell, Solid, Vertex, Wire};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::{Geom2dCurve, Geom2dLine};
use martensite_tkg3d::geom::{
    GeomCircle, GeomCurve, GeomCylindricalSurface, GeomLine, GeomPlane, GeomSurface,
};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkmath::elslib;
use martensite_tkmath::gp::{Axis2, Axis3, Direction2, Point2};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_lib;
use std::collections::BTreeMap;

/// Expands the verified shrunk convex polyhedron `poly` by a ball of radius `radius`,
/// returning a valid closed B-Rep solid or `Ok(None)` if any geometric/check gate declines.
pub(crate) fn expand_polyhedron(
    poly: &ShrunkPolyhedron,
    radius: f64,
) -> Result<Option<Shape>, Failure> {
    let tol = precision::confusion();
    let builder = BRepBuilder::default();
    let corner_vertices = build_corner_vertices(poly, radius, tol, &builder)?;
    let (half_edges, edge_by_pair) = build_topology_maps(poly);
    let (planar_faces, seg_edges) =
        build_planar_faces(poly, radius, tol, &builder, &corner_vertices)?;
    let (cyl_faces, arc_edges) =
        build_cylindrical_faces(poly, radius, tol, &builder, &corner_vertices, &seg_edges)?;
    let Some(sphere_faces) =
        build_spherical_faces(poly, radius, &half_edges, &edge_by_pair, &arc_edges)?
    else {
        return Ok(None);
    };
    assemble_and_validate_solid(&builder, &planar_faces, &cyl_faces, &sphere_faces)
}

/// Creates one shared B-Rep vertex at `v + R * n_f` for each incident `(v_idx, face_idx)` pair.
fn build_corner_vertices(
    poly: &ShrunkPolyhedron,
    radius: f64,
    tol: f64,
    builder: &BRepBuilder,
) -> Result<BTreeMap<(usize, usize), Vertex>, Failure> {
    let mut map = BTreeMap::new();
    for (fi, f) in poly.faces.iter().enumerate() {
        for &vi in &f.vertices {
            let pos = add(poly.vertices[vi], scale(f.normal, radius));
            let mut v = Vertex::default();
            builder.make_vertex_at(&mut v, to_point3(pos), tol)?;
            map.insert((vi, fi), v);
        }
    }
    Ok(map)
}

type PairIndexMap = BTreeMap<(usize, usize), usize>;
type SegEdgeMap = BTreeMap<(usize, usize, usize), Edge>;
type ArcEdgeMap = BTreeMap<(usize, usize), ArcEdgeInfo>;

/// Indexes directed half-edges `(a, b) -> face_idx` and undirected pairs `(a, b) -> edge_idx`.
fn build_topology_maps(poly: &ShrunkPolyhedron) -> (PairIndexMap, PairIndexMap) {
    let mut half_edges = BTreeMap::new();
    for (fi, f) in poly.faces.iter().enumerate() {
        let m = f.vertices.len();
        for k in 0..m {
            half_edges.insert((f.vertices[k], f.vertices[(k + 1) % m]), fi);
        }
    }
    let mut edge_by_pair = BTreeMap::new();
    for (ei, e) in poly.edges.iter().enumerate() {
        edge_by_pair.insert((e.v_start, e.v_end), ei);
        edge_by_pair.insert((e.v_end, e.v_start), ei);
    }
    (half_edges, edge_by_pair)
}

/// Builds every outward-shifted planar face and its straight boundary edges, returning
/// both the faces and a map `(face_idx, v_start, v_end) -> Edge`.
fn build_planar_faces(
    poly: &ShrunkPolyhedron,
    radius: f64,
    tol: f64,
    builder: &BRepBuilder,
    corner_vertices: &BTreeMap<(usize, usize), Vertex>,
) -> Result<(Vec<Face>, SegEdgeMap), Failure> {
    let mut faces = Vec::with_capacity(poly.faces.len());
    let mut seg_edges = BTreeMap::new();
    for (fi, f) in poly.faces.iter().enumerate() {
        let ax3 = plane_frame_for_face(poly, f, radius)?;
        let plane_surf: Handle<dyn GeomSurface> = Handle::new(GeomPlane::new(ax3)).into_upcast();
        let mut face = Face::default();
        builder.make_face_on_surface(&mut face, &plane_surf, tol)?;
        let mut wire = Wire::default();
        builder.make_wire(&mut wire);

        let x_vec = *ax3.x_direction().coordinates();
        let y_vec = *ax3.y_direction().coordinates();
        let m = f.vertices.len();
        for k in 0..m {
            let va = f.vertices[k];
            let vb = f.vertices[(k + 1) % m];
            let pa = add(poly.vertices[va], scale(f.normal, radius));
            let pb = add(poly.vertices[vb], scale(f.normal, radius));
            let edge_vec = sub(pb, pa);
            let length = norm(edge_vec);
            let dir3 = to_dir3(edge_vec)?;
            let unit_dir = *dir3.coordinates();

            let line3d: Handle<dyn GeomCurve> =
                Handle::new(GeomLine::from_point(to_point3(pa), dir3)).into_upcast();
            let mut edge = Edge::default();
            builder.make_edge_with_curve(&mut edge, &line3d, tol)?;
            let v_a = corner_vertices.get(&(va, fi)).ok_or_else(|| {
                Failure::with_message("ChFi3d_ConvexRound", "missing start corner vertex")
            })?;
            let v_b = corner_vertices.get(&(vb, fi)).ok_or_else(|| {
                Failure::with_message("ChFi3d_ConvexRound", "missing end corner vertex")
            })?;
            builder.add(&mut edge, &v_a.oriented(Orientation::Forward))?;
            builder.add(&mut edge, &v_b.oriented(Orientation::Reversed))?;
            builder.range(&edge, 0.0, length, true)?;

            let (u0, v0) = elslib::plane_parameters(ax3, to_point3(pa));
            let dir2 = Direction2::new(dot(unit_dir, x_vec), dot(unit_dir, y_vec))?;
            let pcurve: Handle<dyn Geom2dCurve> =
                Handle::new(Geom2dLine::from_point(Point2::new(u0, v0), dir2)).into_upcast();
            builder.update_edge_pcurve_on_face(&edge, &pcurve, &face, tol)?;
            builder.range_on_face(&edge, &face, 0.0, length)?;

            builder.add(&mut wire, &edge.oriented(Orientation::Forward))?;
            seg_edges.insert((fi, va, vb), edge);
        }
        wire.set_closed(true)?;
        builder.add(&mut face, &wire)?;
        faces.push(face);
    }
    Ok((faces, seg_edges))
}

fn plane_frame_for_face(
    poly: &ShrunkPolyhedron,
    f: &ShrunkFace,
    radius: f64,
) -> Result<Axis3, Failure> {
    let p0 = add(poly.vertices[f.vertices[0]], scale(f.normal, radius));
    let p1 = add(poly.vertices[f.vertices[1]], scale(f.normal, radius));
    let x_dir = to_dir3(sub(p1, p0))?;
    Axis3::new(to_point3(p0), to_dir3(f.normal)?, x_dir)
}

/// Builds every cylindrical fillet face and its two shared circular end-arc edges.
fn build_cylindrical_faces(
    poly: &ShrunkPolyhedron,
    radius: f64,
    tol: f64,
    builder: &BRepBuilder,
    corner_vertices: &BTreeMap<(usize, usize), Vertex>,
    seg_edges: &SegEdgeMap,
) -> Result<(Vec<Face>, ArcEdgeMap), Failure> {
    let mut faces = Vec::with_capacity(poly.edges.len());
    let mut arc_edges = BTreeMap::new();
    for (ei, &e) in poly.edges.iter().enumerate() {
        let (face, bot_arc, top_arc) =
            build_single_cylinder(poly, e, radius, tol, builder, corner_vertices, seg_edges)?;
        arc_edges.insert((ei, e.v_start), bot_arc);
        arc_edges.insert((ei, e.v_end), top_arc);
        faces.push(face);
    }
    Ok((faces, arc_edges))
}

#[allow(clippy::too_many_arguments)]
fn build_single_cylinder(
    poly: &ShrunkPolyhedron,
    e: ShrunkEdge,
    radius: f64,
    tol: f64,
    builder: &BRepBuilder,
    corner_vertices: &BTreeMap<(usize, usize), Vertex>,
    seg_edges: &BTreeMap<(usize, usize, usize), Edge>,
) -> Result<(Face, ArcEdgeInfo, ArcEdgeInfo), Failure> {
    let va_pos = poly.vertices[e.v_start];
    let vb_pos = poly.vertices[e.v_end];
    let axis_vec = sub(vb_pos, va_pos);
    let length = norm(axis_vec);
    let u_e = normalize(axis_vec).ok_or_else(|| {
        Failure::with_message("ChFi3d_ConvexRound", "degenerate shrunk edge length")
    })?;
    let n_l = poly.faces[e.face_left].normal;
    let n_r = poly.faces[e.face_right].normal;
    let y_c = normalize(cross(u_e, n_l)).ok_or_else(|| {
        Failure::with_message("ChFi3d_ConvexRound", "degenerate cylinder local frame")
    })?;
    let theta = martensite_cmath::atan2(dot(n_r, y_c), dot(n_r, n_l));

    let cyl_ax3 = Axis3::new(to_point3(va_pos), to_dir3(u_e)?, to_dir3(n_l)?)?;
    let cyl_surf: Handle<dyn GeomSurface> =
        Handle::new(GeomCylindricalSurface::new(cyl_ax3, radius)?).into_upcast();
    let mut face = Face::default();
    builder.make_face_on_surface(&mut face, &cyl_surf, tol)?;

    let v_sl = corner_vertices
        .get(&(e.v_start, e.face_left))
        .ok_or_else(|| {
            Failure::with_message("ChFi3d_ConvexRound", "missing start-left corner vertex")
        })?;
    let v_sr = corner_vertices
        .get(&(e.v_start, e.face_right))
        .ok_or_else(|| {
            Failure::with_message("ChFi3d_ConvexRound", "missing start-right corner vertex")
        })?;
    let v_el = corner_vertices
        .get(&(e.v_end, e.face_left))
        .ok_or_else(|| {
            Failure::with_message("ChFi3d_ConvexRound", "missing end-left corner vertex")
        })?;
    let v_er = corner_vertices
        .get(&(e.v_end, e.face_right))
        .ok_or_else(|| {
            Failure::with_message("ChFi3d_ConvexRound", "missing end-right corner vertex")
        })?;
    let bot_arc = make_arc_edge(
        va_pos,
        (u_e, n_l, y_c),
        (radius, theta, tol),
        (v_sl, v_sr),
        builder,
    )?;
    let top_arc = make_arc_edge(
        vb_pos,
        (u_e, n_l, y_c),
        (radius, theta, tol),
        (v_el, v_er),
        builder,
    )?;
    let left_seg = seg_edges
        .get(&(e.face_left, e.v_start, e.v_end))
        .ok_or_else(|| Failure::with_message("ChFi3d_ConvexRound", "missing left axial edge"))?;
    let right_seg = seg_edges
        .get(&(e.face_right, e.v_end, e.v_start))
        .ok_or_else(|| Failure::with_message("ChFi3d_ConvexRound", "missing right axial edge"))?;

    // Attach exact 2D lines in cylinder (u, v) = [0, theta] x [0, length].
    attach_line_pcurve(
        &bot_arc.edge,
        &face,
        (Point2::new(0.0, 0.0), Direction2::X, theta),
        tol,
        builder,
    )?;
    attach_line_pcurve(
        right_seg,
        &face,
        (Point2::new(theta, length), Direction2::NEG_Y, length),
        tol,
        builder,
    )?;
    attach_line_pcurve(
        &top_arc.edge,
        &face,
        (Point2::new(0.0, length), Direction2::X, theta),
        tol,
        builder,
    )?;
    attach_line_pcurve(
        left_seg,
        &face,
        (Point2::new(0.0, 0.0), Direction2::Y, length),
        tol,
        builder,
    )?;

    // CCW loop around [0, theta] x [0, length]: bottom (F), right (R), top (R), left (R).
    let mut wire = Wire::default();
    builder.make_wire(&mut wire);
    builder.add(&mut wire, &bot_arc.edge.oriented(Orientation::Forward))?;
    builder.add(&mut wire, &right_seg.oriented(Orientation::Reversed))?;
    builder.add(&mut wire, &top_arc.edge.oriented(Orientation::Reversed))?;
    builder.add(&mut wire, &left_seg.oriented(Orientation::Reversed))?;
    wire.set_closed(true)?;
    builder.add(&mut face, &wire)?;
    Ok((face, bot_arc, top_arc))
}

fn make_arc_edge(
    center: Vec3,
    (u_e, n_l, y_c): (Vec3, Vec3, Vec3),
    (radius, theta, tol): (f64, f64, f64),
    (v_start, v_end): (&Vertex, &Vertex),
    builder: &BRepBuilder,
) -> Result<ArcEdgeInfo, Failure> {
    let ax2 = Axis2::with_x_direction(to_point3(center), to_dir3(u_e)?, to_dir3(n_l)?)?;
    let circ3d: Handle<dyn GeomCurve> = Handle::new(GeomCircle::new(ax2, radius)?).into_upcast();
    let mut edge = Edge::default();
    builder.make_edge_with_curve(&mut edge, &circ3d, tol)?;
    builder.add(&mut edge, &v_start.oriented(Orientation::Forward))?;
    builder.add(&mut edge, &v_end.oriented(Orientation::Reversed))?;
    builder.range(&edge, 0.0, theta, true)?;
    Ok(ArcEdgeInfo {
        edge,
        x_axis: n_l,
        y_axis: y_c,
        angle: theta,
    })
}

fn attach_line_pcurve(
    edge: &Edge,
    face: &Face,
    (origin, dir, last): (Point2, Direction2, f64),
    tol: f64,
    builder: &BRepBuilder,
) -> Result<(), Failure> {
    let pcurve: Handle<dyn Geom2dCurve> =
        Handle::new(Geom2dLine::from_point(origin, dir)).into_upcast();
    builder.update_edge_pcurve_on_face(edge, &pcurve, face, tol)?;
    builder.range_on_face(edge, face, 0.0, last)
}

/// Builds every spherical corner face (one per vertex of `poly`).
fn build_spherical_faces(
    poly: &ShrunkPolyhedron,
    radius: f64,
    half_edges: &BTreeMap<(usize, usize), usize>,
    edge_by_pair: &BTreeMap<(usize, usize), usize>,
    arc_edges: &BTreeMap<(usize, usize), ArcEdgeInfo>,
) -> Result<Option<Vec<Face>>, Failure> {
    let mut faces = Vec::with_capacity(poly.vertices.len());
    for v_idx in 0..poly.vertices.len() {
        let Some(face) =
            build_sphere_face(poly, v_idx, radius, half_edges, edge_by_pair, arc_edges)?
        else {
            return Ok(None);
        };
        faces.push(face);
    }
    Ok(Some(faces))
}

/// Assembles all faces into a closed solid, harmonizes pcurves/tolerances/regularity,
/// and validates with `BRepCheckAnalyzer`.
fn assemble_and_validate_solid(
    builder: &BRepBuilder,
    planar: &[Face],
    cylindrical: &[Face],
    spherical: &[Face],
) -> Result<Option<Shape>, Failure> {
    let mut shell = Shell::default();
    builder.make_shell(&mut shell);
    for face in planar.iter().chain(cylindrical).chain(spherical) {
        builder.add(&mut shell, face)?;
    }
    shell.set_closed(true)?;
    let mut solid = Solid::default();
    builder.make_solid(&mut solid);
    builder.add(&mut solid, &shell)?;

    brep_lib::orient_closed_solid(&mut solid)?;
    brep_lib::same_parameter_shape(solid.as_ref(), precision::confusion(), true)?;
    brep_lib::update_tolerances(solid.as_ref(), false)?;
    brep_lib::encode_regularity(solid.as_ref(), brep_lib::ENCODE_REGULARITY_TOL_ANG)?;

    let valid = BRepCheckAnalyzer::new(solid.as_ref(), true, false, false)?.is_valid()?;
    if !valid {
        return Ok(None);
    }
    Ok(Some(solid.into()))
}
