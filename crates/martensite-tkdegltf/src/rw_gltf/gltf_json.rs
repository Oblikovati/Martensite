//! The thin interface of this crate to its JSON library: text to values and back.
use super::invalid_file;
use martensite_tkernel::standard::Failure;

/// A JSON value of the file.
pub(super) type JsonValue = serde_json::Value;
/// The members of a JSON object, in the order of their keys.
pub(super) type JsonObject = serde_json::Map<String, JsonValue>;

/// The compact UTF-8 text of a value; the members of an object come in the order of their keys, so
/// the same value gives the same bytes; `json_bytes(&value)`.
pub(super) fn json_bytes(value: &JsonValue) -> Vec<u8> {
    value.to_string().into_bytes()
}

/// The value of a JSON text; `parse_json(b"{}")?`.
pub(super) fn parse_json(text: &[u8]) -> Result<JsonValue, Failure> {
    serde_json::from_slice(text)
        .map_err(|error| invalid_file(&format!("the JSON text is not valid: {error}")))
}

/// A number of the file from a float of the buffer, exactly; `json_number(0.5)`.
pub(super) fn json_number(value: f64) -> JsonValue {
    serde_json::Number::from_f64(value).map_or(JsonValue::Null, JsonValue::Number)
}

#[cfg(test)]
mod tests {
    use super::{JsonObject, JsonValue, json_bytes, json_number, parse_json};

    #[test]
    fn keys_are_sorted_and_numbers_are_exact() {
        let mut object = JsonObject::new();
        object.insert("b".into(), json_number(f64::from(0.1_f32)));
        object.insert("a".into(), JsonValue::from(1));
        let text = json_bytes(&JsonValue::Object(object));
        assert_eq!(text, br#"{"a":1,"b":0.10000000149011612}"#);
        let back = parse_json(&text).unwrap();
        assert_eq!(back["b"].as_f64().map(|v| v as f32), Some(0.1_f32));
        assert!(parse_json(b"{").is_err());
        assert_eq!(json_number(f64::NAN), JsonValue::Null);
    }
}
