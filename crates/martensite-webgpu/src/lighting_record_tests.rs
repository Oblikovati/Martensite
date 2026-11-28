use super::{LIGHTING_RECORD_BYTES, lighting_record_bytes};

#[test]
fn a_draw_without_lighting_binds_a_zero_record_of_the_generated_size() {
    let bytes = lighting_record_bytes(None).unwrap();
    assert_eq!(bytes.len(), LIGHTING_RECORD_BYTES);
    assert!(bytes.iter().all(|byte| *byte == 0));
}
