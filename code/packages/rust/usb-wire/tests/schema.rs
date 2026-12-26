//! Descriptors of an imaginary "Acme Label" printer, round trips, and each rule.

use command_stream::record::uint_at;
use command_stream::{Error, ErrorKind};
use usb_wire::descriptors::*;
use usb_wire::*;

/// A made-up "Acme Label" configuration: interface 0, class 07/01/02, bulk OUT
/// 0x02 and IN 0x81, 64 bytes.
pub const ACME_CONFIGURATION: [u8; 32] = [
    9, 2, 32, 0, 1, 1, 0, 0xC0, 0, //
    9, 4, 0, 0, 2, 7, 1, 2, 0, //
    7, 5, 0x02, 2, 64, 0, 0, //
    7, 5, 0x81, 2, 64, 0, 0,
];

/// Full speed, with made-up vendor and product ids.
pub const ACME_DEVICE: [u8; 18] = [
    18, 1, 0x00, 0x02, 0, 0, 0, 64, 0x01, 0x00, 0x02, 0x00, 0x00, 0x01, 1, 2, 3, 1,
];

const ACME_ID: &str =
    "MFG:Acme;CMD:ACME-RASTER;MDL:Label 100;CLS:PRINTER;CID:Acme LabelPrinter A1;";

#[test]
fn every_schema_is_sound() {
    for schema in [CONFIGURATION, OTHER_SPEED, TOLERANT, BOS] {
        assert!(schema.check());
    }
    for record in [DEVICE, QUALIFIER, SETUP] {
        assert!(record.check());
    }
}

#[test]
fn the_acme_descriptors() {
    let device = DEVICE.parse_exact(&ACME_DEVICE).unwrap();
    assert_eq!(
        (uint_at(&device, 7), uint_at(&device, 8)),
        (Some(0x0001), Some(0x0002))
    );
    assert_eq!(DEVICE.encode(&device).unwrap(), ACME_DEVICE);

    let head: [u8; 9] = ACME_CONFIGURATION[..9].try_into().unwrap();
    assert_eq!(configuration_total_length(&head), Ok(32));
    let tree = CONFIGURATION.parse(&ACME_CONFIGURATION).unwrap();
    let shape: Vec<_> = tree.expose().iter().map(|n| (n.tag, n.depth)).collect();
    assert_eq!(shape, [(2, 0), (4, 1), (5, 2), (5, 2)]);
    assert_eq!(uint_at(&tree.expose()[1].values, 5), Some(7));
    assert_eq!(CONFIGURATION.encode(&tree).unwrap(), ACME_CONFIGURATION);
    let mut listing = command_stream::listing::Listing::new(4000);
    CONFIGURATION.describe(&tree, &mut listing);
    assert!(listing.as_str().contains("bInterfaceClass=0x7(printer)"));
}

/// Class-specific records are skipped but kept; longer endpoints are allowed.
#[test]
fn class_specific_records_and_associations() {
    let bytes = [
        9, 2, 46, 0, 1, 1, 0, 0x80, 50, //
        8, 11, 0, 1, 1, 0, 0, 0, //
        9, 4, 0, 0, 1, 1, 1, 0, 0, //
        5, 0x24, 1, 2, 3, //
        9, 5, 0x81, 1, 100, 0, 1, 0, 0, //
        6, 0x25, 1, 0, 0, 0,
    ];
    let tree = CONFIGURATION.parse(&bytes).unwrap();
    let shape: Vec<_> = tree
        .expose()
        .iter()
        .map(|n| (n.tag, n.depth, n.parent))
        .collect();
    assert_eq!(
        shape,
        [
            (2, 0, None),
            (11, 1, Some(0)),
            (4, 1, Some(0)),
            (0x24, 2, Some(2)),
            (5, 2, Some(2)),
            (0x25, 3, Some(4))
        ]
    );
    assert_eq!(CONFIGURATION.encode(&tree).unwrap(), bytes);
}

#[test]
fn every_rule_and_field_check_of_a_configuration() {
    let edit = |at: usize, v: u8| {
        let mut b = ACME_CONFIGURATION;
        b[at] = v;
        CONFIGURATION.parse(&b).unwrap_err().kind
    };
    assert_eq!(edit(0, 0), ErrorKind::BadLength);
    assert_eq!(edit(0, 1), ErrorKind::BadLength);
    assert_eq!(edit(0, 33), ErrorKind::Truncated);
    assert_eq!(edit(2, 33), ErrorKind::Mismatch { field: 2 });
    assert_eq!(edit(2, 8), ErrorKind::BadValue { field: 2 });
    assert_eq!(edit(3, 0xFF), ErrorKind::BadValue { field: 2 });
    assert_eq!(
        edit(4, 2),
        ErrorKind::CountMismatch {
            expected: 2,
            got: 1
        }
    );
    assert_eq!(edit(7, 0x40), ErrorKind::BadValue { field: 6 });
    assert_eq!(
        edit(13, 3),
        ErrorKind::CountMismatch {
            expected: 3,
            got: 2
        }
    );
    assert_eq!(edit(13, 31), ErrorKind::BadValue { field: 4 });
    assert_eq!(edit(20, 0x80), ErrorKind::BadValue { field: 2 });
    assert_eq!(edit(20, 0x12), ErrorKind::BadValue { field: 2 });
    assert_eq!(edit(20, 0x81), ErrorKind::Duplicate { field: 2 });
    assert_eq!(edit(21, 0x40), ErrorKind::BadValue { field: 3 });
    assert_eq!(edit(22, 0), ErrorKind::BadValue { field: 4 });
    // An endpoint with no interface.
    let orphan = [9, 2, 16, 0, 0, 1, 0, 0x80, 0, 7, 5, 1, 2, 64, 0, 0];
    assert_eq!(
        CONFIGURATION.parse(&orphan).unwrap_err().kind,
        ErrorKind::Orphan { tag: 5 }
    );
}

#[test]
fn the_tolerant_schema_accepts_miscounts_only() {
    let mut b = ACME_CONFIGURATION;
    b[4] = 2;
    b[13] = 1;
    assert!(CONFIGURATION.parse(&b).is_err());
    assert!(TOLERANT.parse(&b).is_ok());
    b[2] = 31;
    assert!(TOLERANT.parse(&b).is_err());
}

#[test]
fn every_truncation_is_refused() {
    for end in 0..ACME_CONFIGURATION.len() {
        assert!(
            CONFIGURATION.parse(&ACME_CONFIGURATION[..end]).is_err(),
            "{end}"
        );
        assert!(TOLERANT.parse(&ACME_CONFIGURATION[..end]).is_err(), "{end}");
    }
    for end in 0..18 {
        assert_eq!(
            DEVICE.parse_exact(&ACME_DEVICE[..end]).unwrap_err().kind,
            ErrorKind::Truncated
        );
    }
}

#[test]
fn qualifier_other_speed_and_bos() {
    let qualifier = [10, 6, 0, 2, 0, 0, 0, 64, 1, 0];
    let values = QUALIFIER.parse_exact(&qualifier).unwrap();
    assert_eq!(QUALIFIER.encode(&values).unwrap(), qualifier);
    let mut other = ACME_CONFIGURATION;
    other[1] = 7;
    assert_eq!(OTHER_SPEED.parse(&other).unwrap().len(), 4);
    assert!(CONFIGURATION.parse(&other).is_err());
    let bos = [5, 15, 12, 0, 1, 7, 16, 2, 2, 0, 0, 0];
    let tree = BOS.parse(&bos).unwrap();
    assert_eq!(BOS.encode(&tree).unwrap(), bos);
    let mut short = bos;
    short[4] = 2;
    assert_eq!(
        BOS.parse(&short).unwrap_err().kind,
        ErrorKind::CountMismatch {
            expected: 2,
            got: 1
        }
    );
}

#[test]
fn strings() {
    assert_eq!(
        parse_string(&[6, 3, b'H', 0, b'i', 0]).unwrap().expose(),
        "Hi"
    );
    assert_eq!(parse_string(&[4, 3, 0, 0xD8]).unwrap().expose(), "\u{FFFD}");
    assert_eq!(parse_string(&[2, 3]).unwrap().expose(), "");
    for bad in [
        &[3, 3, 0][..],
        &[4, 3, 0],
        &[2, 3, 0, 0],
        &[2, 4],
        &[1, 3],
        &[],
        &[0, 3],
    ] {
        assert!(parse_string(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn setup_packets() {
    let get = SetupPacket::get_descriptor(2, 0, 0, 255);
    assert_eq!(get.to_bytes(), [0x80, 6, 0, 2, 0, 0, 255, 0]);
    assert!(get.is_in());
    let id = SetupPacket::get_device_id(0, 1, 2, 1024);
    assert_eq!(id.to_bytes(), [0xA1, 0, 0, 0, 2, 1, 0, 4]);
    for packet in [get, id] {
        assert_eq!(SetupPacket::parse(&packet.to_bytes()), Ok(packet));
        assert_eq!(SetupPacket::from_bytes(packet.to_bytes()), packet);
        assert_eq!(SETUP.encode(&packet.values()).unwrap(), packet.to_bytes());
    }
    assert_eq!(
        SetupPacket::parse(&[0; 7]),
        Err(Error::new(7, ErrorKind::Truncated))
    );
    assert_eq!(
        SetupPacket::parse(&[0; 9]),
        Err(Error::new(8, ErrorKind::Trailing))
    );
}

fn response(declared: u16, text: &str) -> Vec<u8> {
    [&declared.to_be_bytes()[..], text.as_bytes()].concat()
}

#[test]
fn the_acme_device_id() {
    let bytes = response(ACME_ID.len() as u16 + 2, ACME_ID);
    let id = parse_device_id_response(&bytes).unwrap();
    assert_eq!(id.get("mdl"), Some("Label 100"));
    // Nothing to hide: an empty set hides nothing.
    assert!(!id.serials().hides("Label 100"));
    assert_eq!(id.get("CID"), Some("Acme LabelPrinter A1"));
    assert_eq!(
        (id.pairs().len(), id.truncated, id.get("SN")),
        (5, false, None)
    );
}

#[test]
fn device_id_faults() {
    assert_eq!(parse_device_id_response(&[]), Err(IdError::TooShort));
    assert_eq!(parse_device_id_response(&[0]), Err(IdError::TooShort));
    assert_eq!(parse_device_id_response(&[0, 1]), Err(IdError::BadLength));
    assert_eq!(
        parse_device_id_response(&response(20, "no colon;")),
        Ok(parse_device_id_response(&response(20, "")).unwrap())
    );
    assert_eq!(
        parse_device_id_response(&response(11, "no colon;")),
        Err(IdError::BadText)
    );
    assert_eq!(
        parse_device_id_response(&response(6, ":v;x")),
        Err(IdError::BadText)
    );
    // A length longer than what arrived: parse what is there, and say so.
    let cut = parse_device_id_response(&response(400, "MFG:x;MD")).unwrap();
    assert!(cut.truncated && cut.get("MFG") == Some("x"));
    // Bytes past the length are ignored.
    assert_eq!(
        parse_device_id_response(&response(6, "A:b;C:d;"))
            .unwrap()
            .pairs()
            .len(),
        1
    );
    let many = "K:v;".repeat(100);
    let id = parse_device_id_response(&response(2 + 400, &many)).unwrap();
    assert!(id.truncated && id.pairs().len() == 32);
    let long = format!("A:{};", "x".repeat(3000));
    let id = parse_device_id_response(&response(3005, &long)).unwrap();
    assert!(id.truncated && id.get("A").unwrap().len() == 1022);
}

/// USB00 UC-P6: a serial number must not appear in Debug output or listings,
/// and a device cannot inject line breaks.
#[test]
fn a_canary_serial_never_appears() {
    let text = "MFG:a\nb;SN:CANARY123;SERN:CANARY456;serialnumber:CANARY789;";
    let id = parse_device_id_response(&response(text.len() as u16 + 2, text)).unwrap();
    let shown = format!("{id:?}");
    assert!(
        !shown.contains("CANARY") && shown.contains("redacted"),
        "{shown}"
    );
    assert_eq!(id.get("MFG"), Some("a\u{FFFD}b"));
    let string: Vec<u8> = "CANARY".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let descriptor = [&[2 + string.len() as u8, 3][..], &string].concat();
    let parsed = parse_string(&descriptor).unwrap();
    assert_eq!(parsed.expose(), "CANARY");
    assert_eq!(format!("{parsed:?}"), "DescriptorString([6 bytes of text])");
}

/// The unframed text parser is the framed one without its length, and every
/// spelling of a serial-number key is redacted.
#[test]
fn unframed_device_id_text() {
    let text = b"MFG:Acme;MDL:Label 100;";
    let id = usb_wire::parse_device_id_text(text, false).unwrap();
    assert_eq!(id.get("mdl"), Some("Label 100"));
    assert!(!id.truncated);
    assert!(
        usb_wire::parse_device_id_text(text, true)
            .unwrap()
            .truncated
    );
    for key in ["SN", "SER", "SERN", "S/N", "Serial", "SERIALNUMBER"] {
        assert!(usb_wire::is_serial_key(key), "{key}");
        let text = format!("{key}:ZZ9;");
        let shown = format!(
            "{:?}",
            usb_wire::parse_device_id_text(text.as_bytes(), false)
        );
        assert!(!shown.contains("ZZ9"), "{key}");
    }
}
