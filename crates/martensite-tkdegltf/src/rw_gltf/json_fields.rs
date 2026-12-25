//! Typed members of the JSON objects of a file, with the reason of each refusal.
use super::gltf_json::JsonValue;
use super::invalid_file;
use martensite_tkernel::standard::Failure;

const EMPTY: &[JsonValue] = &[];

/// A member that must be an array, empty when it is absent; `list_of(&root, "nodes")?`.
pub(super) fn list_of<'v>(object: &'v JsonValue, key: &str) -> Result<&'v [JsonValue], Failure> {
    match object.get(key) {
        None => Ok(EMPTY),
        Some(JsonValue::Array(items)) => Ok(items),
        Some(other) => Err(invalid_file(&format!(
            "'{key}' is {other}; expected an array"
        ))),
    }
}

/// A member that must be a whole number, none when it is absent; `whole_of(&view, "byteOffset")?`.
pub(super) fn whole_of(object: &JsonValue, key: &str) -> Result<Option<u64>, Failure> {
    let Some(value) = object.get(key) else {
        return Ok(None);
    };
    value.as_u64().map(Some).ok_or_else(|| {
        invalid_file(&format!(
            "'{key}' is {value}; expected a whole number of at least 0"
        ))
    })
}

/// A member that must be a whole number; `required_whole(&accessor, "count")?`.
pub(super) fn required_whole(object: &JsonValue, key: &str) -> Result<u64, Failure> {
    whole_of(object, key)?.ok_or_else(|| {
        invalid_file(&format!(
            "an object has no '{key}'; expected a whole number in {object}"
        ))
    })
}

/// A value that must be an index below a count.
fn checked_index(value: &JsonValue, key: &str, count: usize) -> Result<usize, Failure> {
    let index = value.as_u64().and_then(|index| usize::try_from(index).ok());
    index.filter(|index| *index < count).ok_or_else(|| {
        invalid_file(&format!(
            "'{key}' has {value}; expected an index below {count}"
        ))
    })
}

/// A member that must be an index below a count, none when it is absent;
/// `index_of(&node, "mesh", meshes)?`.
pub(super) fn index_of(
    object: &JsonValue,
    key: &str,
    count: usize,
) -> Result<Option<usize>, Failure> {
    object
        .get(key)
        .map(|value| checked_index(value, key, count))
        .transpose()
}

/// The indices of an array member, each below a count; `indices_of(&node, "children", nodes)?`.
pub(super) fn indices_of(
    object: &JsonValue,
    key: &str,
    count: usize,
) -> Result<Vec<usize>, Failure> {
    let items = list_of(object, key)?;
    items
        .iter()
        .map(|item| checked_index(item, key, count))
        .collect()
}

/// A member that must be a text, empty when it is absent; `text_of(&node, "name")`.
pub(super) fn text_of(object: &JsonValue, key: &str) -> String {
    object
        .get(key)
        .and_then(JsonValue::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A member that must be a number, the default when it is absent; `number_of(&pbr, "metallicFactor", 1.0)?`.
pub(super) fn number_of(object: &JsonValue, key: &str, default: f64) -> Result<f64, Failure> {
    let Some(value) = object.get(key) else {
        return Ok(default);
    };
    value
        .as_f64()
        .ok_or_else(|| invalid_file(&format!("'{key}' is {value}; expected a number")))
}

/// A member that must be an array of N numbers, the default when it is absent;
/// `numbers_of(&node, "translation", [0.0; 3])?`.
pub(super) fn numbers_of<const N: usize>(
    object: &JsonValue,
    key: &str,
    default: [f64; N],
) -> Result<[f64; N], Failure> {
    let Some(value) = object.get(key) else {
        return Ok(default);
    };
    let refused = || {
        invalid_file(&format!(
            "'{key}' is {value}; expected an array of {N} numbers"
        ))
    };
    let items = value
        .as_array()
        .filter(|items| items.len() == N)
        .ok_or_else(refused)?;
    let mut numbers = default;
    for (number, item) in numbers.iter_mut().zip(items) {
        *number = item.as_f64().ok_or_else(refused)?;
    }
    Ok(numbers)
}

#[cfg(test)]
mod tests {
    use super::{index_of, indices_of, list_of, number_of, numbers_of, required_whole, text_of};
    use crate::rw_gltf::gltf_json::parse_json;

    #[test]
    fn members_are_read_with_their_defaults() {
        let node =
            parse_json(br#"{"name":"a","mesh":1,"children":[0,2],"scale":[1,2,3]}"#).unwrap();
        assert_eq!(text_of(&node, "name"), "a");
        assert_eq!(text_of(&node, "other"), "");
        assert_eq!(index_of(&node, "mesh", 2).unwrap(), Some(1));
        assert_eq!(indices_of(&node, "children", 3).unwrap(), [0, 2]);
        assert_eq!(
            numbers_of(&node, "scale", [1.0; 3]).unwrap(),
            [1.0, 2.0, 3.0]
        );
        assert_eq!(
            numbers_of(&node, "translation", [0.0; 3]).unwrap(),
            [0.0; 3]
        );
        assert_eq!(number_of(&node, "weight", 0.5).unwrap(), 0.5);
        assert!(list_of(&node, "absent").unwrap().is_empty());
    }

    #[test]
    fn members_of_the_wrong_shape_are_refused() {
        let node = parse_json(br#"{"name":"a","mesh":2,"children":[-1],"scale":[1,2]}"#).unwrap();
        assert!(index_of(&node, "mesh", 2).is_err());
        assert!(indices_of(&node, "children", 3).is_err());
        assert!(numbers_of(&node, "scale", [1.0; 3]).is_err());
        assert!(list_of(&node, "name").is_err());
        assert!(required_whole(&node, "count").is_err());
        assert!(number_of(&node, "name", 0.0).is_err());
    }
}
