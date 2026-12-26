//! Regressions from the security review. Every serial number is made up.

use brother_ql_raster::{
    encode_status, idle_status, Notification, Phase, StatusKind, USB_PRODUCT_PRINTER, USB_VENDOR,
};
use printer_probe::*;

fn face(class: u8) -> Interface {
    Interface {
        class,
        subclass: 1,
        protocol: 2,
    }
}

fn printer() -> UsbFacts {
    UsbFacts {
        vendor: USB_VENDOR,
        product: USB_PRODUCT_PRINTER,
        interfaces: vec![face(CLASS_PRINTER)],
        ..UsbFacts::default()
    }
}

fn with_id(product: u16, id: &[u8]) -> UsbFacts {
    UsbFacts {
        product,
        device_id: Some(DeviceIdBytes::new(id.to_vec())),
        ..printer()
    }
}

fn refused_as_conflicting(d: UsbFacts, context: &str) {
    let report = probe(&[d]);
    assert!(!report.can_print, "{context}");
    assert!(
        matches!(
            report.kind,
            Kind::Unsupported {
                why: Why::Conflicting,
                ..
            }
        ),
        "{context}: {:?}",
        report.kind
    );
}

/// A frame the printer sends on its own says nothing about its state now.
#[test]
fn only_a_reply_to_the_request_counts() {
    for (kind, notification) in [
        (StatusKind::Completed, Notification::None),
        (StatusKind::PhaseChange, Notification::None),
        (StatusKind::Notification, Notification::CoolingStarted),
        (StatusKind::Error, Notification::None),
        (StatusKind::TurnedOff, Notification::None),
        (StatusKind::Other(0xFF), Notification::None),
    ] {
        let mut status = idle_status(62);
        status.kind = kind;
        status.notification = notification;
        status.phase = Phase::Receiving;
        let d = UsbFacts {
            status: Some(StatusBytes::new(encode_status(&status).to_vec())),
            ..printer()
        };
        let report = probe(&[d]);
        assert!(!report.can_print, "{kind:?}");
        assert!(
            matches!(&report.kind, Kind::NeedsAttention { problems, .. }
                if *problems == [Problem::NoReply]),
            "{kind:?}: {:?}",
            report.kind
        );
    }
}

/// A printer and a disk at once, even when only the device ID tells the model.
#[test]
fn both_faces_refuse_a_model_known_by_name() {
    let mut d = with_id(0x1234, b"MDL:QL-800;");
    d.interfaces = vec![face(CLASS_PRINTER), face(CLASS_MASS_STORAGE)];
    refused_as_conflicting(d, "0x1234 with both faces");
}

#[test]
fn two_model_names_refuse_in_both_orders() {
    for id in [
        &b"MDL:QL-800;MDL:QL-810W;"[..],
        b"MDL:QL-810W;MDL:QL-800;",
        b"MDL:QL-800;MODEL:QL-810W;",
        b"MODEL:QL-810W;MDL:QL-800;",
    ] {
        for product in [USB_PRODUCT_PRINTER, 0x1234] {
            refused_as_conflicting(with_id(product, id), &format!("{product:#06x}"));
        }
    }
}

/// The first two bytes of an answer may be a long length, not text.
#[test]
fn a_long_length_header_does_not_hide_the_model() {
    for id in [
        &b"\x41\x42MDL:QL-810W;"[..],
        b"\x41\x42MODEL:QL-810W;",
        b"\x41\x42MDL:QL-810W;MDL:QL-800;",
    ] {
        refused_as_conflicting(with_id(USB_PRODUCT_PRINTER, id), "long header");
    }
    // Text that starts with a key we know is text, model or not.
    let report = probe(&[with_id(USB_PRODUCT_PRINTER, b"MFG:Other;CLS:PRINTER;")]);
    assert!(report.can_print);
    // And an unknown first key before a model is read as text.
    let report = probe(&[with_id(0x1234, b"STA:x;MDL:QL-800;")]);
    assert!(report.can_print);
}

/// A host may hand over its whole zero-filled transfer buffer.
#[test]
fn a_zero_filled_buffer_is_not_a_cut_answer() {
    for text in [&b"MDL:QL-800;"[..], b"MFG:Maker;CLS:PRINTER;"] {
        let mut buffer = text.to_vec();
        buffer.resize(4096, 0);
        let report = probe(&[with_id(USB_PRODUCT_PRINTER, &buffer)]);
        assert!(report.can_print, "{:?}", report.kind);
    }
    let mut buffer = b"MDL:QL-800;".to_vec();
    buffer.resize(4096, 0);
    assert!(probe(&[with_id(0x1234, &buffer)]).can_print);
}

fn shown_name(d: UsbFacts) -> Option<String> {
    probe(&[d])
        .advice
        .into_iter()
        .find_map(|advice| match advice {
            Advice::UnknownPrinter { name: Some(name) } => Some(name.as_str().to_string()),
            _ => None,
        })
}

fn unknown() -> UsbFacts {
    UsbFacts {
        vendor: 2,
        interfaces: vec![face(CLASS_PRINTER)],
        ..UsbFacts::default()
    }
}

/// Two words that each pass may spell a serial between them: here one comes
/// from the device ID and one from the descriptors, so only the look at the
/// joined name sees both.
#[test]
fn the_joined_name_is_judged_again() {
    let d = |id: &str, name: &str| UsbFacts {
        device_id: Some(DeviceIdBytes::new(id.as_bytes().to_vec())),
        name: Some(BoundedText::cut(name)),
        ..unknown()
    };
    // Each word alone is shown.
    assert_eq!(
        shown_name(d("MFG:ZQ482;", "Rig")).as_deref(),
        Some("ZQ482 Rig")
    );
    assert_eq!(
        shown_name(d("MFG:Acme;", "1397")).as_deref(),
        Some("Acme 1397")
    );
    assert_eq!(shown_name(d("MFG:ZQ482;", "1397")), None);
}

/// A last pair that no `;` closes is possibly cut: under an unknown key its
/// value then hides words that hold it. Only the raw answer shows that.
#[test]
fn a_model_from_the_id_is_judged_against_the_raw_answer() {
    let d = UsbFacts {
        device_id: Some(DeviceIdBytes::new(b"MFG:Acme;MDL:Rig Q7;ZZ:Q7".to_vec())),
        ..unknown()
    };
    assert_eq!(shown_name(d).as_deref(), Some("Acme"));
}

/// An empty model value must not hide the other model that follows it.
#[test]
fn an_empty_model_value_does_not_hide_another_model() {
    for id in [
        &b"MDL:;MDL:QL-810W;"[..],
        b"MDL:;MODEL:QL-810W;",
        b"MDL: ;MDL:QL-810W;",
    ] {
        refused_as_conflicting(with_id(USB_PRODUCT_PRINTER, id), "empty first value");
    }
}
