use super::unpack_depth_rows;

#[test]
fn padded_rows_unpack_to_tightly_packed_depth() {
    let mut mapped = vec![0u8; 256 * 2];
    mapped[..8].copy_from_slice(&[0.25f32.to_le_bytes(), 0.5f32.to_le_bytes()].concat());
    mapped[256..264].copy_from_slice(&[0.75f32.to_le_bytes(), 1f32.to_le_bytes()].concat());
    assert_eq!(
        unpack_depth_rows(&mapped, [2, 2], 256).unwrap(),
        [0.25, 0.5, 0.75, 1.]
    );
}

#[test]
fn a_short_mapping_is_rejected() {
    assert!(unpack_depth_rows(&[0; 12], [2, 2], 256).is_err());
}
