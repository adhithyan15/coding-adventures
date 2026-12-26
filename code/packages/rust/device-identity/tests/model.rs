//! A model is matched with what the device said, and shown only if it may be.
//! All serial numbers are made up.

use device_identity::*;

fn applied(text: &str) -> DeviceIdentity {
    let mut identity = DeviceIdentity::new(DeviceAddress::Usb {
        bus_path: BoundedText::cut("1"),
    });
    identity.apply_device_id(&parse_device_id(text.as_bytes()).unwrap());
    identity
}

/// Real model names that the serial shape rule keeps off the screen.
#[test]
fn a_model_withheld_for_display_still_matches() {
    for model in ["ZD420-203dpi", "MF743Cdw II 2.0", "LaserJet M404-M405"] {
        let text = format!("MDL:{model};");
        let id = parse_device_id(text.as_bytes()).unwrap();
        assert!(id.model.is_none(), "{model}");
        assert!(id.model_key.as_ref().unwrap().matches(model), "{model}");
        let identity = applied(&text);
        assert_eq!(identity.shown_model(), None, "{model}");
        assert!(identity.model_matches(model), "{model}");
        let other_case = format!(" {} ", model.to_uppercase());
        assert!(identity.model_matches(&other_case), "{model}");
        assert!(!identity.model_matches("LP-800"), "{model}");
        assert!(!identity.model_matches(""), "{model}");
    }
}

#[test]
fn a_model_holding_a_serial_never_shows() {
    for text in [
        "MDL:ZQXJ48213977;",
        "MDL:Box ZQXJ48213977;SN:ZQXJ48213977;",
        "MDL:Box ZQXJKWVM;SN:ZQXJKWVM;",
    ] {
        let id = parse_device_id(text.as_bytes()).unwrap();
        let identity = applied(text);
        assert_eq!(identity.shown_model(), None, "{text}");
        for printed in [
            format!("{identity:?}"),
            format!("{id:?}"),
            format!("{:?}", identity.model_key),
        ] {
            assert!(!printed.contains("ZQXJ"), "{printed}");
        }
        assert_eq!(format!("{:?}", identity.model_key), "Some(<redacted>)");
    }
}

#[test]
fn a_new_id_replaces_the_model_shown_and_matched() {
    let mut identity = applied("MDL:LP-800;");
    assert_eq!(identity.shown_model(), Some("LP-800"));
    identity.apply_device_id(&parse_device_id(b"MDL:ZD420-203dpi;").unwrap());
    assert_eq!(identity.shown_model(), None);
    assert!(identity.model_matches("ZD420-203dpi"));
    assert!(!identity.model_matches("LP-800"));
    // An ID with no model leaves it.
    identity.apply_device_id(&parse_device_id(b"CLS:PRINTER;").unwrap());
    assert!(identity.model_matches("ZD420-203dpi"));
}

#[test]
fn a_cut_or_empty_model_matches_nothing_and_one_set_by_hand_does() {
    let cut = parse_truncated_device_id(b"MDL:LP-80").unwrap();
    assert!(cut.model_key.is_none());
    assert!(parse_device_id(b"MDL: ;").unwrap().model_key.is_none());
    let mut identity = applied("CLS:PRINTER;");
    assert!(!identity.model_matches("LP-800"));
    identity.model = Some(BoundedText::cut("LP-800"));
    assert!(identity.model_matches("lp-800"));
}
