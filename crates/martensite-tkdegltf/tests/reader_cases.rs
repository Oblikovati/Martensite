//! Files written by hand: modes, transforms and refusals.
use crate::support::*;
use martensite_tkdegltf::rw_gltf::RwGltfCafReader;
use martensite_tkrwmesh::rw_mesh::RwMeshCafReader as _;
use std::io::Cursor;

/// The base64 text of the buffer of a unit tetrahedron of volume 1/6: four positions, then the
/// twelve indices of its four outward triangles as unsigned bytes.
fn tetrahedron_buffer() -> Vec<u8> {
    let mut bytes = Vec::new();
    for value in [
        0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0,
    ] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&[0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3]);
    bytes
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    bytes
        .chunks(3)
        .flat_map(|chunk| {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
            (0..4).map(move |k| {
                if k <= chunk.len() {
                    LETTERS[(n >> (18 - 6 * k) & 63) as usize] as char
                } else {
                    '='
                }
            })
        })
        .collect()
}

/// A text file with a tetrahedron mesh and the given nodes and scenes.
fn tetrahedron_file(nodes: &str, rest: &str) -> String {
    let uri = format!(
        "data:application/octet-stream;base64,{}",
        base64(&tetrahedron_buffer())
    );
    format!(
        r#"{{"asset":{{"version":"2.0"}},{rest}"nodes":[{nodes}],
        "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1}}]}}],
        "accessors":[{{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3"}},
                     {{"bufferView":1,"componentType":5121,"count":12,"type":"SCALAR"}}],
        "bufferViews":[{{"buffer":0,"byteLength":48}},{{"buffer":0,"byteOffset":48,"byteLength":12}}],
        "buffers":[{{"byteLength":60,"uri":"{uri}"}}]}}"#
    )
}

fn read_text(text: &str) -> martensite_tkbrep::topods::Shape {
    read_with(&mut RwGltfCafReader::new(), text.as_bytes())
}

#[test]
fn a_tetrahedron_has_its_exact_volume() {
    let read = read_text(&tetrahedron_file(r#"{"mesh":0}"#, ""));
    assert_near(volume_of(&read), 1.0 / 6.0, 1e-15);
    assert!(is_closed(&read));
}

/// A scale of 2 in X and a mirror in Y are baked into the nodes; the volume stays positive.
#[test]
fn scales_and_mirrors_keep_the_mesh_closed_and_the_volume_positive() {
    let read = read_text(&tetrahedron_file(r#"{"mesh":0,"scale":[2,-1,1]}"#, ""));
    assert_near(volume_of(&read), 2.0 / 6.0, 1e-15);
    assert!(is_closed(&read));
}

/// Children compose their transforms with their parents; without scenes, roots are the nodes
/// that no node has as a child.
#[test]
fn children_are_placed_in_their_parents() {
    let nodes = r#"{"children":[1],"translation":[10,0,0]},{"mesh":0,"translation":[0,5,0]}"#;
    let found = bounds(&read_text(&tetrahedron_file(nodes, "")));
    assert_eq!(found, [[10.0, 5.0, 0.0], [11.0, 6.0, 1.0]]);
    let scene = r#""scene":0,"scenes":[{"nodes":[1]}],"#;
    let found = bounds(&read_text(&tetrahedron_file(nodes, scene)));
    assert_eq!(found, [[0.0, 5.0, 0.0], [1.0, 6.0, 1.0]]);
}

#[test]
fn broken_files_are_refused_with_a_reason() {
    let cases = [
        tetrahedron_file(
            r#"{"mesh":0,"children":[0]}"#,
            r#""scenes":[{"nodes":[0]}],"#,
        ),
        tetrahedron_file(r#"{"mesh":3}"#, ""),
        tetrahedron_file(
            r#"{"mesh":0}"#,
            r#""extensionsRequired":["KHR_draco_mesh_compression"],"#,
        ),
        tetrahedron_file(r#"{"mesh":0}"#, "").replace("\"count\":12", "\"count\":13"),
        tetrahedron_file(r#"{"mesh":0}"#, "").replace("\"version\":\"2.0\"", "\"version\":\"1.0\""),
        "{".to_string(),
        String::new(),
    ];
    for text in cases {
        let mut reader = RwGltfCafReader::new();
        let mut stream = Cursor::new(text.clone().into_bytes());
        let result = reader.perform_stream(&mut stream, &progress(), &"memory".into());
        assert!(result.is_err(), "{text}");
    }
}
