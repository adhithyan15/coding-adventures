//! Byte builders shared by the hostile-input tests.
//!
//! A JPEG file is `SOI, segment, segment, ..., entropy data, EOI`, and every
//! segment is `FF marker, big-endian length, payload`. These helpers let a
//! test state only the one field it wants to lie about.

#![allow(dead_code)] // each test binary uses its own subset

/// One marker segment. The length field counts itself but not the marker.
pub fn seg(marker: u8, payload: &[u8]) -> Vec<u8> {
    let len = u16::try_from(payload.len() + 2).expect("segment fits");
    let mut out = vec![0xFF, marker];
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

/// Quantization table `id`, every step size 1.
pub fn dqt(id: u8) -> Vec<u8> {
    let mut p = vec![id];
    p.extend_from_slice(&[1u8; 64]);
    seg(0xDB, &p)
}

/// SOF0 for a 3-component 4:4:4 frame whose components all name `qt_id`.
pub fn sof0(width: u16, height: u16, qt_id: u8) -> Vec<u8> {
    sof0_sampled(width, height, qt_id, 0x11)
}

/// [`sof0`] with the luma sampling byte `H << 4 | V`.
pub fn sof0_sampled(width: u16, height: u16, qt_id: u8, luma: u8) -> Vec<u8> {
    let mut p = vec![8];
    p.extend_from_slice(&height.to_be_bytes());
    p.extend_from_slice(&width.to_be_bytes());
    p.push(3);
    for component in 1..=3u8 {
        let sampling = if component == 1 { luma } else { 0x11 };
        p.extend_from_slice(&[component, sampling, qt_id]);
    }
    seg(0xC0, &p)
}

/// A DHT segment. `class` 0 is DC, 1 is AC. `counts[i]` is the number of
/// codes of length `i + 1`.
pub fn dht(class: u8, id: u8, counts: [u8; 16], symbols: &[u8]) -> Vec<u8> {
    let mut p = vec![(class << 4) | id];
    p.extend_from_slice(&counts);
    p.extend_from_slice(symbols);
    seg(0xC4, &p)
}

/// A table whose only code is the single bit `0`, decoding to `symbol`.
pub fn dht_one(class: u8, id: u8, symbol: u8) -> Vec<u8> {
    let mut counts = [0u8; 16];
    counts[0] = 1;
    dht(class, id, counts, &[symbol])
}

/// The usual SOS payload: all three components on Huffman tables 0.
pub const SOS: [u8; 10] = [3, 1, 0, 2, 0, 3, 0, 0, 63, 0];

/// SOI, the given segments, a 3-component SOS, `scan`, EOI.
pub fn jpeg(segments: &[Vec<u8>], scan: &[u8]) -> Vec<u8> {
    with_sos(segments, &SOS, scan)
}

/// [`jpeg`] with a chosen SOS payload.
pub fn with_sos(segments: &[Vec<u8>], sos: &[u8], scan: &[u8]) -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8];
    for s in segments {
        out.extend_from_slice(s);
    }
    out.extend_from_slice(&seg(0xDA, sos));
    out.extend_from_slice(scan);
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}

/// Decode a hex string written in a test as the exact bytes of a report.
pub fn unhex(text: &str) -> Vec<u8> {
    let digits: Vec<u32> = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_digit(16).expect("hex digit"))
        .collect();
    let (pairs, odd) = digits.as_chunks::<2>();
    assert!(odd.is_empty(), "whole bytes");
    pairs
        .iter()
        .map(|&[high, low]| u8::try_from(high * 16 + low).unwrap())
        .collect()
}
