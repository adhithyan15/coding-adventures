//! A caller-supplied layout configuration is input, not a program invariant:
//! a bad one must come back as a typed error, never as a panic.

use barcode_2d::{Barcode2DLayoutConfig, ModuleShape};
use data_matrix::{encode_and_layout, DataMatrixError, DataMatrixOptions};

#[test]
fn a_bad_layout_config_is_an_error_and_the_next_call_works() {
    let bad = [
        Barcode2DLayoutConfig {
            module_size_px: 0.0,
            ..Barcode2DLayoutConfig::default()
        },
        Barcode2DLayoutConfig {
            module_shape: ModuleShape::Hex,
            ..Barcode2DLayoutConfig::default()
        },
    ];
    for config in bad {
        let got = encode_and_layout(b"A", DataMatrixOptions::default(), Some(config));
        assert!(
            matches!(got, Err(DataMatrixError::InvalidLayout(_))),
            "{got:?}"
        );
    }
    // Recovery: there is no state to poison.
    assert!(encode_and_layout(b"A", DataMatrixOptions::default(), None).is_ok());
}
