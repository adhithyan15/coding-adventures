//! Fail-closed regressions (issue #22782). Every serial and name is made up.

use device_identity::*;

const FAKE: &str = "TEST0001";

fn identity_of(id: &DeviceId1284) -> DeviceIdentity {
    let mut identity = DeviceIdentity::new(DeviceAddress::Serial {
        port: BoundedText::cut("port-TEST0001"),
    });
    identity.apply_device_id(id);
    identity
}

fn exposed(identity: &DeviceIdentity) -> String {
    identity
        .make
        .iter()
        .chain(&identity.model)
        .chain(&identity.command_sets)
        .map(|t| t.as_str())
        .collect::<Vec<_>>()
        .join("|")
}

fn parsed(text: &str) -> DeviceId1284 {
    parse_device_id(text.as_bytes()).unwrap()
}

#[test]
fn a_value_under_an_unknown_key_is_withheld_everywhere() {
    let id = parsed(&format!("MFG:Acme;MDL:Label {FAKE};S#:{FAKE};"));
    assert!(!exposed(&identity_of(&id)).contains(FAKE));
    assert!(id.model.is_none());
    assert!(!id.fields.iter().any(|(_, v)| v.contains(FAKE)));
}

#[test]
fn a_serial_shaped_product_name_is_withheld_without_any_key() {
    let id = parsed("MFG:Acme;MDL:Label X7Q123456;CMD:A,000111222;");
    // The whole command-set list goes, not only the word in it.
    assert_eq!(exposed(&identity_of(&id)), "Acme");
    assert!(id.model.is_none());
}

#[test]
fn formatting_never_prints_device_text() {
    let id = parsed("MFG:Acme;MDL:Label;CMD:ZED;ODD:qqqq;");
    let identity = identity_of(&id);
    let shown = format!("{id:?} {identity:?} {:?}", identity.model);
    for text in ["Acme", "Label", "ZED", "qqqq", "port-", FAKE] {
        assert!(!shown.contains(text), "{text} in {shown}");
    }
}

#[test]
fn a_known_serial_is_not_readmitted_by_a_later_id() {
    let mut identity = identity_of(&parsed("SN:ABCDEF;"));
    identity.apply_device_id(&parsed("MDL:Label ABCDEF;CMD:ABCDEF;"));
    assert_eq!(exposed(&identity), "");
}

#[test]
fn a_cut_copy_of_the_serial_is_withheld() {
    // Cut by the transport inside a copy of the serial.
    let id = parse_truncated_device_id(b"SN:TEST0001;MDL:Label TEST00").unwrap();
    assert!(id.model.is_none());
    assert!(!id.fields.iter().any(|(_, v)| v.contains("TEST00")));
    // Cut by the 1024-byte limit: pad so the cap falls inside the copy.
    let head = "SN:TEST0001;CID:";
    let pad = "c".repeat(1024 - head.len() - ";MDL:Label TEST0".len());
    let id = parsed(&format!("{head}{pad};MDL:Label TEST0001;"));
    assert!(id.truncated && id.model.is_none());
    assert!(!id.fields.iter().any(|(_, v)| v.contains("TEST0")));
    // A shortened copy in a text that was not cut.
    let id = parsed("SN:TEST0001;MDL:Label TEST00;");
    assert!(id.model.is_none());
}

#[test]
fn a_cut_serial_is_not_taken_as_the_serial() {
    let id = parse_truncated_device_id(b"MDL:Label;SN:TES").unwrap();
    assert!(id.serial.is_none() && id.truncated);
}

#[test]
fn an_empty_serial_pair_does_not_hide_the_real_one() {
    let id = parsed("SN:;SER:TEST0001;");
    assert_eq!(id.serial.unwrap().expose(), FAKE);
}

#[test]
fn invisible_direction_controls_never_reach_an_identity() {
    let id = parsed("MDL:La\u{202e}bel\u{200b};");
    // The parser marks a direction override; the identity drops the rest.
    assert_eq!(exposed(&identity_of(&id)), "La\u{fffd}bel");
    assert_eq!(BoundedText::cut("La\u{202e}b\u{200b}el").as_str(), "Label");
    assert_eq!(
        BoundedText::new("a\u{2066}b"),
        Err(TextError::ControlCharacter)
    );
}
