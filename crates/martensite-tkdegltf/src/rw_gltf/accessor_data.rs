//! The values of accessors: positions and indices, read from the buffers through buffer views.
use super::gltf_json::JsonValue;
use super::invalid_file;
use super::json_fields::{index_of, list_of, required_whole, text_of, whole_of};
use martensite_tkernel::standard::Failure;

const UNSIGNED_BYTE: u64 = 5121;
const UNSIGNED_SHORT: u64 = 5123;
const UNSIGNED_INT: u64 = 5125;
const FLOAT: u64 = 5126;

/// The accessors, buffer views and buffers of a file.
pub(super) struct AccessorSource<'g> {
    accessors: &'g [JsonValue],
    views: &'g [JsonValue],
    buffers: &'g [Vec<u8>],
}

/// Where the elements of an accessor are: the bytes of its view from its first element on.
struct ElementLayout<'b> {
    bytes: &'b [u8],
    stride: usize,
    count: usize,
    component_type: u64,
}

impl ElementLayout<'_> {
    fn element(&self, index: usize) -> &[u8] {
        &self.bytes[index * self.stride..]
    }
}

/// A number of bytes; a value that does not fit is refused as too large.
fn size_of(value: u64, what: &str) -> Result<usize, Failure> {
    usize::try_from(value)
        .map_err(|_| invalid_file(&format!("{what} is {value}; expected a size in memory")))
}

fn component_size(component_type: u64) -> usize {
    match component_type {
        UNSIGNED_BYTE => 1,
        UNSIGNED_SHORT => 2,
        _ => 4,
    }
}

impl<'g> AccessorSource<'g> {
    /// The source of a file and its buffers; `AccessorSource::new(&root, &buffers)?`.
    pub(super) fn new(root: &'g JsonValue, buffers: &'g [Vec<u8>]) -> Result<Self, Failure> {
        Ok(Self {
            accessors: list_of(root, "accessors")?,
            views: list_of(root, "bufferViews")?,
            buffers,
        })
    }
    /// The number of accessors; `source.count()`.
    pub(super) fn count(&self) -> usize {
        self.accessors.len()
    }
    /// The finite positions of a `VEC3` float accessor; `source.positions(0)?`.
    pub(super) fn positions(&self, index: usize) -> Result<Vec<[f64; 3]>, Failure> {
        let layout = self.layout(index, "VEC3", &[FLOAT])?;
        let mut positions = Vec::with_capacity(layout.count);
        for element in 0..layout.count {
            let bytes = layout.element(element);
            let value = |at: usize| {
                let word = [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];
                f64::from(f32::from_le_bytes(word))
            };
            let position = [value(0), value(4), value(8)];
            if !position.iter().all(|value| value.is_finite()) {
                return Err(invalid_file(&format!(
                    "position {element} of accessor {index} is {position:?}; expected finite numbers"
                )));
            }
            positions.push(position);
        }
        Ok(positions)
    }
    /// The values of a `SCALAR` accessor of unsigned integers; `source.indices(1)?`.
    pub(super) fn indices(&self, index: usize) -> Result<Vec<u32>, Failure> {
        let layout = self.layout(
            index,
            "SCALAR",
            &[UNSIGNED_BYTE, UNSIGNED_SHORT, UNSIGNED_INT],
        )?;
        let value = |bytes: &[u8]| match layout.component_type {
            UNSIGNED_BYTE => u32::from(bytes[0]),
            UNSIGNED_SHORT => u32::from(u16::from_le_bytes([bytes[0], bytes[1]])),
            _ => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        };
        Ok((0..layout.count)
            .map(|element| value(layout.element(element)))
            .collect())
    }
    fn accessor(&self, index: usize, kind: &str, types: &[u64]) -> Result<&'g JsonValue, Failure> {
        let accessor = self.accessors.get(index).ok_or_else(|| {
            invalid_file(&format!(
                "accessor {index} is missing; expected one of {}",
                self.count()
            ))
        })?;
        let (shape, component_type) = (
            text_of(accessor, "type"),
            whole_of(accessor, "componentType")?,
        );
        if shape != kind || !component_type.is_some_and(|kind| types.contains(&kind)) {
            return Err(invalid_file(&format!(
                "accessor {index} is {shape} of type {component_type:?}; expected {kind} of a type in {types:?}"
            )));
        }
        if accessor.get("sparse").is_some() || accessor.get("bufferView").is_none() {
            return Err(invalid_file(&format!(
                "accessor {index} is sparse or has no buffer view; expected values in a buffer view"
            )));
        }
        Ok(accessor)
    }
    fn layout(
        &self,
        index: usize,
        kind: &str,
        types: &[u64],
    ) -> Result<ElementLayout<'g>, Failure> {
        let accessor = self.accessor(index, kind, types)?;
        let component_type = required_whole(accessor, "componentType")?;
        let components = if kind == "VEC3" { 3 } else { 1 };
        let element_size = components * component_size(component_type);
        let view =
            self.view_bytes(index_of(accessor, "bufferView", self.views.len())?.unwrap_or(0))?;
        let stride = self.stride(accessor, element_size)?;
        let count = size_of(required_whole(accessor, "count")?, "a count")?;
        let start = size_of(whole_of(accessor, "byteOffset")?.unwrap_or(0), "an offset")?;
        let span = count
            .checked_sub(1)
            .and_then(|last| last.checked_mul(stride));
        let end = span.and_then(|span| span.checked_add(start)?.checked_add(element_size));
        if count == 0 || end.is_none_or(|end| end > view.len()) {
            return Err(invalid_file(&format!(
                "accessor {index} has {count} elements of {element_size} bytes from byte {start} with a stride of {stride}; expected at least one within the {} bytes of its view",
                view.len()
            )));
        }
        Ok(ElementLayout {
            bytes: &view[start..],
            stride,
            count,
            component_type,
        })
    }
    /// The stride of the view of an accessor, its element size when the view has none.
    fn stride(&self, accessor: &JsonValue, element_size: usize) -> Result<usize, Failure> {
        let view = index_of(accessor, "bufferView", self.views.len())?.unwrap_or(0);
        let stride = whole_of(&self.views[view], "byteStride")?;
        let stride = stride.map_or(Ok(element_size), |stride| size_of(stride, "a stride"))?;
        if stride < element_size {
            return Err(invalid_file(&format!(
                "buffer view {view} has a stride of {stride}; expected at least {element_size}"
            )));
        }
        Ok(stride)
    }
    fn view_bytes(&self, index: usize) -> Result<&'g [u8], Failure> {
        let view = &self.views[index];
        let buffer = index_of(view, "buffer", self.buffers.len())?;
        let buffer = buffer.map_or(&[][..], |buffer| &self.buffers[buffer][..]);
        let start = size_of(whole_of(view, "byteOffset")?.unwrap_or(0), "an offset")?;
        let length = size_of(required_whole(view, "byteLength")?, "a length")?;
        let end = start.checked_add(length).filter(|end| *end <= buffer.len());
        let end = end.ok_or_else(|| {
            invalid_file(&format!(
                "buffer view {index} has bytes {start} to {start}+{length}; expected them within the {} bytes of its buffer",
                buffer.len()
            ))
        })?;
        Ok(&buffer[start..end])
    }
}

#[cfg(test)]
mod tests {
    use super::AccessorSource;
    use crate::rw_gltf::gltf_json::parse_json;

    fn file_of(accessors: &str, views: &str) -> crate::rw_gltf::gltf_json::JsonValue {
        let text = format!(r#"{{"accessors":[{accessors}],"bufferViews":[{views}]}}"#);
        parse_json(text.as_bytes()).unwrap()
    }

    #[test]
    fn interleaved_positions_and_small_indices_are_read() {
        let mut buffer = Vec::new();
        for value in [1.0_f32, 2.0, 3.0, 9.0, 4.0, 5.0, 6.0, 9.0] {
            buffer.extend_from_slice(&value.to_le_bytes());
        }
        buffer.extend_from_slice(&[2, 0, 1, 0]);
        let root = file_of(
            r#"{"bufferView":0,"componentType":5126,"count":2,"type":"VEC3"},
               {"bufferView":1,"componentType":5123,"count":2,"type":"SCALAR"}"#,
            r#"{"buffer":0,"byteLength":32,"byteStride":16},{"buffer":0,"byteOffset":32,"byteLength":4}"#,
        );
        let buffers = [buffer];
        let source = AccessorSource::new(&root, &buffers).unwrap();
        assert_eq!(
            source.positions(0).unwrap(),
            [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]
        );
        assert_eq!(source.indices(1).unwrap(), [2, 1]);
    }

    #[test]
    fn accessors_outside_their_views_or_of_the_wrong_type_are_refused() {
        let root = file_of(
            r#"{"bufferView":0,"componentType":5126,"count":2,"type":"VEC3"},
               {"bufferView":0,"componentType":5126,"count":1,"type":"SCALAR"},
               {"bufferView":0,"componentType":5126,"count":1,"type":"VEC3","sparse":{}},
               {"bufferView":1,"componentType":5126,"count":1,"type":"VEC3"}"#,
            r#"{"buffer":0,"byteLength":12},{"buffer":0,"byteOffset":8,"byteLength":12}"#,
        );
        let buffers = [vec![0; 16]];
        let source = AccessorSource::new(&root, &buffers).unwrap();
        assert!(source.positions(0).is_err(), "two positions in 12 bytes");
        assert!(source.indices(1).is_err(), "a float scalar is not an index");
        assert!(source.positions(2).is_err(), "sparse");
        assert!(source.positions(3).is_err(), "the view passes the buffer");
        assert!(source.positions(4).is_err(), "no such accessor");
    }
}
