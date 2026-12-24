//! The encodation modes the repository encoder never produces, as hand-built
//! symbols. Several codeword vectors are the well-known ones from other
//! implementations' test suites; the symbols are written by the Annex F copy
//! in `common`, which matches the scanner-verified encoder on every size.

mod common;

use common::{symbol_from_words, TABLE};
use data_matrix_decode::{decode_grid, DecodeError, Decoded, Eci, Options};

/// Decode a symbol holding `words` in the smallest square that fits.
fn decode(words: &[u8]) -> Result<Decoded, DecodeError> {
    let &(rows, cols, ..) = TABLE
        .iter()
        .find(|t| t.0 == t.1 && t.2 >= words.len())
        .expect("fits");
    let grid = symbol_from_words(rows, cols, words);
    decode_grid(&grid.modules, rows, cols, &Options::default())
}

fn bytes(words: &[u8]) -> Result<Vec<u8>, DecodeError> {
    decode(words).map(|d| d.bytes)
}

/// Pack C40/Text/X12 values three to two codewords.
fn triples(values: &[u8]) -> Vec<u8> {
    values
        .chunks(3)
        .flat_map(|t| {
            let v = 1600 * u32::from(t[0]) + 40 * u32::from(t[1]) + u32::from(t[2]) + 1;
            [(v / 256) as u8, (v % 256) as u8]
        })
        .collect()
}

fn latched(latch: u8, values: &[u8]) -> Vec<u8> {
    [vec![latch], triples(values), vec![254]].concat()
}

/// 255-state randomising for Base 256, `position` 1-based.
fn scrambled(words: &mut [u8]) {
    for (i, w) in words.iter_mut().enumerate().skip(1) {
        *w = w.wrapping_add(((149 * (i + 1)) % 255 + 1) as u8);
    }
}

#[test]
fn c40_and_text() {
    let words = [230, 91, 11, 91, 11, 91, 11, 254];
    assert_eq!(bytes(&words).unwrap(), b"AIMAIMAIM");
    let words = [239, 91, 11, 91, 11, 91, 11, 254];
    assert_eq!(bytes(&words).unwrap(), b"aimaimaim");
    // Ends without an unlatch: exactly full, and with one ASCII left over.
    assert_eq!(bytes(&[230, 91, 11]).unwrap(), b"AIM");
    let words = [230, 91, 11, 91, 11, 91, 11, b'1' + 1];
    assert_eq!(bytes(&words).unwrap(), b"AIMAIMAIM1");
    assert_eq!(bytes(&[230, 91, 11, 254, b'z' + 1]).unwrap(), b"AIMz");
}

#[test]
fn c40_shift_sets_and_upper_shift() {
    // Basic: space, digits. Shift 1: a control. Shift 2: punctuation and
    // FNC1. Shift 3: lower case. Trailing shift 1 pads the last triple.
    let values = [3, 4, 13, 3, 0, 9, 1, 0, 1, 15, 1, 27, 2, 1, 0];
    assert_eq!(bytes(&latched(230, &values)).unwrap(), b" 09 \t!:\x1da");
    // Upper shift through shift 2 value 30.
    let values = [1, 30, 14, 1, 30, 2, 1, 3, 0];
    assert_eq!(bytes(&latched(230, &values)).unwrap(), [0xC1, 0xE1, b' ']);
    // Text mode's shift 3 holds the capitals.
    let values = [2, 0, 2, 1, 2, 26, 2, 31, 14];
    assert_eq!(bytes(&latched(239, &values)).unwrap(), b"`AZ\x7fa");
}

#[test]
fn bad_c40_is_rejected() {
    for values in [
        [0, 35, 3], // shift 1 value out of range
        [2, 35, 3], // shift 3 value out of range
        [1, 28, 3], // reserved in shift 2
        [1, 31, 3], // beyond shift 2
        [1, 30, 0], // upper shift with nothing to shift
        [3, 3, 1],  // ends inside shift 2
    ] {
        assert_eq!(
            bytes(&latched(230, &values)),
            Err(DecodeError::Malformed),
            "{values:?}"
        );
    }
    assert_eq!(bytes(&[230, 0, 0, 254]), Err(DecodeError::Malformed));
    assert_eq!(bytes(&[230, 255, 255, 254]), Err(DecodeError::Malformed));
}

#[test]
fn x12() {
    let words = [238, 89, 233, 14, 192, 100, 207, 44, 31, 254, 67];
    assert_eq!(bytes(&words).unwrap(), b"ABC>ABC123>AB");
    let words = latched(238, &[0, 1, 2]);
    assert_eq!(bytes(&words).unwrap(), b"\r*>");
}

#[test]
fn edifact() {
    #[rustfmt::skip]
    let words = [240, 184, 27, 131, 198, 236, 238, 16, 21, 1, 187, 28, 179, 16, 21, 1,
                 187, 28, 179, 16, 21, 1];
    assert_eq!(bytes(&words).unwrap(), b".A.C1.3.DATA.123DATA.123DATA");
    // Unlatch as each of the four values of a triple, then ASCII resumes.
    let pack = |v: [u8; 4]| {
        let n = v.iter().fold(0u32, |n, &x| n << 6 | u32::from(x));
        [(n >> 16) as u8, (n >> 8) as u8, n as u8]
    };
    let ascii = [b'x' + 1, b'y' + 1, b'z' + 1];
    for (unlatch_at, used) in [(0, 1), (1, 2), (2, 3), (3, 3)] {
        let mut values = [1u8, 2, 3, 4];
        values[unlatch_at] = 31;
        let mut words = vec![240];
        words.extend_from_slice(&pack(values)[..used]);
        words.extend(ascii);
        let mut expected = b"ABC"[..unlatch_at].to_vec();
        expected.extend(b"xyz");
        assert_eq!(bytes(&words).unwrap(), expected, "value {unlatch_at}");
    }
    // Two or fewer codewords left: plain ASCII, no unlatch needed.
    let words = [&[240][..], &pack([1, 2, 3, 4]), &[b'q' + 1]].concat();
    assert_eq!(bytes(&words).unwrap(), b"ABCDq");
}

#[test]
fn base_256() {
    let words = [231, 44, 108, 59, 226, 126, 1, 104];
    assert_eq!(bytes(&words).unwrap(), [0xAB, 0xE4, 0xF6, 0xFC, 0xE9, 0xBB]);
    // Explicit short length, then ASCII.
    let mut words = vec![231, 3, 0, 255, 128];
    scrambled(&mut words);
    words.push(b'A' + 1);
    assert_eq!(bytes(&words).unwrap(), [0, 255, 128, b'A']);
    // Two-codeword length.
    let payload: Vec<u8> = (0..600).map(|i| (i % 251) as u8).collect();
    let mut words = [vec![231, 251, 100], payload.clone()].concat();
    scrambled(&mut words);
    assert_eq!(bytes(&words).unwrap(), payload);
    // A length that runs past the symbol.
    let mut words = vec![231, 200, 1];
    scrambled(&mut words);
    assert_eq!(bytes(&words), Err(DecodeError::Malformed));
    let mut words = vec![231, 255, 249];
    scrambled(&mut words);
    assert_eq!(bytes(&words), Err(DecodeError::Malformed));
}

#[test]
fn gs1_and_separators() {
    // FNC1 first: GS1. Later FNC1: a separator.
    let found = decode(&[232, 131, 232, 140]).unwrap();
    assert!(found.gs1);
    assert_eq!(found.bytes, b"01\x1d10");
    let found = decode(&[66, 67, 68, 232, 69]).unwrap();
    assert!(!found.gs1);
    assert_eq!(found.bytes, b"ABC\x1dD");
    // FNC1 second would be an application indicator.
    assert_eq!(bytes(&[66, 232, 67]), Err(DecodeError::UnsupportedFeature));
}

#[test]
fn macros() {
    assert_eq!(bytes(&[236, 66]).unwrap(), b"[)>\x1e05\x1dA\x1e\x04");
    assert_eq!(bytes(&[237, 66]).unwrap(), b"[)>\x1e06\x1dA\x1e\x04");
    assert_eq!(bytes(&[66, 236]), Err(DecodeError::Malformed));
}

#[test]
fn eci_designators() {
    let found = decode(&[66, 241, 27, 67]).unwrap();
    assert_eq!(found.bytes, b"AB");
    assert_eq!(
        found.eci,
        [Eci {
            offset: 1,
            designator: 26
        }]
    );
    let two = decode(&[241, 128, 1, 66]).unwrap();
    assert_eq!(two.eci[0].designator, 127);
    let three = decode(&[241, 192, 1, 1]).unwrap();
    assert_eq!(three.eci[0].designator, 16_383);
    for bad in [
        &[241][..],
        &[241, 0],
        &[241, 208],
        &[241, 207, 254, 254],
        &[241, 128, 255],
    ] {
        // `pad` would supply missing codewords, so fill the symbol exactly.
        let words = [&[66, 66, 66, 66, 66][..5 - bad.len()], bad].concat();
        assert_eq!(bytes(&words), Err(DecodeError::Malformed), "{bad:?}");
    }
}

#[test]
fn structured_append() {
    let found = decode(&[233, 0x2D, 7, 9, 66]).unwrap();
    assert_eq!(found.bytes, b"A");
    let part = found.structured_append.unwrap();
    assert_eq!((part.index, part.total, part.file_id), (3, 4, [7, 9]));
    // GS1 and macro headers count from after the append header.
    assert!(decode(&[233, 0x0F, 1, 1, 232, 66]).unwrap().gs1);
    for bad in [
        [233, 0x31, 1, 1, 66], // position 4 of 16 is fine; total below
        [233, 0xF0, 1, 1, 66], // total 17
        [233, 0x2F, 1, 1, 66], // position 3 of 2
        [233, 0x0F, 0, 1, 66], // file id 0
    ]
    .into_iter()
    .skip(1)
    {
        assert_eq!(bytes(&bad), Err(DecodeError::Malformed), "{bad:?}");
    }
    assert_eq!(bytes(&[66, 233, 1, 1, 1]), Err(DecodeError::Malformed));
}

#[test]
fn upper_shift_padding_and_reserved() {
    assert_eq!(bytes(&[235, 1, 235, 128]).unwrap(), [128, 255]);
    // A stray unlatch as the very last codeword (the symbol is exactly full).
    assert_eq!(bytes(&[66, 67, 254]).unwrap(), b"AB");
    for bad in [
        &[235][..],
        &[235, 142],
        &[235, 235, 1],
        &[0],
        &[242],
        &[255],
        &[254, 66],
    ] {
        // Padding follows, so a dangling shift meets the pad codeword.
        assert_eq!(bytes(bad), Err(DecodeError::Malformed), "{bad:?}");
    }
    assert_eq!(bytes(&[234]), Err(DecodeError::UnsupportedFeature));
    // Codewords after the first pad must be the padding sequence.
    assert_eq!(bytes(&[66, 129, 66]), Err(DecodeError::Malformed));
}
