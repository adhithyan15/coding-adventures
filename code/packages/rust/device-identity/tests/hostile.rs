//! Hostile device-ID strings.

use device_identity::*;

#[test]
fn a_typical_printer_string() {
    let id =
        parse_device_id(b"MFG:Acme;CMD:ACME-RASTER;MDL:LP-800;CLS:PRINTER;CID:Acme Label Printer;")
            .unwrap();
    assert_eq!(id.manufacturer.as_deref(), Some("Acme"));
    assert_eq!(id.model.as_deref(), Some("LP-800"));
    assert_eq!(id.command_sets, ["ACME-RASTER"]);
    assert_eq!(id.fields.len(), 5);
}

#[test]
fn long_aliases_and_missing_fields() {
    let id = parse_device_id(b"MANUFACTURER:A;MODEL:B;COMMAND SET:x, y,,;").unwrap();
    assert_eq!(id.manufacturer.as_deref(), Some("A"));
    assert_eq!(id.model.as_deref(), Some("B"));
    assert_eq!(id.command_sets, ["x", "y"]);
    let empty = parse_device_id(b";;;").unwrap();
    let mut identity = DeviceIdentity::new(DeviceAddress::Net {
        host: BoundedText::cut("h"),
        port: 9100,
    });
    let before = identity.clone();
    identity.apply_device_id(&empty);
    assert_eq!(identity, before);
    assert_eq!(identity.mode, DeviceMode::Unknown);
}

#[test]
fn refused_and_truncated_inputs() {
    assert_eq!(parse_device_id(&vec![b'a'; 65_536]), Err(IdError::TooLong));
    assert_eq!(parse_device_id(b"noseparator"), Err(IdError::Malformed));
    assert_eq!(parse_device_id(b":value;"), Err(IdError::Malformed));
    let many: String = (0..33).map(|i| format!("K{i}:v;")).collect();
    let id = parse_device_id(many.as_bytes()).unwrap();
    assert!(id.truncated && id.fields.len() == 32);
    let long = format!("MDL:{};", "m".repeat(4000));
    assert!(parse_device_id(long.as_bytes()).unwrap().truncated);
}

#[test]
fn control_bytes_and_non_utf8_cannot_reach_an_identity() {
    let id = parse_device_id(b"MDL:a\x1b[2J\nb\xff;").unwrap();
    let mut identity = DeviceIdentity::new(DeviceAddress::Serial {
        port: BoundedText::cut("p"),
    });
    identity.apply_device_id(&id);
    let model = identity.model.unwrap();
    assert!(!model.as_str().chars().any(char::is_control));
}

#[test]
fn the_first_serial_wins_and_a_long_one_is_cut() {
    let text = format!("SN:{};SER:second;", "7".repeat(500));
    let id = parse_device_id(text.as_bytes()).unwrap();
    assert_eq!(id.serial.unwrap().expose().len(), MAX_TEXT_BYTES);
}

#[test]
fn text_errors() {
    assert_eq!(BoundedText::new(&"x".repeat(129)), Err(TextError::TooLong));
    assert_eq!(BoundedText::new("a\0"), Err(TextError::ControlCharacter));
}

#[test]
fn duplicate_keys_the_first_wins_and_no_fallback_past_a_withheld_one() {
    let id = parse_device_id(b"MDL:A;MDL:B;mdl:C;SN:TEST0001;SN:TEST0002;").unwrap();
    // Disagreeing models name none (see `model_conflict.rs`).
    assert!(id.model_conflict() && id.model.is_none());
    assert_eq!(id.serial.unwrap().expose(), "TEST0001");
    let id = parse_device_id(b"MFG:Box TEST0002;MANUFACTURER:B;SN:TEST0001;SN:TEST0002;").unwrap();
    assert_eq!(id.manufacturer, None);
}

#[test]
fn lookalike_and_spaced_out_spellings() {
    // Fullwidth and zero-width spellings of a serial key are unknown keys or
    // the same key; either way the value goes nowhere else.
    for key in ["\u{ff33}\u{ff2e}", "S\u{200b}N", "s\u{2060}n", "N\u{ba}"] {
        let text = format!("{key}:TEST0001;MDL:Box TEST0001;");
        let id = parse_device_id(text.as_bytes()).unwrap();
        assert_eq!(id.model, None, "{key:?}");
    }
    // Zero-width characters inside the copy do not hide it.
    let id = parse_device_id("SN:TEST0001;MDL:T\u{200b}ES-T 0001;".as_bytes()).unwrap();
    assert_eq!(id.model, None);
}

#[test]
fn more_serials_than_are_remembered_withholds_everything() {
    let many: String = (0..40)
        .map(|i| format!("SN{}:{:04}X;", "", 1000 + i * 7))
        .collect();
    let id = parse_device_id(format!("MDL:Label;{many}").as_bytes()).unwrap();
    assert_eq!(id.model, None);
}

#[test]
fn huge_hand_filled_values_are_cut_or_dropped() {
    let mut id = parse_device_id(b"").unwrap();
    id.manufacturer = Some("\u{1}".repeat(10_000));
    id.model = Some("m".repeat(10_000));
    id.command_sets = vec!["c".into(); 100];
    let mut identity = DeviceIdentity::new(DeviceAddress::Ble {
        id: BoundedText::cut("b"),
    });
    identity.command_sets = vec![BoundedText::cut("z"); 100];
    identity.apply_device_id(&id);
    assert_eq!(identity.make, None);
    assert_eq!(identity.model.unwrap().as_str().len(), MAX_TEXT_BYTES);
    assert_eq!(identity.command_sets.len(), MAX_COMMAND_SETS);
}

#[test]
fn unknown_values_match_whole_and_too_many_withhold_everything() {
    // Sharing four characters with an unknown value is not enough to hide.
    let id = parse_device_id(b"STA:Labelled;MDL:Label;").unwrap();
    assert_eq!(id.model.as_deref(), Some("Label"));
    // More distinct unknown values than are remembered.
    let many: String = (0..33).map(|i| format!("Z{i}:val{i:02};")).collect();
    let id = parse_device_id(format!("MDL:Label;{many}").as_bytes()).unwrap();
    assert_eq!(id.model, None);
}
