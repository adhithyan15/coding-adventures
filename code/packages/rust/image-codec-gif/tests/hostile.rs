//! Hostile inputs: every malformed file must come back as `Err` or as an image
//! of the declared size, never as a panic or an oversized allocation.

mod support;

use image_codec_gif::{decode_gif, encode_gif};
use pixel_container::PixelContainer;
use support::{gif, image, pack, screen, sub_blocks, Rng};

fn error(file: &[u8]) -> String {
    match decode_gif(file) {
        Ok(_) => panic!("accepted {file:02X?}"),
        Err(e) => e,
    }
}

/// A 2x1 file (mcs 2, so CLEAR = 4, EOI = 5) with these 3-bit codes.
fn codes(list: &[u16]) -> Vec<u8> {
    let list: Vec<(u16, u8)> = list.iter().map(|&c| (c, 3)).collect();
    gif(2, 1, 2, &pack(&list))
}

/// The same, declared 100 pixels wide, so the image is never complete.
fn wide(list: &[u16]) -> Vec<u8> {
    let list: Vec<(u16, u8)> = list
        .iter()
        .enumerate()
        .map(|(i, &c)| (c, if i < 4 { 3 } else { 4 }))
        .collect();
    gif(100, 1, 2, &pack(&list))
}

/// CWE-20, CWE-129, CWE-125: codes that point outside the table, streams that
/// stop early and code sizes outside 2..=8.
#[test]
fn malformed_lzw_is_rejected() {
    for (file, expected) in [
        (codes(&[1, 5]), "expected CLEAR_CODE"),
        (codes(&[4, 7]), "invalid first code"),
        (codes(&[4, 1, 7]), "invalid code"),
        (codes(&[4, 1, 4, 6]), "invalid first code"),
        (codes(&[4, 1, 4, 5]), "decoded 1 indices"),
        // Four 3-bit and five 4-bit codes end exactly on a byte boundary.
        (wide(&[4, 1, 1, 1, 1, 1, 1, 1, 4]), "indices"),
        (wide(&[4, 1, 1, 1, 1, 1, 1, 1, 1]), "indices"),
        (codes(&[4, 5]), "decoded 0 indices"),
        (gif(2, 1, 2, &[]), "truncated before first code"),
        (gif(2, 1, 8, &[0x00, 0x01]), "indices"),
        (gif(2, 1, 1, &[0]), "invalid lzw_minimum_code_size"),
        (gif(2, 1, 9, &[0]), "invalid lzw_minimum_code_size"),
    ] {
        let got = error(&file);
        assert!(got.contains(expected), "{expected}: {got}");
    }
    // The stream may end without EOI once the image is complete.
    let mut complete = wide(&[4, 1, 1, 1, 1, 1, 1, 1, 1]);
    complete[6] = 8; // screen width
    complete[13 + 768 + 5] = 8; // image width
    assert!(decode_gif(&complete).is_ok());
    // An 8-bit CLEAR and nothing after it.
    assert!(error(&gif(2, 1, 7, &[128])).contains("decoded 0 indices"));
}

/// A repeated CLEAR resets an already empty table: it must not be read as a
/// pixel (it used to decode as the two pixels `[0, 0]`).  Pillow 13.0.0 and
/// giflib 5.2.2 give the same pixels for these three-bit streams, and reject
/// the non-literal one.
#[test]
fn repeated_clear_is_a_reset_not_data() {
    let pixels = |width: u16, list: &[u16]| {
        let list: Vec<(u16, u8)> = list.iter().map(|&c| (c, 3)).collect();
        let image = decode_gif(&gif(width, 1, 2, &pack(&list))).unwrap();
        image.data.chunks(4).map(|p| p[0]).collect::<Vec<u8>>()
    };
    assert_eq!(pixels(1, &[4, 4, 1, 5]), [1]); // at the start
    assert_eq!(pixels(2, &[4, 1, 4, 4, 1, 5]), [1, 1]); // mid-stream
    assert_eq!(pixels(1, &[4, 4, 4, 4, 4, 4, 1, 5]), [1]);

    // What follows the CLEARs must still be a literal (CWE-129).
    for bad in [6, 7] {
        let got = error(&codes(&[4, 4, bad, 5]));
        assert!(got.contains("invalid first code"), "{got}");
    }
}

/// CWE-409, CWE-789: output larger than the declared image, and declared sizes
/// past the pixel limit.
#[test]
fn oversized_output_and_dimensions_are_rejected() {
    for list in [
        &[4, 1, 1, 1][..],   // third literal is one too many
        &[4, 1, 6][..],      // a two-byte entry overshoots
        &[4, 1, 1, 4, 1][..] // literal after CLEAR overshoots
    ] {
        assert!(error(&codes(list)).contains("exceeds declared image size"));
    }
    let empty = gif(0, 0, 2, &pack(&[(4, 3), (1, 3), (5, 3)]));
    assert!(error(&empty).contains("exceeds declared image size"));
    assert!(error(&gif(65535, 65535, 2, &[0])).contains("safety limit"));
}

/// CWE-125: lengths that run past the end of the file.
#[test]
fn truncated_and_overlong_blocks_are_rejected() {
    let mut extension = screen(1, 1, 0);
    extension.extend([0x21, 0xFE, 200, b'x']);
    assert!(error(&extension).contains("past end of data"));

    let mut no_data = screen(1, 1, 0);
    no_data.extend([0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
    assert!(error(&no_data).contains("truncated image data"));

    // Every proper prefix of a file using most block types.
    let file = featureful();
    for len in 0..file.len() {
        assert!(decode_gif(&file[..len]).is_err(), "prefix {len}");
    }
    assert!(decode_gif(&file).is_ok());
}

/// A file with extensions, an over-long GCE, a local color table and
/// interlacing.
fn featureful() -> Vec<u8> {
    let mut file = screen(2, 2, 1);
    file.extend([0x21, 0xFE]);
    file.extend(sub_blocks(b"comment"));
    // GCE with a 5-byte block and a second sub-block: both are skipped.
    file.extend([0x21, 0xF9, 5, 1, 0, 0, 0, 9, 1, 9, 0]);
    let lzw = pack(&[(4, 3), (0, 3), (1, 3), (2, 3), (3, 4), (5, 4)]);
    let mut frame = image(2, 2, 0xC0, 2, &lzw); // local table of 2, interlaced
    frame.splice(10..10, [10, 10, 10, 20, 20, 20]);
    file.extend(frame);
    file.push(0x3B);
    file
}

#[test]
fn local_table_interlace_and_out_of_range_indices() {
    let decoded = decode_gif(&featureful()).unwrap();
    // Index 0 is transparent; 1 is in the local table; 2 and 3 are not.
    assert_eq!(decoded.pixel_at(0, 0), (10, 10, 10, 0));
    assert_eq!(decoded.pixel_at(1, 0), (20, 20, 20, 255));
    assert_eq!(decoded.pixel_at(0, 1), (0, 0, 0, 255));
}

/// CWE-20: structural errors.
#[test]
fn structural_errors_are_reported() {
    let with = |tail: &[u8]| {
        let mut file = screen(2, 1, 1);
        file.extend_from_slice(tail);
        error(&file)
    };
    assert!(with(&[0x99]).contains("unknown block introducer"));
    assert!(with(&[0x3B]).contains("no image"));
    assert!(with(&[0x21, 0xF9, 3]).contains("block size < 4"));

    let one = image(2, 1, 0, 2, &pack(&[(4, 3), (1, 3), (1, 3), (5, 3)]));
    assert!(with(&[&one[..], &one[..], &[0x3B]].concat()).contains("animated"));

    let mut no_table = b"GIF87a\x02\0\x01\0\0\0\0".to_vec();
    no_table.extend(one);
    assert!(error(&no_table).contains("no color table"));
    assert!(error(b"GIF87a\x02\0").contains("truncated header"));
}

/// The same bytes the LZW layer rejects must not panic when the sub-block
/// framing is wrong or missing. CWE-125.
#[test]
fn random_and_mutated_inputs_never_panic() {
    let mut rng = Rng::new(7);
    let mut source = PixelContainer::new(40, 40);
    for y in 0..40 {
        for x in 0..40 {
            let v = rng.below(8) as u8 * 30;
            source.set_pixel(x, y, v, v, v, 255);
        }
    }
    let seeds = [encode_gif(&source), featureful(), codes(&[4, 1, 6, 5])];
    for seed in &seeds {
        for _ in 0..1500 {
            let mut file = seed.clone();
            for _ in 0..=rng.below(4) {
                // Keep the header so mutations reach the deeper parsers.
                let at = 13 + rng.below(file.len() as u32 - 13) as usize;
                file[at] = rng.below(256) as u8;
            }
            file.truncate(14 + rng.below(file.len() as u32) as usize);
            check(&file);
        }
    }
    // Arbitrary code streams at every minimum code size.
    for _ in 0..3000 {
        let min_code_size = 2 + rng.below(7) as u8;
        let mut lzw = pack(&[(1u16 << min_code_size, min_code_size + 1)]);
        lzw.extend((0..rng.below(300)).map(|_| rng.below(256) as u8));
        check(&gif(1 + rng.below(30) as u16, 8, min_code_size, &lzw));
    }
}

fn check(file: &[u8]) {
    if let Ok(decoded) = decode_gif(file) {
        let expected = decoded.width as usize * decoded.height as usize * 4;
        assert_eq!(decoded.data.len(), expected);
    }
}

/// More than 256 colours takes the median-cut path, with and without a slot
/// reserved for transparency.
#[test]
fn many_colors_are_quantized() {
    for alpha in [255u8, 0] {
        let mut source = PixelContainer::new(64, 64);
        let mut rng = Rng::new(3);
        for y in 0..64 {
            for x in 0..64 {
                let [r, g, b] = [0; 3].map(|_| rng.below(256) as u8);
                let a = if x == 0 { alpha } else { 255 };
                source.set_pixel(x, y, r, g, b, a);
            }
        }
        let decoded = decode_gif(&encode_gif(&source)).unwrap();
        assert_eq!(decoded.pixel_at(0, 0).3, alpha);
        assert_eq!(decoded.pixel_at(1, 0).3, 255);
    }
    // Ranges led by green, then by blue, choose the other sort axes.
    for axis in 1..3 {
        let mut source = PixelContainer::new(300, 2);
        for x in 0..300 {
            for y in 0..2 {
                let mut c = [(x % 2) as u8, (y % 2) as u8, 0];
                c[axis] = (x / 2) as u8;
                c[0] = c[0].max((x / 150) as u8);
                source.set_pixel(x, y, c[0], c[1], c[2], 255);
            }
        }
        assert!(decode_gif(&encode_gif(&source)).is_ok());
    }
}
