//! Allocation and zeroing budget test for `BRepMeshIncrementalMesh` on planar heightfields (#724).
use martensite_cmath::{cos, sin};
use martensite_tkbrep::brep::{BRepBuilder, BRepTool};
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Compound, Edge, Shape, Vertex};
use martensite_tkernel::standard::memory::allocation_byte_counters;
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkmath::{gp::Point3, poly::mesh_purpose};
use martensite_tkmesh::brep_mesh::{BRepMeshDiscretRoot, BRepMeshIncrementalMesh};
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakeShape,
    BRepBuilderAPIMakeVertex, BRepBuilderAPIMakeWire,
};
use std::collections::HashMap;

fn build_height_field(n: usize) -> Shape {
    let stride = n + 1;
    let mut vertices: Vec<Vertex> = Vec::with_capacity(stride * stride);
    for i in 0..=n {
        for j in 0..=n {
            let z = sin(i as f64 * 0.7) + cos(j as f64 * 0.5);
            let v = BRepBuilderAPIMakeVertex::new(Point3::new(i as f64, j as f64, z))
                .unwrap()
                .vertex()
                .unwrap();
            vertices.push(v);
        }
    }
    let mut edges: HashMap<(usize, usize), Edge> = HashMap::new();
    let mut oriented_edge = |a: usize, b: usize| -> Shape {
        let key = if a < b { (a, b) } else { (b, a) };
        let edge = edges
            .entry(key)
            .or_insert_with(|| {
                BRepBuilderAPIMakeEdge::from_vertices(&vertices[key.0], &vertices[key.1])
                    .unwrap()
                    .edge()
                    .unwrap()
            })
            .clone();
        if a < b {
            edge.oriented(Orientation::Forward)
        } else {
            edge.oriented(Orientation::Reversed)
        }
    };
    let builder = BRepBuilder::default();
    let mut compound = Compound::default();
    builder.make_compound(&mut compound);
    for i in 0..n {
        for j in 0..n {
            let (p00, p10) = (i * stride + j, (i + 1) * stride + j);
            let (p11, p01) = ((i + 1) * stride + (j + 1), i * stride + (j + 1));
            for [a, b, c] in [[p00, p10, p11], [p00, p11, p01]] {
                let mut wire = BRepBuilderAPIMakeWire::new();
                for (u, v) in [(a, b), (b, c), (c, a)] {
                    wire.add_edge(&topods::edge(&oriented_edge(u, v)).unwrap())
                        .unwrap();
                }
                let face = BRepBuilderAPIMakeFace::from_wire(&wire.wire().unwrap(), true)
                    .unwrap()
                    .shape()
                    .unwrap()
                    .clone();
                builder.add(&mut compound, &face).unwrap();
            }
        }
    }
    compound.into_shape()
}

#[derive(Debug, PartialEq)]
struct FaceTriangulationSnapshot {
    nodes: Vec<[u64; 3]>,
    uvs: Vec<[u64; 2]>,
    triangles: Vec<(i32, i32, i32)>,
}

fn snapshot_triangulations(shape: &Shape) -> Vec<FaceTriangulationSnapshot> {
    let mut snapshots = Vec::new();
    for face_shape in Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape).unwrap() {
        let face = topods::face(&face_shape).unwrap();
        let (tri, _loc) = BRepTool::triangulation(&face, mesh_purpose::NONE).unwrap();
        let poly = tri.get().expect("face should have triangulation");
        assert_eq!(poly.nb_nodes(), 3);
        assert_eq!(poly.nb_triangles(), 1);
        let nodes = (1..=poly.nb_nodes())
            .map(|idx| {
                let p = poly.node(idx).unwrap();
                [p.x().to_bits(), p.y().to_bits(), p.z().to_bits()]
            })
            .collect();
        let uvs = (1..=poly.nb_nodes())
            .map(|idx| {
                let uv = poly.uv_node(idx).unwrap();
                [uv.x().to_bits(), uv.y().to_bits()]
            })
            .collect();
        let triangles = (1..=poly.nb_triangles())
            .map(|idx| {
                let t = poly.triangle(idx).unwrap();
                t.get()
            })
            .collect();
        snapshots.push(FaceTriangulationSnapshot {
            nodes,
            uvs,
            triangles,
        });
    }
    snapshots
}

fn mesh_with_byte_budget(shape: &Shape, face_count: u64, parallel: bool) {
    let (alloc_before, clear_before) = allocation_byte_counters();
    let mesher = BRepMeshIncrementalMesh::with_shape(shape, 0.01, false, 0.5, parallel).unwrap();
    let (alloc_after, clear_after) = allocation_byte_counters();
    assert!(mesher.is_done());

    let allocated_per_face = alloc_after.saturating_sub(alloc_before) / face_count;
    let cleared_per_face = clear_after.saturating_sub(clear_before) / face_count;
    assert!(
        cleared_per_face <= 256,
        "parallel={parallel}: cleared {cleared_per_face} bytes/face (expected <= 256)"
    );
    assert!(
        allocated_per_face <= 4_096,
        "parallel={parallel}: allocated {allocated_per_face} bytes/face (expected <= 4096)"
    );
}

#[test]
fn small_planar_heightfield_avoids_block_zeroing_and_preserves_triangulations() {
    let n = 25_usize;
    let face_count = (2 * n * n) as u64;
    let serial_shape = build_height_field(n);
    let parallel_shape = build_height_field(n);

    mesh_with_byte_budget(&serial_shape, face_count, false);
    mesh_with_byte_budget(&parallel_shape, face_count, true);

    let serial_tris = snapshot_triangulations(&serial_shape);
    let parallel_tris = snapshot_triangulations(&parallel_shape);
    assert_eq!(serial_tris.len(), face_count as usize);
    assert_eq!(serial_tris, parallel_tris);
}
