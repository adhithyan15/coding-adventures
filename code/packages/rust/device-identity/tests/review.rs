//! Regressions from the security review (issue #22782). All text is made up.

use device_identity::*;

fn framed(text: &[u8], announced: usize) -> Vec<u8> {
    let mut response = u16::try_from(announced + 2).unwrap().to_be_bytes().to_vec();
    response.extend_from_slice(text);
    response
}

fn identity() -> DeviceIdentity {
    DeviceIdentity::new(DeviceAddress::Usb {
        bus_path: BoundedText::cut("1"),
    })
}

/// The make, model and command sets an identity holds after `id`, having held
/// `model` before.
fn typed(held: Option<&str>, id: &DeviceId1284) -> String {
    let mut identity = identity();
    identity.model = held.map(BoundedText::cut);
    identity.apply_device_id(id);
    identity
        .make
        .iter()
        .chain(&identity.model)
        .chain(&identity.command_sets)
        .map(|t| t.as_str())
        .collect::<Vec<_>>()
        .join("|")
}

// An announced length that does not match what arrived is a cut.

#[test]
fn a_short_announced_length_is_a_cut() {
    let full = b"MDL:Box TEST0001;SN:TEST0001;";
    for short in 1..10 {
        let id = parse_device_id_response(&framed(full, full.len() - short)).unwrap();
        assert!(id.truncated, "{short}");
        assert_eq!(typed(None, &id), "", "{short}");
        // Only a whole serial is taken.
        if let Some(serial) = &id.serial {
            assert_eq!(serial.expose(), "TEST0001", "{short}");
        }
    }
    // Two units cut alike give no fingerprint, rather than one between them.
    for full in [b"SN:TEST0001;", b"SN:TEST0002;"] {
        let id = parse_device_id_response(&framed(full, full.len() - 3)).unwrap();
        assert!(id.serial.is_none());
    }
}

#[test]
fn a_long_announced_length_is_a_cut_and_an_exact_one_is_not() {
    let text = b"MDL:Label;SN:TEST0001;";
    let id = parse_device_id_response(&framed(text, text.len() + 5)).unwrap();
    assert!(id.truncated && id.serial.is_none());
    let id = parse_device_id_response(&framed(text, text.len())).unwrap();
    assert!(!id.truncated && id.serial.is_some());
    // A zero-filled transfer buffer is padding, not lost text.
    let mut response = framed(text, text.len());
    response.extend_from_slice(&[0; 16]);
    let id = parse_device_id_response(&response).unwrap();
    assert!(!id.truncated);
    assert_eq!(id.model.as_deref(), Some("Label"));
}

#[test]
fn a_bad_frame_is_refused() {
    assert_eq!(parse_device_id_response(b"\0"), Err(IdError::Malformed));
    assert_eq!(parse_device_id_response(b"\0\x01"), Err(IdError::Malformed));
    assert_eq!(
        parse_device_id_response(&framed(b"junk", 4)),
        Err(IdError::Malformed)
    );
    assert_eq!(
        parse_device_id_response(&vec![b';'; MAX_DEVICE_ID_BYTES + 3]),
        Err(IdError::TooLong)
    );
}

// What one ID reveals is applied to text the identity already held.

#[test]
fn held_text_is_checked_against_every_value_of_the_new_id() {
    for text in ["SN:TEST0001;SER:ZZQA77;", "XID:ZZQA77;"] {
        let id = parse_device_id(text.as_bytes()).unwrap();
        assert_eq!(typed(Some("Box ZZQA77"), &id), "", "{text}");
    }
}

// A cut value under an unknown key counts from its first character.

#[test]
fn a_cut_unknown_value_still_withholds() {
    for text in [
        "MDL:Box QZXWVKJH;XID:QZX",
        "MDL:Box QZXWVKJH;XID:Q",
        "MDL:Box QZXWVKJH;XID:",
        "MDL:Box QZXWVKJH;SN:",
    ] {
        let id = parse_truncated_device_id(text.as_bytes()).unwrap();
        assert!(id.model.is_none(), "{text}");
        assert_eq!(typed(Some("Box QZXWVKJH"), &id), "", "{text}");
    }
}

// The end of a serial, and compatibility spellings of it.

#[test]
fn the_end_of_a_serial_and_full_width_copies_are_withheld() {
    for text in [
        "MDL:Box 0001;SN:TEST0001;",
        "MDL:Box \u{ff34}\u{ff25}\u{ff33}\u{ff34}\u{ff10}\u{ff10}01;SN:TEST0001;",
        "MDL:Box TEST0001;SN:\u{ff34}\u{ff25}\u{ff33}\u{ff34}0001;",
        "MDL:Box TEST0001;\u{ff33}\u{ff2e}:TEST0001;",
        "MDL:Box \u{1d413}\u{1d404}\u{1d412}\u{1d413}\u{1d7ce}\u{1d7ce}\u{2070}\u{2081};SN:TEST0001;",
    ] {
        let id = parse_device_id(text.as_bytes()).unwrap();
        assert!(id.model.is_none(), "{text}");
        assert_eq!(typed(Some("Box 0001"), &id), "", "{text}");
    }
}

#[test]
fn many_serial_endings_withhold_everything() {
    let many: String = (0..40).map(|i| format!("SN:A{};", 1000 + i)).collect();
    let id = parse_device_id(format!("MDL:Label;{many}").as_bytes()).unwrap();
    assert!(id.model.is_none());
}

#[test]
fn every_compatibility_form_is_compared_as_plain() {
    // Small mathematical letters, then superscript, subscript and circled
    // digits, each standing for part of the serial.
    for (serial, copy) in [
        ("wxyz", "\u{ff57}\u{ff58}\u{ff59}\u{ff5a}"),
        ("abcz", "\u{1d41a}\u{1d41b}\u{1d41c}\u{1d433}"),
        ("1234", "\u{b9}\u{b2}\u{b3}\u{2074}"),
        ("5670", "\u{2075}\u{2076}\u{2077}\u{2080}"),
        ("8912", "\u{2088}\u{2089}\u{2460}\u{2461}"),
    ] {
        let text = format!("MDL:Box {copy};SN:{serial};");
        let id = parse_device_id(text.as_bytes()).unwrap();
        assert!(id.model.is_none(), "{serial}");
    }
}

#[test]
fn a_full_width_delimiter_does_not_split_a_value() {
    for text in [
        "MDL:Box ABCDEFGH;XID:AB\u{ff1b}CDEFGH;",
        "MDL:Box VKJH;SN:ZQ\u{ff1b}XWVKJH;",
        "MDL:Box EFGH;SN:AB\u{ff1b}CDEFGH;",
    ] {
        let id = parse_device_id(text.as_bytes()).unwrap();
        assert!(id.model.is_none(), "{text}");
    }
}

#[test]
fn a_cut_inside_a_key_is_truncation_not_damage() {
    let full = b"MDL:Box TEST0001;CLS:x;SN:TEST0001;";
    let at = b"MDL:Box TEST0001;CLS:x;S".len();
    let id = parse_device_id_response(&framed(full, at)).unwrap();
    assert!(id.truncated && id.serial.is_none());
    // The whole serial, past the announced end, is still looked for.
    assert!(id.model.is_none());
    // A length that cannot count itself is still refused.
    assert_eq!(
        parse_device_id_response(b"\0\0MDL:x;"),
        Err(IdError::Malformed)
    );
}
