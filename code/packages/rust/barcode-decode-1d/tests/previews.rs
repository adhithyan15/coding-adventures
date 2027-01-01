//! Real label previews written by the print stack (the exact raster sent to the
//! label printer), recompressed losslessly to RGB PNG. They carry no private
//! data: test strings only.

use barcode_decode_1d::{decode_image, DecodeOptions, Decoded, GrayImage, Orientation};
use png::decode_png_rgba;

fn decode(file: &[u8]) -> Vec<Decoded> {
    let (width, height, rgba) = decode_png_rgba(file).expect("fixture PNG");
    // The previews are pure grey, so any channel is the luminance.
    let grey: Vec<u8> = rgba.chunks(4).map(|p| p[0]).collect();
    let image = GrayImage {
        data: &grey,
        width: width as usize,
        height: height as usize,
        stride: width as usize,
    };
    decode_image(image, &DecodeOptions::default()).expect("valid image")
}

fn check(file: &[u8], symbology: &str) -> String {
    let found = decode(file);
    assert_eq!(found.len(), 1, "{symbology}");
    assert_eq!(found[0].symbology.name(), symbology);
    assert!(found[0].confirmations >= 2);
    found[0].text.clone()
}

#[test]
fn code128_test_label() {
    let text = check(include_bytes!("fixtures/test-0001.png"), "code128");
    assert_eq!(text, "TEST-0001");
}

#[test]
fn other_symbology_previews() {
    let cases: [(&[u8], &str, &str); 4] = [
        (include_bytes!("fixtures/s-c39.png"), "code39", "TEST-0004"),
        (
            include_bytes!("fixtures/s-ean.png"),
            "ean13",
            "5901234123457",
        ),
        (include_bytes!("fixtures/s-upc.png"), "upca", "036000291452"),
        (include_bytes!("fixtures/s-itf.png"), "itf", "12345678"),
    ];
    for (file, symbology, text) in cases {
        assert_eq!(check(file, symbology), text);
    }
}

/// A label printed lengthwise on the tape: read along columns.
#[test]
fn rotated_preview() {
    let found = decode(include_bytes!("fixtures/s-rot.png"));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "ABCDEFGHIJ1234567890ABCDEFGHIJ");
    assert_eq!(found[0].orientation, Orientation::Vertical);
}
