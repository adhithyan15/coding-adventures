//! `admit_name`: may a device's own words be shown, given its device ID?

use device_identity::{admit_name, BoundedText};

const SERIAL: &str = "ZQXJ48213977";

fn shown(id: &[u8], name: &str) -> Option<String> {
    let id = (!id.is_empty()).then_some(id);
    admit_name(id, name).map(|t| t.as_str().to_string())
}

/// `text` behind a length header that says `length`.
fn framed(length: u16, text: &str) -> Vec<u8> {
    [&length.to_be_bytes()[..], text.as_bytes()].concat()
}

fn utf16(text: &str, little: bool) -> Vec<u8> {
    text.encode_utf16()
        .flat_map(|u| match little {
            true => u.to_le_bytes(),
            false => u.to_be_bytes(),
        })
        .collect()
}

#[test]
fn a_name_that_may_identify_the_unit_is_refused() {
    let id = format!("SN:{SERIAL};");
    let wide_key = format!("ＳＮ:{SERIAL};");
    let ids: [Vec<u8>; 9] = [
        id.clone().into_bytes(),
        wide_key.into_bytes(),
        "SN:ＺＱＸＪ４８２１３９７７;".into(),
        format!("SNO:{SERIAL};").into_bytes(),
        utf16(&id, true),
        utf16(&id, false),
        framed(2 + id.len() as u16, &id),
        // Length bytes that are letters glue themselves to the first key.
        framed(0x4142, &id),
        // Refused by the parser, and still hidden.
        format!("junk;SN:{SERIAL}").into_bytes(),
    ];
    for device_id in &ids {
        for name in [
            format!("Box {SERIAL}"),
            "Box ＺＱＸＪ４８２１３９７７".into(),
        ] {
            assert_eq!(shown(device_id, &name), None, "{device_id:?} {name}");
        }
    }
}

#[test]
fn a_tail_or_a_cut_copy_of_the_serial_is_refused() {
    let id = format!("SN:{SERIAL};");
    for device_id in [
        id.clone().into_bytes(),
        framed(2 + id.len() as u16, &id),
        framed(0x0041, &id),
        framed(0x4142, &id),
        format!("\0{id}").into_bytes(),
    ] {
        assert_eq!(shown(&device_id, "Box 3977"), None, "{device_id:?}");
        assert_eq!(shown(&device_id, "Box ZQXJ"), None, "{device_id:?}");
    }
    // The transfer stopped two characters into the serial.
    for device_id in [b"SN:ZQ".to_vec(), framed(40, "MDL:Box;SN:ZQ")] {
        assert_eq!(shown(&device_id, "Box ZQ"), None, "{device_id:?}");
    }
    // Stopped right after the key: any name may be the rest of it.
    assert_eq!(shown(b"MDL:Box;SN:", "Box"), None);
}

#[test]
fn with_no_id_a_serial_shaped_word_is_still_refused() {
    assert_eq!(shown(b"", &format!("Box SN {SERIAL}")), None);
    assert_eq!(shown(b"", "Box LP-800").as_deref(), Some("Box LP-800"));
}

/// A plain name stays, whatever the length bytes look like.
#[test]
fn an_ordinary_name_is_admitted() {
    let id = format!("MFG:Maker;MDL:LP-800;SN:{SERIAL};");
    for length in [2 + id.len() as u16, 0x0041, 0x0030] {
        let device_id = framed(length.max(2 + id.len() as u16), &id);
        assert_eq!(shown(&device_id, "Maker").as_deref(), Some("Maker"));
        assert_eq!(shown(&device_id, "LP-800").as_deref(), Some("LP-800"));
    }
    // Exactly 'A' as the low length byte.
    let id = format!("MFG:Maker;SN:{SERIAL};DES:{};", "x".repeat(32));
    assert_eq!(2 + id.len(), 0x41);
    assert_eq!(shown(&framed(0x41, &id), "Maker").as_deref(), Some("Maker"));
    assert_eq!(shown(id.as_bytes(), "Maker").as_deref(), Some("Maker"));
    assert_eq!(shown(b"", "   \u{200b}").as_deref(), Some("   "));
    assert_eq!(shown(b"", "\u{200b}"), None);
}

#[test]
fn invisible_characters_are_cut_out() {
    for c in ['\u{34f}', '\u{206a}', '\u{206f}', '\u{3164}'] {
        let text = format!("a{c}b");
        assert_eq!(BoundedText::cut(&text).as_str(), "ab", "{c:?}");
        assert!(BoundedText::new(&text).is_err(), "{c:?}");
    }
}

/// Values that no shape rule would catch.
#[test]
fn a_value_of_letters_alone_is_refused_by_what_the_id_says() {
    // An unknown key, matched whole.
    assert_eq!(shown(b"SNO:ZQXJKWVM;", "Box ZQXJKWVM"), None);
    // A serial key's ending.
    assert_eq!(shown(b"SN:ZQXJKWVM;", "Box KWVM"), None);
    // The header announced more than arrived, so the last pair may be cut,
    // although a `;` closes it.
    assert_eq!(shown(&framed(100, "MDL:Box;REV:ZQ;"), "Box ZQ"), None);
    assert_eq!(
        shown(&framed(17, "MDL:Box;REV:ZQ;"), "Box ZQ").as_deref(),
        Some("Box ZQ")
    );
}
