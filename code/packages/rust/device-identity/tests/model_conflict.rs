//! A device ID that names two different models names neither: nothing may pick
//! one of them.

use device_identity::*;

fn identity() -> DeviceIdentity {
    DeviceIdentity::new(DeviceAddress::Usb {
        bus_path: BoundedText::cut("1"),
    })
}

fn applied(id: &DeviceId1284) -> DeviceIdentity {
    let mut identity = identity();
    identity.apply_device_id(id);
    identity
}

/// Both orders, under one key and under the two spellings of it.
const DISAGREEING: [&str; 6] = [
    "MDL:QL-800;MDL:QL-810W;",
    "MDL:QL-810W;MDL:QL-800;",
    "MDL:QL-800;MODEL:QL-810W;",
    "MODEL:QL-810W;MDL:QL-800;",
    "MODEL:QL-800;model:QL-810W;",
    "MDL:;MDL:QL-800;CLS:PRINTER;MDL:QL-810W;",
];

#[test]
fn disagreeing_models_match_neither() {
    for text in DISAGREEING {
        let id = parse_device_id(text.as_bytes()).unwrap();
        let device = applied(&id);
        for candidate in ["QL-800", "QL-810W", ""] {
            assert!(!device.model_matches(candidate), "{text} {candidate}");
            assert!(
                !id.model_key.as_ref().is_some_and(|k| k.matches(candidate)),
                "{text} {candidate}"
            );
        }
        assert_eq!(id.model, None, "{text}");
        assert_eq!(device.shown_model(), None, "{text}");
    }
}

#[test]
fn a_conflict_is_reported_without_the_names() {
    for text in DISAGREEING {
        let id = parse_device_id(text.as_bytes()).unwrap();
        let device = applied(&id);
        assert!(id.model_conflict() && device.model_conflict(), "{text}");
        assert!(id.model_key.as_ref().unwrap().is_conflicting(), "{text}");
        for printed in [
            format!("{id:?}"),
            format!("{device:?}"),
            format!("{:?}", device.model_key),
        ] {
            assert!(!printed.contains("QL-8"), "{printed}");
        }
    }
}

#[test]
fn one_model_said_twice_is_not_a_conflict() {
    for text in [
        "MDL:QL-800;MDL:QL-800;",
        "MDL:QL-800;MODEL: ql-800 ;",
        "MDL:QL-800;MODEL:;",
    ] {
        let id = parse_device_id(text.as_bytes()).unwrap();
        assert!(!id.model_conflict(), "{text}");
        assert!(applied(&id).model_matches("QL-800"), "{text}");
    }
}

#[test]
fn a_conflict_replaces_an_older_model_and_a_later_clear_id_recovers() {
    let mut device = applied(&parse_device_id(b"MDL:QL-800;").unwrap());
    device.apply_device_id(&parse_device_id(b"MDL:QL-800;MDL:QL-810W;").unwrap());
    assert!(device.model_conflict());
    assert_eq!(device.shown_model(), None);
    assert!(!device.model_matches("QL-800"));
    // A name put there by hand does not overrule the device's own conflict.
    device.model = Some(BoundedText::cut("QL-800"));
    assert!(!device.model_matches("QL-800"));
    // An ID without a model changes nothing; one with a clear model does.
    device.apply_device_id(&parse_device_id(b"CLS:PRINTER;").unwrap());
    assert!(device.model_conflict());
    device.apply_device_id(&parse_device_id(b"MDL:QL-810W;").unwrap());
    assert!(!device.model_conflict() && device.model_matches("QL-810W"));
}

#[test]
fn a_cut_second_model_conflicts_only_if_it_cannot_be_the_first() {
    for (text, conflict) in [
        ("MDL:QL-800;MDL:ql-8", false),
        ("MDL:QL-800;MDL:QL-81", true),
        ("MDL:QL-800;MODEL:QL-8000", true),
        ("MDL:QL-800;MDL:QL-810W;CLS:PRIN", true),
    ] {
        let id = parse_truncated_device_id(text.as_bytes()).unwrap();
        assert_eq!(id.model_conflict(), conflict, "{text}");
        assert_eq!(applied(&id).model_matches("QL-800"), !conflict, "{text}");
    }
    // A lone cut model pair still makes no key.
    let id = parse_truncated_device_id(b"MDL:QL-80").unwrap();
    assert!(id.model_key.is_none() && !id.model_conflict());
}

/// An empty value names nothing, so it must not stand in front of one that
/// does.
#[test]
fn an_empty_model_value_does_not_hide_a_later_one() {
    for text in [
        "MDL:;MDL:QL-810W;",
        "MDL:;MODEL:QL-810W;",
        "MDL: ;MDL:QL-810W;",
        "MDL:QL-810W;MDL:;",
        "MODEL:QL-810W;MDL:;",
        "MDL:QL-810W;MDL: ;",
        "MODEL:;MDL:QL-810W;",
    ] {
        let id = parse_device_id(text.as_bytes()).unwrap();
        assert!(!id.model_conflict(), "{text}");
        assert_eq!(id.model.as_deref(), Some("QL-810W"), "{text}");
        let device = applied(&id);
        assert!(device.model_matches("QL-810W"), "{text}");
        assert!(!device.model_matches("QL-800"), "{text}");
    }
    // Nothing named at all: no model and no key.
    let id = parse_device_id(b"MDL:;MODEL: ;").unwrap();
    assert!(id.model.is_none() && id.model_key.is_none());
}
