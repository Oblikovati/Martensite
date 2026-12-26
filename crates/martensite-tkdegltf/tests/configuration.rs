//! The settings of the node: defaults, load, save, copy, and the recognition of content.
use martensite_tkde::de::{DeConfigurationContext, DeConfigurationNode as _};
use martensite_tkdegltf::de_gltf::{DeGltfConfigurationNode, RwGltfInternalSection};
use martensite_tkrwmesh::rw_mesh::RwMeshCoordinateSystem;

fn context(text: &str) -> DeConfigurationContext {
    let result = DeConfigurationContext::new();
    assert!(result.load_str(&text.into()).unwrap());
    result
}

#[test]
fn the_node_describes_the_format() {
    let node = DeGltfConfigurationNode::new();
    assert!(node.is_import_supported() && node.is_export_supported() && node.is_stream_supported());
    assert_eq!(node.get_format().as_bytes(), b"GLTF");
    assert_eq!(node.get_vendor().as_bytes(), b"Martensite");
    let extensions = node.get_extensions();
    let extensions: Vec<_> = extensions.iter().map(|e| e.as_bytes()).collect();
    assert_eq!(extensions, [&b"gltf"[..], &b"glb"[..]]);
}

#[test]
fn saved_settings_load_again() {
    let node = DeGltfConfigurationNode::new();
    let changed = RwGltfInternalSection {
        system_cs: RwMeshCoordinateSystem::Y_UP,
        read_root_prefix: "root".into(),
        read_memory_limit_mib: 64,
        write_comment: "a comment".into(),
        write_author: "an author".into(),
    };
    *node.internal_parameters.write() = changed.clone();
    let text = String::from_utf8_lossy(node.save().as_bytes()).into_owned();
    let other = DeGltfConfigurationNode::new();
    assert_eq!(
        other.internal_parameters.snapshot(),
        RwGltfInternalSection::default()
    );
    assert!(other.load(&context(&text)));
    assert_eq!(other.internal_parameters.snapshot(), changed);
    assert!(other.load(&context("provider.OBJ.Martensite.write.author : x\n")));
    assert_eq!(other.internal_parameters.snapshot(), changed);
}

#[test]
fn a_copy_is_independent() {
    let node = DeGltfConfigurationNode::new();
    node.configuration_node_base().set_enabled(false);
    let copy = DeGltfConfigurationNode::copied_from(&node);
    node.internal_parameters.write().read_memory_limit_mib = 5;
    node.configuration_node_base().set_enabled(true);
    assert_eq!(
        copy.internal_parameters.snapshot().read_memory_limit_mib,
        -1
    );
    assert!(!copy.configuration_node_base().is_enabled());
}

#[test]
fn only_a_container_or_a_json_text_with_an_asset_is_recognized() {
    let node = DeGltfConfigurationNode::new();
    assert!(node.check_content(Some(b"glTF\x02\0\0\0")));
    assert!(node.check_content(Some(b"  {\"asset\":{\"version\":\"2.0\"}}")));
    assert!(!node.check_content(Some(b"{\"type\":\"FeatureCollection\"}")));
    assert!(!node.check_content(Some(b"solid box")));
    assert!(!node.check_content(Some(b"")) && !node.check_content(None));
}
