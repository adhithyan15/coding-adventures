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
