//! Every byte comes from a device that may be broken or hostile. One test per
//! attack on a USB parser: lengths trusted before bounds, walks that never
//! end, totals that disagree with the data, counts that overflow a limit, and
//! strings of the wrong shape.

use command_stream::ErrorKind;
use usb_wire::descriptors::{BOS, DEVICE, MAX_CONFIGURATION, QUALIFIER};
use usb_wire::*;

/// A configuration holding `rest`, with `wTotalLength` set to match.
fn config(interfaces: u8, rest: &[u8]) -> Vec<u8> {
    let mut out = vec![9, 2, 0, 0, interfaces, 1, 0, 0x80, 1];
    out.extend_from_slice(rest);
    let total = u16::try_from(out.len()).unwrap().to_le_bytes();
    out[2..4].copy_from_slice(&total);
    out
}

fn interface(number: u8, alternate: u8, endpoints: u8) -> [u8; 9] {
    [9, 4, number, alternate, endpoints, 7, 1, 2, 0]
}

fn endpoint(address: u8) -> [u8; 7] {
    [7, 5, address, 2, 64, 0, 0]
}

fn kind_of(bytes: &[u8]) -> ErrorKind {
    parse_configuration(bytes).unwrap_err().kind
}

/// `bLength` 0 (or 1) must not stall the walk, wherever it appears.
#[test]
fn a_zero_length_descriptor_ends_the_walk() {
    for bad in [[0u8, 4], [1, 4], [0, 0x24], [1, 0x24]] {
        let bytes = config(0, &bad);
        assert_eq!(kind_of(&bytes), ErrorKind::BadLength);
        assert_eq!(
            parse_configuration_tolerant(&bytes).unwrap_err().kind,
            ErrorKind::BadLength
        );
    }
    // A single byte left over is not a descriptor.
    assert_eq!(kind_of(&config(0, &[9])), ErrorKind::Truncated);
}

/// `bLength` past the end of the buffer is refused before anything is read.
#[test]
fn a_descriptor_that_overruns_is_refused() {
    let mut bytes = config(1, &interface(0, 0, 0));
    bytes[9] = 255;
    assert_eq!(kind_of(&bytes), ErrorKind::Truncated);
    let unknown = config(0, &[200, 0x24, 1]);
    assert_eq!(kind_of(&unknown), ErrorKind::Truncated);
    // Shorter than its own layout.
    let short = config(0, &[2, 4]);
    assert_eq!(kind_of(&short), ErrorKind::BadLength);
}

/// `wTotalLength`: 0 and huge values are refused; more than received is
/// truncation; less than received ignores the rest; less than a record cuts it.
#[test]
fn total_length_against_actual_length() {
    let good = config(1, &interface(0, 0, 0));
    let total = |v: u16| {
        let mut b = good.clone();
        b[2..4].copy_from_slice(&v.to_le_bytes());
        b
    };
    for v in [0, 8, 4097, u16::MAX] {
        assert_eq!(kind_of(&total(v)), ErrorKind::BadValue { field: 2 }, "{v}");
    }
    assert_eq!(kind_of(&total(19)), ErrorKind::Truncated);
    assert_eq!(kind_of(&total(4096)), ErrorKind::Truncated);
    assert_eq!(kind_of(&total(17)), ErrorKind::Truncated);
    let mut longer = good.clone();
    longer.extend_from_slice(&[0, 0, 0xFF]);
    assert_eq!(parse_configuration(&longer), parse_configuration(&good));
    assert_eq!(kind_of(&good[..8]), ErrorKind::Truncated);
}

/// The largest configuration: 4096 bytes of one-byte-payload records is more
/// than 256 descriptors; long records reach the size limit instead.
#[test]
fn size_and_descriptor_count_limits() {
    let many = [3u8, 0x24, 0].repeat(255);
    assert_eq!(parse_configuration(&config(0, &many)).unwrap().len(), 256);
    let more = [3u8, 0x24, 0].repeat(256);
    assert_eq!(kind_of(&config(0, &more)), ErrorKind::TooManyNodes);

    let mut rest = Vec::new();
    let mut left = usize::try_from(MAX_CONFIGURATION).unwrap() - 9;
    while left > 0 {
        let n = left.min(255);
        rest.push(u8::try_from(n).unwrap());
        rest.push(0x24);
        rest.resize(rest.len() + n - 2, 0);
        left -= n;
    }
    let full = config(0, &rest);
    assert_eq!(full.len(), 4096);
    assert!(parse_configuration(&full).is_ok());
    rest.extend_from_slice(&[2, 0x24]);
    assert_eq!(kind_of(&config(0, &rest)), ErrorKind::BadValue { field: 2 });
}

/// 64 interface descriptors, whether they are interfaces or alternates.
#[test]
fn interface_descriptors_are_limited() {
    for alternates in [false, true] {
        let build = |n: u8| {
            let rest: Vec<u8> = (0..n)
                .flat_map(|i| {
                    if alternates {
                        interface(0, i, 0)
                    } else {
                        interface(i, 0, 0)
                    }
                })
                .collect();
            config(if alternates { 1 } else { n }, &rest)
        };
        assert!(parse_configuration(&build(64)).is_ok());
        assert_eq!(kind_of(&build(65)), ErrorKind::TooManyNodes);
        assert_eq!(
            parse_configuration_tolerant(&build(65)).unwrap_err().kind,
            ErrorKind::TooManyNodes
        );
    }
}

/// Endpoint addresses are unique per alternate and endpoint 0 is never listed,
/// so an alternate holds at most 30 endpoints even when counts are not checked.
#[test]
fn endpoints_are_limited_and_distinct() {
    let addresses = || (1..=15u8).chain(0x81..=0x8F);
    let mut rest = interface(0, 0, 30).to_vec();
    rest.extend(addresses().flat_map(endpoint));
    assert_eq!(parse_configuration(&config(1, &rest)).unwrap().len(), 32);
    for address in 0..=255u8 {
        let mut one_more = rest.clone();
        one_more.extend(endpoint(address));
        assert!(parse_configuration_tolerant(&config(1, &one_more)).is_err());
    }
    let mut zero_size = interface(0, 0, 1).to_vec();
    zero_size.extend([7, 5, 1, 2, 0, 0, 0]);
    assert_eq!(
        kind_of(&config(1, &zero_size)),
        ErrorKind::BadValue { field: 4 }
    );
}

/// Two descriptors for one (interface, alternate) are ambiguous. The tolerant
/// parser keeps them for the caller to look at.
#[test]
fn a_repeated_interface_is_refused_unless_tolerated() {
    let rest = [interface(0, 1, 0), interface(0, 1, 0)].concat();
    let bytes = config(1, &rest);
    assert_eq!(kind_of(&bytes), ErrorKind::Duplicate { field: 3 });
    assert_eq!(parse_configuration_tolerant(&bytes).unwrap().len(), 3);
    let mut other = bytes.clone();
    other[1] = 7;
    assert_eq!(
        parse_other_speed(&other).unwrap_err().kind,
        ErrorKind::Duplicate { field: 3 }
    );
}

/// A second configuration, or a wrong root, is refused.
#[test]
fn only_one_root_of_the_right_type() {
    let inner = config(0, &[]);
    assert_eq!(
        kind_of(&config(0, &inner)),
        ErrorKind::Duplicate { field: 0 }
    );
    assert!(parse_other_speed(&inner).is_err());
    let mut other = inner.clone();
    other[1] = 7;
    assert_eq!(parse_other_speed(&other).unwrap().len(), 1);
    assert_eq!(kind_of(&other), ErrorKind::WrongType { tag: 2 });
}

fn bos(rest: &[u8], caps: u8) -> Vec<u8> {
    let total = u16::try_from(rest.len() + 5).unwrap().to_le_bytes();
    [&[5, 15, total[0], total[1], caps][..], rest].concat()
}

/// A BOS holds capabilities only, and its own length and count are checked.
#[test]
fn a_hostile_bos() {
    let capability = [7, 16, 2, 2, 0, 0, 0];
    assert!(BOS.parse(&bos(&capability, 1)).is_ok());
    assert_eq!(
        BOS.parse(&bos(&[3, 0x24, 0], 0)).unwrap_err().kind,
        ErrorKind::WrongType { tag: 0x24 }
    );
    assert_eq!(
        BOS.parse(&bos(&[0, 16, 0], 0)).unwrap_err().kind,
        ErrorKind::BadLength
    );
    assert!(BOS.parse(&bos(&capability, 255)).is_err());
    let many = [3u8, 16, 2].repeat(64);
    assert_eq!(
        BOS.parse(&bos(&many, 64)).unwrap_err().kind,
        ErrorKind::TooManyNodes
    );
}

/// Fixed-size descriptors: exact length, whatever `bLength` claims.
#[test]
fn fixed_descriptors_do_not_trust_their_length() {
    let device = [18, 1, 0, 2, 0, 0, 0, 64, 1, 0, 2, 0, 0, 1, 0, 0, 0, 1];
    assert!(DEVICE.parse_exact(&device).is_ok());
    for claimed in [0, 17, 19, 255] {
        let mut b = device;
        b[0] = claimed;
        assert_eq!(
            DEVICE.parse_exact(&b).unwrap_err().kind,
            ErrorKind::BadValue { field: 0 }
        );
    }
    assert_eq!(
        QUALIFIER
            .parse_exact(&[10, 6, 0, 2, 0, 0, 0, 64, 1, 1])
            .unwrap_err()
            .kind,
        ErrorKind::Reserved { field: 8 }
    );
}

/// String descriptors: `bLength` must be the bytes received and even; UTF-16
/// that is not a character becomes U+FFFD, and the longest one still fits.
#[test]
fn hostile_string_descriptors() {
    for claimed in 0..=255u8 {
        let bytes = [claimed, 3, b'a', 0, b'b', 0];
        assert_eq!(parse_string(&bytes).is_ok(), claimed == 6, "{claimed}");
    }
    assert!(parse_string(&[5, 3, b'a', 0, b'b']).is_err()); // odd
    for units in [
        [0x00, 0xDC, b'a', 0],    // a low surrogate first
        [0x00, 0xD8, 0x00, 0xD8], // two high surrogates
    ] {
        let bytes = [&[6, 3][..], &units].concat();
        assert!(parse_string(&bytes).unwrap().expose().contains('\u{FFFD}'));
    }
    let mut longest = vec![254, 3];
    longest.resize(254, 0xFF);
    assert_eq!(
        parse_string(&longest).unwrap().expose().chars().count(),
        126
    );
    assert!(parse_string(&vec![255; 100_000]).is_err());
}

/// A SETUP packet is exactly eight bytes.
#[test]
fn setup_of_the_wrong_size() {
    for n in [0, 7, 9, 100] {
        assert!(SetupPacket::parse(&vec![0xFF; n]).is_err(), "{n}");
    }
}

/// Line separators and bidirectional controls are not "control characters" to
/// `char::is_control`, but they rewrite how a log line reads.
#[test]
fn device_text_cannot_reorder_or_break_a_line() {
    let marks = ('\u{2028}'..='\u{202E}')
        .chain('\u{2066}'..='\u{2069}')
        .chain(['\u{061C}', '\u{200E}', '\u{200F}']);
    for mark in marks {
        let text = format!("MDL:a{mark}b;");
        let id = parse_device_id_text(text.as_bytes(), false).unwrap();
        assert_eq!(id.get("MDL"), Some("a\u{FFFD}b"), "{mark:?}");
    }
}
