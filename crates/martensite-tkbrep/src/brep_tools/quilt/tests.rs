//! Invariant and edge-visit complexity tests for `Quilt::shells` (#723).
use super::Quilt;
use crate::brep::BRepBuilder;
use crate::topods::{self, Edge, Face, Shape, ShapeIterator, Vertex, Wire};
use martensite_cmath::{cos, sin};
use martensite_tkernel::standard::Handle;
use martensite_tkg3d::geom::{GeomLine, GeomPlane, GeomSurface};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkmath::gp::{Direction3, Plane3, Point3, Vector3};
use std::collections::HashMap;

struct MeshBuilder {
    builder: BRepBuilder,
    vertices: Vec<Vertex>,
    edges: HashMap<(usize, usize), Edge>,
}

impl MeshBuilder {
    fn new(points: &[Point3]) -> Self {
        let builder = BRepBuilder::default();
        let vertices = points
            .iter()
            .map(|&point| {
                let mut vertex = Vertex::default();
                builder.make_vertex_at(&mut vertex, point, 1.0e-7).unwrap();
                vertex
            })
            .collect();
        Self {
            builder,
            vertices,
            edges: HashMap::new(),
        }
    }

    fn oriented_edge(&mut self, from: usize, to: usize) -> Shape {
        let (min_idx, max_idx) = if from < to { (from, to) } else { (to, from) };
        let edge = self
            .edges
            .entry((min_idx, max_idx))
            .or_insert_with(|| {
                make_line_edge(
                    &self.builder,
                    &self.vertices[min_idx],
                    &self.vertices[max_idx],
                )
            })
            .clone();
        if from < to {
            edge.oriented(Orientation::Forward)
        } else {
            edge.oriented(Orientation::Reversed)
        }
    }

    fn triangle(&mut self, a: usize, b: usize, c: usize) -> Face {
        let e0 = self.oriented_edge(a, b);
        let e1 = self.oriented_edge(b, c);
        let e2 = self.oriented_edge(c, a);
        let mut wire = Wire::default();
        self.builder.make_wire(&mut wire);
        for edge in [&e0, &e1, &e2] {
            self.builder.add(&mut wire, edge).unwrap();
        }
        let p0 = point_of_index(a);
        let normal = Direction3::new(0.0, 0.0, 1.0).unwrap();
        let surface: Handle<dyn GeomSurface> =
            Handle::new(GeomPlane::from_pln(Plane3::new(p0, normal).unwrap())).into_upcast();
        let mut face = Face::default();
        self.builder
            .make_face_on_surface(&mut face, &surface, 1.0e-7)
            .unwrap();
        self.builder.add(&mut face, &wire).unwrap();
        face
    }
}

fn point_of_index(index: usize) -> Point3 {
    Point3::new(index as f64, 0.0, 0.0)
}

fn make_line_edge(builder: &BRepBuilder, v0: &Vertex, v1: &Vertex) -> Edge {
    let p0 = crate::brep::BRepTool::pnt(v0).unwrap();
    let p1 = crate::brep::BRepTool::pnt(v1).unwrap();
    let delta = Vector3::between(p0, p1);
    let length = delta.magnitude();
    let dir = Direction3::from_vector(delta).unwrap();
    let curve = Handle::new(GeomLine::from_point(p0, dir)).into_upcast();
    let mut edge = Edge::default();
    builder
        .make_edge_with_curve(&mut edge, &curve, 1.0e-7)
        .unwrap();
    builder
        .add(&mut edge, &v0.oriented(Orientation::Forward))
        .unwrap();
    builder
        .add(&mut edge, &v1.oriented(Orientation::Reversed))
        .unwrap();
    builder.range(&edge, 0.0, length, false).unwrap();
    edge
}

fn height_field_grid(n: usize, upper_right_first: bool) -> Vec<Shape> {
    let stride = n + 1;
    let mut points = Vec::with_capacity(stride * stride);
    for i in 0..=n {
        for j in 0..=n {
            let z = sin(i as f64 * 0.7) + cos(j as f64 * 0.5);
            points.push(Point3::new(i as f64, j as f64, z));
        }
    }
    let mut mesh = MeshBuilder::new(&points);
    let mut faces = Vec::with_capacity(2 * n * n);
    for i in 0..n {
        for j in 0..n {
            let p00 = i * stride + j;
            let p10 = (i + 1) * stride + j;
            let p11 = (i + 1) * stride + (j + 1);
            let p01 = i * stride + (j + 1);
            if upper_right_first {
                faces.push(mesh.triangle(p10, p11, p01).into_shape());
                faces.push(mesh.triangle(p00, p10, p01).into_shape());
            } else {
                faces.push(mesh.triangle(p00, p10, p11).into_shape());
                faces.push(mesh.triangle(p00, p11, p01).into_shape());
            }
        }
    }
    faces
}

fn children(shape: &Shape) -> Vec<Shape> {
    ShapeIterator::new(shape, true, true).collect()
}

#[test]
fn closed_tetrahedron_and_reversed_face_orientations_are_preserved() {
    let points = [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(1.0, 0.0, 0.0),
        Point3::new(0.0, 1.0, 0.0),
        Point3::new(0.0, 0.0, 1.0),
    ];
    let mut mesh = MeshBuilder::new(&points);
    let f0 = mesh.triangle(0, 2, 1).into_shape();
    let f1 = mesh.triangle(0, 1, 3).into_shape();
    // Add f2 and f3 with wrong orientation (and reversed input wrapper on f3) so Quilt flips f2.
    let f2 = mesh.triangle(1, 3, 2).into_shape();
    let f3 = mesh.triangle(0, 2, 3).reversed();
    let mut quilt = Quilt::new();
    for face in [&f0, &f1, &f2, &f3] {
        quilt.add(face).unwrap();
    }
    let compound = quilt.shells().unwrap();
    let shells = children(&compound);
    assert_eq!(shells.len(), 1);
    let shell = topods::shell(&shells[0]).unwrap();
    assert!(shell.closed().unwrap());
    assert!(shell.orientable().unwrap());
    assert!(!shell.free().unwrap());
    let shell_faces = children(&shells[0]);
    assert_eq!(shell_faces.len(), 4);
    assert_eq!(shell_faces[0].orientation(), Orientation::Forward);
    assert_eq!(shell_faces[1].orientation(), Orientation::Forward);
    assert_eq!(shell_faces[2].orientation(), Orientation::Reversed);
    assert_eq!(shell_faces[3].orientation(), Orientation::Reversed);
}

#[test]
fn moebius_and_nonmanifold_and_other_shapes_keep_exact_contracts() {
    let points = [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(1.0, 0.0, 0.0),
        Point3::new(0.0, 1.0, 0.0),
        Point3::new(1.0, 1.0, 0.0),
        Point3::new(0.0, 0.0, 1.0),
        Point3::new(0.0, 0.0, -1.0),
        Point3::new(5.0, 5.0, 5.0),
    ];
    let mut mesh = MeshBuilder::new(&points);
    // Four triangles sharing spine edge (0, 1) split into two manifold open shells.
    let wings = [
        mesh.triangle(0, 1, 2).into_shape(),
        mesh.triangle(1, 0, 3).into_shape(),
        mesh.triangle(0, 1, 4).into_shape(),
        mesh.triangle(1, 0, 5).into_shape(),
    ];
    let free_vertex = mesh.vertices[6].clone().into_shape();
    let mut quilt = Quilt::new();
    for wing in &wings {
        quilt.add(wing).unwrap();
    }
    quilt.add(&free_vertex).unwrap();
    let items = children(&quilt.shells().unwrap());
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].shape_type().unwrap(), ShapeEnum::Shell);
    assert_eq!(items[1].shape_type().unwrap(), ShapeEnum::Shell);
    assert_eq!(items[2].shape_type().unwrap(), ShapeEnum::Vertex);
    assert!(!items[0].closed().unwrap() && items[0].orientable().unwrap());
    assert!(!items[1].closed().unwrap() && items[1].orientable().unwrap());

    // Moebius-like conflict: two faces joined along two shared edges with opposite relative sense.
    let mut moebius = Quilt::new();
    let e_a = mesh.oriented_edge(0, 1);
    let e_b = mesh.oriented_edge(1, 2);
    let e_c = mesh.oriented_edge(2, 0);
    let mut w1 = Wire::default();
    let mut w2 = Wire::default();
    mesh.builder.make_wire(&mut w1);
    mesh.builder.make_wire(&mut w2);
    for e in [&e_a, &e_b, &e_c] {
        mesh.builder.add(&mut w1, e).unwrap();
    }
    for e in [&e_a.reversed(), &e_b, &e_c.reversed()] {
        mesh.builder.add(&mut w2, e).unwrap();
    }
    let plane: Handle<dyn GeomSurface> =
        Handle::new(GeomPlane::from_pln(Plane3::default())).into_upcast();
    let (mut mf1, mut mf2) = (Face::default(), Face::default());
    mesh.builder
        .make_face_on_surface(&mut mf1, &plane, 1.0e-7)
        .unwrap();
    mesh.builder
        .make_face_on_surface(&mut mf2, &plane, 1.0e-7)
        .unwrap();
    mesh.builder.add(&mut mf1, &w1).unwrap();
    mesh.builder.add(&mut mf2, &w2).unwrap();
    moebius.add(&mf1.into_shape()).unwrap();
    moebius.add(&mf2.into_shape()).unwrap();
    let m_shells = children(&moebius.shells().unwrap());
    assert_eq!(m_shells.len(), 1);
    assert!(!m_shells[0].orientable().unwrap());
    assert!(m_shells[0].closed().unwrap());
}

#[test]
fn fusing_larger_reversed_shell_into_smaller_preserves_reference_orientation_and_order() {
    let points = [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(1.0, 0.0, 0.0),
        Point3::new(0.0, 1.0, 0.0),
        Point3::new(2.0, 0.0, 0.0),
        Point3::new(2.0, 1.0, 0.0),
        Point3::new(3.0, 0.0, 0.0),
        Point3::new(3.0, 1.0, 0.0),
        Point3::new(10.0, 0.0, 0.0),
        Point3::new(11.0, 0.0, 0.0),
        Point3::new(10.0, 1.0, 0.0),
    ];
    let mut mesh = MeshBuilder::new(&points);
    // Small shell A (1 face, +Z normal).
    let a0 = mesh.triangle(0, 1, 2).into_shape();
    // Disjoint shell C (1 face) bound between A and B.
    let c0 = mesh.triangle(7, 8, 9).into_shape();
    // Larger shell B (3 connected faces, all -Z normal so B must flip when bridged to A).
    let b0 = mesh.triangle(3, 1, 4).into_shape();
    let b1 = mesh.triangle(3, 4, 5).into_shape();
    let b2 = mesh.triangle(5, 4, 6).into_shape();
    // Bridge (+Z normal) touches A's edge (2, 1) first and B's edge (1, 4) second.
    let bridge = mesh.triangle(2, 1, 4).into_shape();

    let mut quilt = Quilt::new();
    for face in [&a0, &c0, &b0, &b1, &b2, &bridge] {
        quilt.add(face).unwrap();
    }
    let shells = children(&quilt.shells().unwrap());
    assert_eq!(shells.len(), 2);
    let first_faces = children(&shells[0]);
    let second_faces = children(&shells[1]);
    assert_eq!(first_faces.len(), 5);
    assert_eq!(second_faces.len(), 1);
    assert!(second_faces[0].is_same(&c0));
    for (actual, expected) in first_faces.iter().zip([&a0, &bridge, &b0, &b1, &b2]) {
        assert!(actual.is_same(expected));
    }
    for face in &first_faces {
        if face.is_same(&a0) || face.is_same(&bridge) {
            assert_eq!(face.orientation(), Orientation::Forward);
        } else {
            assert_eq!(face.orientation(), Orientation::Reversed);
        }
    }
}

#[test]
fn row_major_and_adversarial_grids_visit_linear_edges() {
    for upper_right_first in [false, true] {
        let faces = height_field_grid(25, upper_right_first);
        let face_count = faces.len();
        let mut quilt = Quilt::new();
        for face in &faces {
            quilt.add(face).unwrap();
        }
        let (compound, visited_edges) = quilt.shells_counted().unwrap();
        let shells = children(&compound);
        assert_eq!(shells.len(), 1);
        assert!(!shells[0].closed().unwrap());
        assert!(shells[0].orientable().unwrap());
        assert_eq!(children(&shells[0]).len(), face_count);
        assert!(
            visited_edges <= 4 * face_count,
            "upper_right_first={upper_right_first}: visited {visited_edges} edges for {face_count} faces (expected <= {})",
            4 * face_count
        );
    }
}
