use super::{LIGHT_SOURCE_BYTES, LIGHTING_HEADER_BYTES, lighting_record_bytes};

#[test]
fn a_draw_without_lighting_binds_a_zero_record_with_one_source() {
    let bytes = lighting_record_bytes(None);
    assert_eq!(bytes.len(), LIGHTING_HEADER_BYTES + LIGHT_SOURCE_BYTES);
    assert!(bytes.iter().all(|byte| *byte == 0));
}
