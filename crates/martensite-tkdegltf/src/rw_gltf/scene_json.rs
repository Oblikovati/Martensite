//! The JSON of a scene and its binary buffer: positions and indices, each in its own buffer view.
use super::export_scene::{ExportBody, ExportMesh, ExportNode, ExportScene};
use super::gltf_json::{JsonObject, JsonValue, json_number};
use super::material_table::ExportMaterial;

const FLOAT: u32 = 5126;
const UNSIGNED_INT: u32 = 5125;
const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;

/// The JSON of a file and its buffer, which goes into a container or a `data:` URI.
pub(super) struct GltfPayload {
    pub(super) json: JsonObject,
    pub(super) buffer: Vec<u8>,
}

/// The buffer with its views and accessors. Each block holds 4-byte values, so each view starts
/// aligned, as the format asks.
#[derive(Default)]
struct BufferLayout {
    buffer: Vec<u8>,
    views: Vec<JsonValue>,
    accessors: Vec<JsonValue>,
}

/// An object of the members that have a value; `object_of([("a", Some(1.into()))])`.
fn object_of<const N: usize>(members: [(&str, Option<JsonValue>); N]) -> JsonValue {
    let members = members
        .into_iter()
        .filter_map(|(key, value)| Some((key.to_string(), value?)));
    JsonValue::Object(members.collect())
}

fn numbers<const N: usize>(values: [f32; N]) -> JsonValue {
    JsonValue::Array(
        values
            .iter()
            .map(|value| json_number(f64::from(*value)))
            .collect(),
    )
}

fn non_empty(text: &str) -> Option<JsonValue> {
    (!text.is_empty()).then(|| JsonValue::from(text))
}

/// The exact bounds of the stored floats, which the format requires for positions.
fn bounds(positions: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for position in positions {
        for axis in 0..3 {
            low[axis] = low[axis].min(position[axis]);
            high[axis] = high[axis].max(position[axis]);
        }
    }
    (low, high)
}

impl BufferLayout {
    fn add_view(&mut self, bytes: Vec<u8>, target: u32) -> usize {
        let view = object_of([
            ("buffer", Some(0.into())),
            ("byteOffset", Some(self.buffer.len().into())),
            ("byteLength", Some(bytes.len().into())),
            ("target", Some(target.into())),
        ]);
        self.buffer.extend(bytes);
        self.views.push(view);
        self.views.len() - 1
    }
    fn add_accessor(&mut self, accessor: JsonValue) -> usize {
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }
    fn add_positions(&mut self, positions: &[[f32; 3]]) -> usize {
        let bytes = positions
            .iter()
            .flatten()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        let view = self.add_view(bytes, ARRAY_BUFFER);
        let (low, high) = bounds(positions);
        self.add_accessor(object_of([
            ("bufferView", Some(view.into())),
            ("componentType", Some(FLOAT.into())),
            ("count", Some(positions.len().into())),
            ("type", Some("VEC3".into())),
            ("min", Some(numbers(low))),
            ("max", Some(numbers(high))),
        ]))
    }
    fn add_indices(&mut self, indices: &[u32]) -> usize {
        let bytes = indices
            .iter()
            .flat_map(|index| index.to_le_bytes())
            .collect();
        let view = self.add_view(bytes, ELEMENT_ARRAY_BUFFER);
        self.add_accessor(object_of([
            ("bufferView", Some(view.into())),
            ("componentType", Some(UNSIGNED_INT.into())),
            ("count", Some(indices.len().into())),
            ("type", Some("SCALAR".into())),
        ]))
    }
    /// The primitives of a body, which share its positions.
    fn body_primitives(&mut self, body: &ExportBody) -> Vec<JsonValue> {
        let positions = self.add_positions(&body.positions);
        let primitives = body.primitives.iter().map(|primitive| {
            let attributes = object_of([("POSITION", Some(positions.into()))]);
            object_of([
                ("attributes", Some(attributes)),
                ("indices", Some(self.add_indices(&primitive.indices).into())),
                ("material", primitive.material.map(JsonValue::from)),
            ])
        });
        primitives.collect()
    }
    fn mesh(&mut self, mesh: &ExportMesh) -> JsonValue {
        let primitives = mesh
            .bodies
            .iter()
            .flat_map(|body| self.body_primitives(body));
        object_of([
            ("name", non_empty(&mesh.name)),
            ("primitives", Some(JsonValue::Array(primitives.collect()))),
        ])
    }
}

/// A plain color is not a metal: the default metal factor of the format would be one.
fn material_json(material: &ExportMaterial) -> JsonValue {
    let pbr = object_of([
        ("baseColorFactor", Some(numbers(material.base_color))),
        ("metallicFactor", Some(json_number(0.0))),
        ("roughnessFactor", Some(json_number(1.0))),
    ]);
    let is_clear = material.base_color[3] < 1.0;
    object_of([
        ("name", non_empty(&material.name)),
        ("pbrMetallicRoughness", Some(pbr)),
        ("alphaMode", is_clear.then(|| "BLEND".into())),
    ])
}

fn node_json(node: &ExportNode) -> JsonValue {
    let indices = |list: &[usize]| JsonValue::Array(list.iter().map(|&i| i.into()).collect());
    let matrix = node
        .matrix
        .map(|matrix| matrix.iter().map(|v| json_number(*v)).collect());
    object_of([
        ("name", non_empty(&node.name)),
        ("mesh", node.mesh.map(JsonValue::from)),
        (
            "children",
            (!node.children.is_empty()).then(|| indices(&node.children)),
        ),
        ("matrix", matrix.map(JsonValue::Array)),
    ])
}

fn list_of<T>(items: &[T], each: impl Fn(&T) -> JsonValue) -> Option<JsonValue> {
    (!items.is_empty()).then(|| JsonValue::Array(items.iter().map(each).collect()))
}

/// The JSON and the buffer of a scene; the buffer has no `uri` yet;
/// `payload_of(&scene, asset)`.
pub(super) fn payload_of(scene: &ExportScene, asset: JsonValue) -> GltfPayload {
    let mut layout = BufferLayout::default();
    let meshes: Vec<JsonValue> = scene.meshes.iter().map(|mesh| layout.mesh(mesh)).collect();
    let roots = scene.roots.iter().map(|&root| root.into()).collect();
    let buffer = object_of([("byteLength", Some(layout.buffer.len().into()))]);
    let json = object_of([
        ("asset", Some(asset)),
        ("scene", Some(0.into())),
        (
            "scenes",
            Some(JsonValue::Array(vec![object_of([(
                "nodes",
                Some(JsonValue::Array(roots)),
            )])])),
        ),
        ("nodes", list_of(&scene.nodes, node_json)),
        ("meshes", Some(JsonValue::Array(meshes))),
        ("materials", list_of(&scene.materials, material_json)),
        ("accessors", Some(JsonValue::Array(layout.accessors))),
        ("bufferViews", Some(JsonValue::Array(layout.views))),
        ("buffers", Some(JsonValue::Array(vec![buffer]))),
    ]);
    let JsonValue::Object(json) = json else {
        return GltfPayload {
            json: JsonObject::new(),
            buffer: layout.buffer,
        };
    };
    GltfPayload {
        json,
        buffer: layout.buffer,
    }
}

#[cfg(test)]
mod tests {
    use super::{bounds, object_of};
    use crate::rw_gltf::gltf_json::JsonValue;

    #[test]
    fn bounds_are_those_of_the_stored_floats() {
        let (low, high) = bounds(&[[0.1, -2.0, 3.0], [-0.5, 4.0, 3.0]]);
        assert_eq!(low, [-0.5, -2.0, 3.0]);
        assert_eq!(high, [0.1, 4.0, 3.0]);
    }

    #[test]
    fn members_without_a_value_are_left_out() {
        let object = object_of([("a", Some(JsonValue::from(1))), ("b", None)]);
        assert_eq!(object.to_string(), r#"{"a":1}"#);
    }
}
