//! Exact analytic B-Rep expansion `Q ⊕ B_R` into planar, cylindrical, and spherical faces.
use super::convex_round_decline;
use super::geom::shift_point;
use super::history::build_history_result;
use super::sphere_face::{SphereTopology, build_sphere_face};
use super::types::{
    ArcEdgeInfo, ArcEdgeSpec, ConvexPolyhedronInput, ConvexPolyhedronResult, ConvexTolerances,
    CornerVertexKey, EdgeEndpointKey, FaceSegmentKey, GeneratedSurfaceRecord, ShrunkEdge,
    ShrunkFace, ShrunkPolyhedron,
};
use super::validate::assemble_and_validate_solid;
use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topods::{Edge, Face, Vertex, Wire};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::{Geom2dCurve, Geom2dLine};
use martensite_tkg3d::geom::{
    GeomCircle, GeomCurve, GeomCylindricalSurface, GeomLine, GeomPlane, GeomSurface,
};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkmath::elslib;
use martensite_tkmath::gp::{Axis2, Axis3, Direction2, Direction3, Point2, Vector3};
use std::collections::BTreeMap;

type PairIndexMap = BTreeMap<(usize, usize), usize>;
type CornerVertexMap = BTreeMap<CornerVertexKey, Vertex>;
type SegEdgeMap = BTreeMap<FaceSegmentKey, Edge>;
type ArcEdgeMap = BTreeMap<EdgeEndpointKey, ArcEdgeInfo>;

/// Shared construction context for expanding `Q = P ⊖ B_R` by radius `R`.
struct PolyExpandContext<'a> {
    poly: &'a ShrunkPolyhedron,
    radius: f64,
    tol: f64,
    tolerances: ConvexTolerances,
    builder: BRepBuilder,
}

/// Expands the verified shrunk convex polyhedron `poly` by `input.radius`, validates
/// topology, geometry, self-intersection, and entity tolerances in order, and returns a
/// `Compound` with full history metadata.
pub(crate) fn expand_polyhedron(
    input: &ConvexPolyhedronInput,
    poly: &ShrunkPolyhedron,
) -> Result<ConvexPolyhedronResult, Failure> {
    let ctx = PolyExpandContext {
        poly,
        radius: input.radius,
        tol: precision::confusion(),
        tolerances: input.tolerances,
        builder: BRepBuilder::default(),
    };
    let corners = build_corner_vertices(&ctx)?;
    let (half_edges, edge_by_pair) = build_topology_maps(poly);
    let (planar, seg_edges) = build_planar_faces(&ctx, &corners)?;
    let (mut cylindrical, arc_edges) = build_cylindrical_faces(&ctx, &corners, &seg_edges)?;
    let mut spherical = build_spherical_faces(&ctx, &half_edges, &edge_by_pair, &arc_edges)?;
    let compound = assemble_and_validate_solid(
        &ctx.builder,
        ctx.tol,
        ctx.tolerances,
        &planar,
        &mut cylindrical,
        &mut spherical,
    )?;
    Ok(build_history_result(
        input,
        poly,
        compound,
        &planar,
        cylindrical,
        spherical,
    ))
}

/// Creates one shared B-Rep vertex at `v + R * n_f` for each incident `(vertex, face)` pair.
fn build_corner_vertices(ctx: &PolyExpandContext<'_>) -> Result<CornerVertexMap, Failure> {
    let mut map = BTreeMap::new();
    for (fi, f) in ctx.poly.faces.iter().enumerate() {
        for &vi in &f.vertices {
            let pos = shift_point(ctx.poly.vertices[vi], f.normal, ctx.radius);
            let mut v = Vertex::default();
            ctx.builder.make_vertex_at(&mut v, pos, ctx.tol)?;
            map.insert(
                CornerVertexKey {
                    vertex: vi,
                    face: fi,
                },
                v,
            );
        }
    }
    Ok(map)
}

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

/// Builds every outward-shifted planar face and its straight boundary edges.
fn build_planar_faces(
    ctx: &PolyExpandContext<'_>,
    corners: &CornerVertexMap,
) -> Result<(Vec<(usize, Face)>, SegEdgeMap), Failure> {
    let mut faces = Vec::with_capacity(ctx.poly.faces.len());
    let mut seg_edges = BTreeMap::new();
    for (fi, f) in ctx.poly.faces.iter().enumerate() {
        let face = build_single_planar_face(ctx, fi, f, corners, &mut seg_edges)?;
        faces.push((f.plane_index, face));
    }
    Ok((faces, seg_edges))
}

fn build_single_planar_face(
    ctx: &PolyExpandContext<'_>,
    fi: usize,
    f: &ShrunkFace,
    corners: &CornerVertexMap,
    seg_edges: &mut SegEdgeMap,
) -> Result<Face, Failure> {
    let ax3 = plane_frame_for_face(ctx, f)?;
    let surf: Handle<dyn GeomSurface> = Handle::new(GeomPlane::new(ax3)).into_upcast();
    let mut face = Face::default();
    ctx.builder
        .make_face_on_surface(&mut face, &surf, ctx.tol)?;
    let wire = build_planar_wire(ctx, fi, f, ax3, corners, &face, seg_edges)?;
    ctx.builder.add(&mut face, &wire)?;
    Ok(face)
}

fn build_planar_wire(
    ctx: &PolyExpandContext<'_>,
    fi: usize,
    f: &ShrunkFace,
    ax3: Axis3,
    corners: &CornerVertexMap,
    face: &Face,
    seg_edges: &mut SegEdgeMap,
) -> Result<Wire, Failure> {
    let mut wire = Wire::default();
    ctx.builder.make_wire(&mut wire);
    let m = f.vertices.len();
    for k in 0..m {
        let (va, vb) = (f.vertices[k], f.vertices[(k + 1) % m]);
        let edge = build_planar_edge(ctx, fi, (va, vb), ax3, corners, face)?;
        ctx.builder
            .add(&mut wire, &edge.oriented(Orientation::Forward))?;
        seg_edges.insert(
            FaceSegmentKey {
                face: fi,
                v_start: va,
                v_end: vb,
            },
            edge,
        );
    }
    wire.set_closed(true)?;
    Ok(wire)
}

fn build_planar_edge(
    ctx: &PolyExpandContext<'_>,
    fi: usize,
    (va, vb): (usize, usize),
    ax3: Axis3,
    corners: &CornerVertexMap,
    face: &Face,
) -> Result<Edge, Failure> {
    let normal = ctx.poly.faces[fi].normal;
    let pa = shift_point(ctx.poly.vertices[va], normal, ctx.radius);
    let pb = shift_point(ctx.poly.vertices[vb], normal, ctx.radius);
    let vec = Vector3::between(pa, pb);
    let (length, dir3) = (vec.magnitude(), Direction3::from_vector(vec)?);
    let (v_a, v_b) = (
        corner_vertex(corners, va, fi)?,
        corner_vertex(corners, vb, fi)?,
    );
    let edge = make_line_edge(ctx, pa, dir3, length, (v_a, v_b))?;
    attach_planar_pcurve(ctx, &edge, face, ax3, (pa, dir3, length))?;
    Ok(edge)
}

fn make_line_edge(
    ctx: &PolyExpandContext<'_>,
    origin: martensite_tkmath::gp::Point3,
    dir: Direction3,
    length: f64,
    (v_a, v_b): (&Vertex, &Vertex),
) -> Result<Edge, Failure> {
    let line3d: Handle<dyn GeomCurve> =
        Handle::new(GeomLine::from_point(origin, dir)).into_upcast();
    let mut edge = Edge::default();
    ctx.builder
        .make_edge_with_curve(&mut edge, &line3d, ctx.tol)?;
    ctx.builder
        .add(&mut edge, &v_a.oriented(Orientation::Forward))?;
    ctx.builder
        .add(&mut edge, &v_b.oriented(Orientation::Reversed))?;
    ctx.builder.range(&edge, 0.0, length, true)?;
    Ok(edge)
}

fn attach_planar_pcurve(
    ctx: &PolyExpandContext<'_>,
    edge: &Edge,
    face: &Face,
    ax3: Axis3,
    (pa, dir3, length): (martensite_tkmath::gp::Point3, Direction3, f64),
) -> Result<(), Failure> {
    let (u0, v0) = elslib::plane_parameters(ax3, pa);
    let dir2 = Direction2::new(dir3.dot(ax3.x_direction()), dir3.dot(ax3.y_direction()))?;
    let pcurve: Handle<dyn Geom2dCurve> =
        Handle::new(Geom2dLine::from_point(Point2::new(u0, v0), dir2)).into_upcast();
    ctx.builder
        .update_edge_pcurve_on_face(edge, &pcurve, face, ctx.tol)?;
    ctx.builder.range_on_face(edge, face, 0.0, length)
}

fn plane_frame_for_face(ctx: &PolyExpandContext<'_>, f: &ShrunkFace) -> Result<Axis3, Failure> {
    let p0 = shift_point(ctx.poly.vertices[f.vertices[0]], f.normal, ctx.radius);
    let p1 = shift_point(ctx.poly.vertices[f.vertices[1]], f.normal, ctx.radius);
    let x_dir = Direction3::from_vector(Vector3::between(p0, p1))?;
    Axis3::new(p0, f.normal, x_dir)
}

/// Builds every cylindrical fillet face and its two shared circular end-arc edges.
fn build_cylindrical_faces(
    ctx: &PolyExpandContext<'_>,
    corners: &CornerVertexMap,
    seg_edges: &SegEdgeMap,
) -> Result<(Vec<GeneratedSurfaceRecord>, ArcEdgeMap), Failure> {
    let mut records = Vec::with_capacity(ctx.poly.edges.len());
    let mut arc_edges = BTreeMap::new();
    for (ei, &e) in ctx.poly.edges.iter().enumerate() {
        let (rec, bot_arc, top_arc) = build_single_cylinder(ctx, ei, e, corners, seg_edges)?;
        arc_edges.insert(
            EdgeEndpointKey {
                edge: ei,
                vertex: e.v_start,
            },
            bot_arc,
        );
        arc_edges.insert(
            EdgeEndpointKey {
                edge: ei,
                vertex: e.v_end,
            },
            top_arc,
        );
        records.push(rec);
    }
    Ok((records, arc_edges))
}

struct CylinderBasis {
    u_e: Direction3,
    n_l: Direction3,
    y_c: Direction3,
    theta: f64,
    length: f64,
}

fn cylinder_basis(
    ctx: &PolyExpandContext<'_>,
    ei: usize,
    e: ShrunkEdge,
) -> Result<CylinderBasis, Failure> {
    let (va_pos, vb_pos) = (ctx.poly.vertices[e.v_start], ctx.poly.vertices[e.v_end]);
    let axis_vec = Vector3::between(va_pos, vb_pos);
    let length = axis_vec.magnitude();
    let u_e = Direction3::from_vector(axis_vec).map_err(|_| {
        expand_error(&format!(
            "shrunk edge #{ei} has length {length}, expected length > 0"
        ))
    })?;
    let (n_l, n_r) = (
        ctx.poly.faces[e.face_left].normal,
        ctx.poly.faces[e.face_right].normal,
    );
    let y_c = u_e.crossed(n_l).map_err(|_| {
        expand_error(&format!(
            "shrunk edge #{ei} axis parallel to face #{} normal, expected orthogonal",
            e.face_left
        ))
    })?;
    let theta = martensite_cmath::atan2(n_r.dot(y_c), n_r.dot(n_l));
    Ok(CylinderBasis {
        u_e,
        n_l,
        y_c,
        theta,
        length,
    })
}

fn build_single_cylinder(
    ctx: &PolyExpandContext<'_>,
    ei: usize,
    e: ShrunkEdge,
    corners: &CornerVertexMap,
    seg_edges: &SegEdgeMap,
) -> Result<(GeneratedSurfaceRecord, ArcEdgeInfo, ArcEdgeInfo), Failure> {
    let basis = cylinder_basis(ctx, ei, e)?;
    let (va_pos, vb_pos) = (ctx.poly.vertices[e.v_start], ctx.poly.vertices[e.v_end]);
    let cyl_surf: Handle<dyn GeomSurface> = Handle::new(GeomCylindricalSurface::new(
        Axis3::new(va_pos, basis.u_e, basis.n_l)?,
        ctx.radius,
    )?)
    .into_upcast();
    let bot_arc = make_end_arc(
        ctx,
        &basis,
        va_pos,
        (e.v_start, e.face_left, e.face_right),
        corners,
    )?;
    let top_arc = make_end_arc(
        ctx,
        &basis,
        vb_pos,
        (e.v_end, e.face_left, e.face_right),
        corners,
    )?;
    let face = assemble_cylinder_face(
        ctx,
        e,
        &cyl_surf,
        (&bot_arc, &top_arc),
        (basis.theta, basis.length),
        seg_edges,
    )?;
    let rec = GeneratedSurfaceRecord {
        face,
        surface: cyl_surf,
        tolerance: ctx.tol,
    };
    Ok((rec, bot_arc, top_arc))
}

fn make_end_arc(
    ctx: &PolyExpandContext<'_>,
    b: &CylinderBasis,
    center: martensite_tkmath::gp::Point3,
    (vi, f_left, f_right): (usize, usize, usize),
    corners: &CornerVertexMap,
) -> Result<ArcEdgeInfo, Failure> {
    make_arc_edge(
        &ctx.builder,
        ArcEdgeSpec {
            center,
            axis: b.u_e,
            x_axis: b.n_l,
            y_axis: b.y_c,
            radius: ctx.radius,
            angle: b.theta,
            tol: ctx.tol,
            v_start: corner_vertex(corners, vi, f_left)?,
            v_end: corner_vertex(corners, vi, f_right)?,
        },
    )
}

fn assemble_cylinder_face(
    ctx: &PolyExpandContext<'_>,
    e: ShrunkEdge,
    cyl_surf: &Handle<dyn GeomSurface>,
    (bot_arc, top_arc): (&ArcEdgeInfo, &ArcEdgeInfo),
    (theta, length): (f64, f64),
    seg_edges: &SegEdgeMap,
) -> Result<Face, Failure> {
    let mut face = Face::default();
    ctx.builder
        .make_face_on_surface(&mut face, cyl_surf, ctx.tol)?;
    let left_seg = segment_edge(seg_edges, e.face_left, e.v_start, e.v_end)?;
    let right_seg = segment_edge(seg_edges, e.face_right, e.v_end, e.v_start)?;
    attach_cylinder_pcurves(
        ctx,
        &face,
        (&bot_arc.edge, right_seg, &top_arc.edge, left_seg),
        (theta, length),
    )?;
    let wire = build_cylinder_wire(ctx, (&bot_arc.edge, right_seg, &top_arc.edge, left_seg))?;
    ctx.builder.add(&mut face, &wire)?;
    Ok(face)
}

fn attach_cylinder_pcurves(
    ctx: &PolyExpandContext<'_>,
    face: &Face,
    (bot, right, top, left): (&Edge, &Edge, &Edge, &Edge),
    (theta, length): (f64, f64),
) -> Result<(), Failure> {
    attach_line_pcurve(
        ctx,
        bot,
        face,
        (Point2::new(0.0, 0.0), Direction2::X, theta),
    )?;
    attach_line_pcurve(
        ctx,
        right,
        face,
        (Point2::new(theta, length), Direction2::NEG_Y, length),
    )?;
    attach_line_pcurve(
        ctx,
        top,
        face,
        (Point2::new(0.0, length), Direction2::X, theta),
    )?;
    attach_line_pcurve(
        ctx,
        left,
        face,
        (Point2::new(0.0, 0.0), Direction2::Y, length),
    )
}

fn build_cylinder_wire(
    ctx: &PolyExpandContext<'_>,
    (bot, right, top, left): (&Edge, &Edge, &Edge, &Edge),
) -> Result<Wire, Failure> {
    let mut wire = Wire::default();
    ctx.builder.make_wire(&mut wire);
    ctx.builder
        .add(&mut wire, &bot.oriented(Orientation::Forward))?;
    ctx.builder
        .add(&mut wire, &right.oriented(Orientation::Reversed))?;
    ctx.builder
        .add(&mut wire, &top.oriented(Orientation::Reversed))?;
    ctx.builder
        .add(&mut wire, &left.oriented(Orientation::Reversed))?;
    wire.set_closed(true)?;
    Ok(wire)
}

fn make_arc_edge(builder: &BRepBuilder, spec: ArcEdgeSpec<'_>) -> Result<ArcEdgeInfo, Failure> {
    let ax2 = Axis2::with_x_direction(spec.center, spec.axis, spec.x_axis)?;
    let circ3d: Handle<dyn GeomCurve> =
        Handle::new(GeomCircle::new(ax2, spec.radius)?).into_upcast();
    let mut edge = Edge::default();
    builder.make_edge_with_curve(&mut edge, &circ3d, spec.tol)?;
    builder.add(&mut edge, &spec.v_start.oriented(Orientation::Forward))?;
    builder.add(&mut edge, &spec.v_end.oriented(Orientation::Reversed))?;
    builder.range(&edge, 0.0, spec.angle, true)?;
    Ok(ArcEdgeInfo {
        edge,
        x_axis: spec.x_axis,
        y_axis: spec.y_axis,
        angle: spec.angle,
    })
}

fn attach_line_pcurve(
    ctx: &PolyExpandContext<'_>,
    edge: &Edge,
    face: &Face,
    (origin, dir, last): (Point2, Direction2, f64),
) -> Result<(), Failure> {
    let pcurve: Handle<dyn Geom2dCurve> =
        Handle::new(Geom2dLine::from_point(origin, dir)).into_upcast();
    ctx.builder
        .update_edge_pcurve_on_face(edge, &pcurve, face, ctx.tol)?;
    ctx.builder.range_on_face(edge, face, 0.0, last)
}

/// Builds every spherical corner face (one per vertex of `Q`).
fn build_spherical_faces(
    ctx: &PolyExpandContext<'_>,
    half_edges: &PairIndexMap,
    edge_by_pair: &PairIndexMap,
    arc_edges: &ArcEdgeMap,
) -> Result<Vec<GeneratedSurfaceRecord>, Failure> {
    let topo = SphereTopology {
        half_edges,
        edge_by_pair,
        arc_edges,
        tol: ctx.tol,
        param_tol: ctx.tolerances.param_2d,
    };
    let mut faces = Vec::with_capacity(ctx.poly.vertices.len());
    for v_idx in 0..ctx.poly.vertices.len() {
        let rec = build_sphere_face(ctx.poly, v_idx, ctx.radius, &topo)?
            .ok_or_else(|| sphere_corner_decline(v_idx, ctx.radius))?;
        faces.push(rec);
    }
    Ok(faces)
}

fn sphere_corner_decline(v_idx: usize, radius: f64) -> Failure {
    convex_round_decline(&format!(
        "spherical corner construction failed at shrunk vertex #{v_idx} (radius = {radius}), expected valid hemisphere fan"
    ))
}

fn corner_vertex(
    corners: &CornerVertexMap,
    vertex: usize,
    face: usize,
) -> Result<&Vertex, Failure> {
    corners.get(&CornerVertexKey { vertex, face }).ok_or_else(|| {
        expand_error(&format!(
            "missing corner vertex for (vertex={vertex}, face={face}), expected incident vertex/face pair"
        ))
    })
}

fn segment_edge(
    seg_edges: &SegEdgeMap,
    face: usize,
    v_start: usize,
    v_end: usize,
) -> Result<&Edge, Failure> {
    seg_edges
        .get(&FaceSegmentKey { face, v_start, v_end })
        .ok_or_else(|| {
            expand_error(&format!(
                "missing planar edge for (face={face}, v_start={v_start}, v_end={v_end}), expected boundary half-edge"
            ))
        })
}

fn expand_error(detail: &str) -> Failure {
    Failure::with_message("ChFi3d_ConvexRound", detail)
}
