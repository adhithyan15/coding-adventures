//! Devices that lie, shout or flood. Nothing here may panic, choose a dialect
//! it should not, or print what a device said about itself.

use brother_ql_raster::{encode_status, idle_status, USB_PRODUCT_PRINTER, USB_VENDOR};
use printer_probe::testing::{Answer, FakeStatusPort};
use printer_probe::*;

use device_identity::BoundedText;

const SERIAL: &str = "ZQ9FAKE01";

fn face(class: u8, subclass: u8) -> Interface {
    Interface {
        class,
        subclass,
        protocol: 2,
    }
}

fn printer() -> UsbFacts {
    UsbFacts {
        vendor: USB_VENDOR,
        product: USB_PRODUCT_PRINTER,
        interfaces: vec![face(CLASS_PRINTER, 1)],
        ..UsbFacts::default()
    }
}

fn with_id(id: impl Into<Vec<u8>>) -> UsbFacts {
    UsbFacts {
        device_id: Some(DeviceIdBytes::new(id.into())),
        ..printer()
    }
}

#[test]
fn a_thousand_interfaces_and_a_thousand_devices() {
    let mut many = printer();
    many.interfaces = vec![face(3, 0); 1000];
    many.interfaces.push(face(CLASS_PRINTER, 1));
    assert!(probe(&[many]).can_print);
    let hubs = UsbFacts {
        class: CLASS_HUB,
        ..UsbFacts::default()
    };
    assert_eq!(probe(&vec![hubs; 1000]).kind, Kind::None);
    let crowd = vec![printer(); 1000];
    assert_eq!(probe(&crowd).kind, Kind::Several { count: 1000 });
    let mut port = FakeStatusPort::default();
    probe_asking(&crowd, &mut port);
    assert!(port.asked.is_empty());
}

#[test]
fn a_printer_class_that_is_not_the_printer_protocol_family() {
    let mut d = printer();
    d.interfaces = vec![face(CLASS_PRINTER, 2)];
    let r = probe(&[d]);
    assert_eq!(
        r.kind,
        Kind::NeedsAttention {
            model: "QL-800",
            problems: vec![Problem::NoPrinterInterface]
        }
    );
    assert_eq!(r.advice, [Advice::Fix(Problem::NoPrinterInterface)]);
    assert_eq!(Problem::NoPrinterInterface.code(), "no_printer_interface");
}

#[test]
fn both_faces_at_once_are_refused() {
    let mut d = printer();
    d.interfaces.push(face(CLASS_MASS_STORAGE, 6));
    for product in [USB_PRODUCT_PRINTER, 0x209E] {
        d.product = product;
        let r = probe(&[d.clone()]);
        assert!(matches!(
            r.kind,
            Kind::Unsupported {
                why: Why::Conflicting,
                ..
            }
        ));
        assert_eq!(r.advice[0], Advice::Conflicting);
        assert!(!r.can_print);
    }
}

#[test]
fn device_ids_at_and_past_every_edge() {
    // Framed, with lengths that lie either way: the model is still compared
    // only when its pair is whole.
    // Framed, with lengths that lie either way.
    let text = b"MFG:Maker;MDL:QL-800;";
    let framed = |announced: usize| {
        let mut id = (announced as u16).to_be_bytes().to_vec();
        id.extend(text);
        with_id(id)
    };
    assert!(probe(&[framed(text.len() + 2)]).can_print);
    // Cut inside or before the model: the cut name is not believed.
    for announced in [2, 12, text.len() - 1, 4_000] {
        assert!(!probe(&[framed(announced)]).can_print, "{announced}");
    }
    for id in [
        vec![b';'; 70_000],
        [b"MDL:".to_vec(), vec![b'A'; 65_000]].concat(),
        vec![0, 0, 1],
        vec![0, 1, b'x'],
        vec![0x1F, 0xFF],
    ] {
        assert!(!probe(&[with_id(id)]).can_print);
    }
}

#[test]
fn a_very_long_model_name_still_disagrees() {
    let id = [b"MDL:QL-800".to_vec(), vec![b'x'; 5_000], b";".to_vec()].concat();
    assert!(!probe(&[with_id(id)]).can_print);
}

#[test]
fn what_a_device_says_about_itself_is_never_printed() {
    let odd = "Model-Text-Xyzzy";
    let id = format!("MFG:Maker;MDL:{odd} {SERIAL};SN:{SERIAL};");
    let d = UsbFacts {
        vendor: 2,
        manufacturer: Some(BoundedText::cut("Maker")),
        name: Some(BoundedText::cut(&format!("{odd} {SERIAL}"))),
        device_id: Some(DeviceIdBytes::new(id.into_bytes())),
        interfaces: vec![face(CLASS_PRINTER, 1)],
        ..UsbFacts::default()
    };
    let mut port = FakeStatusPort::default();
    let r = probe_asking(core::slice::from_ref(&d), &mut port);
    for shown in [format!("{r:?}"), format!("{d:?}")] {
        assert!(!shown.contains(SERIAL) && !shown.contains(odd), "{shown}");
    }
}

#[test]
fn a_serial_split_between_two_names_is_not_joined_up() {
    let d = UsbFacts {
        vendor: 2,
        interfaces: vec![face(CLASS_PRINTER, 1)],
        manufacturer: Some(BoundedText::cut("ZQ9FA")),
        name: Some(BoundedText::cut("KE01")),
        device_id: Some(DeviceIdBytes::new(format!("SN:{SERIAL};").into_bytes())),
        ..UsbFacts::default()
    };
    let r = probe(&[d]);
    let joined = r.advice.iter().any(|a| {
        matches!(a, Advice::UnknownPrinter { name: Some(n) }
            if n.as_str().replace(' ', "").contains(SERIAL))
    });
    assert!(!joined, "{:?}", r.advice);
}

#[test]
fn a_flood_for_a_reply() {
    let whole = encode_status(&idle_status(62)).to_vec();
    let flood = whole.repeat(10_000);
    let mut port = FakeStatusPort::answering([Answer::Reply(flood)]);
    assert!(!probe_asking(&[printer()], &mut port).can_print);
}
