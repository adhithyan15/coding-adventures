//! One test per row of the decision table and the model table, plus negative
//! controls: the things that must not be taken for a printer we can use.

use brother_ql_raster::{encode_status, idle_status, ErrorSet, MediaKind, Phase, QlStatus};
use device_identity::BoundedText;
use printer_probe::*;

const BROTHER: u16 = 0x04F9;
const ID: &[u8] = b"MFG:Brother;CMD:PT-CBP;MDL:QL-800;CLS:PRINTER;SN:000X9Z123456;";

fn device(vendor: u16, product: u16, class: u8) -> UsbFacts {
    UsbFacts {
        vendor,
        product,
        interfaces: vec![Interface {
            class,
            subclass: 1,
            protocol: 2,
        }],
        ..UsbFacts::default()
    }
}

fn ql800() -> UsbFacts {
    device(BROTHER, 0x209B, CLASS_PRINTER)
}

fn with_status(s: QlStatus) -> Report {
    let mut d = ql800();
    d.status = Some(StatusBytes::new(encode_status(&s).to_vec()));
    probe(&[d])
}

/// Brand-specific advice belongs only to answers about that brand.
fn no_brand(r: &Report) {
    assert!(!r.advice.iter().any(|a| matches!(
        a,
        Advice::LeaveFileMode(_) | Advice::InFileMode { .. } | Advice::Connected { .. }
    )));
}

/// The bounded device name an unsupported answer carries.
fn name_of(r: &Report) -> Option<&str> {
    r.advice.iter().find_map(|a| match a {
        Advice::NotAPrinter { name } | Advice::UnknownPrinter { name } => {
            name.as_ref().map(BoundedText::as_str)
        }
        _ => None,
    })
}

#[test]
fn nothing_attached_and_hubs() {
    let by_interface = device(1, 2, CLASS_HUB);
    let by_device = UsbFacts {
        class: CLASS_HUB,
        ..UsbFacts::default()
    };
    for list in [vec![], vec![by_interface, by_device]] {
        let r = probe(&list);
        assert_eq!(r.kind, Kind::None);
        assert_eq!((r.kind.code(), r.kind.model()), ("none", None));
        assert!(!r.can_print && r.device.is_none());
        assert_eq!(r.advice, [Advice::ConnectPrinter]);
        no_brand(&r);
    }
}

#[test]
fn ql800_without_status_may_try_but_is_not_claimed_ready() {
    let r = probe(&[ql800()]);
    assert_eq!(
        r.kind,
        Kind::Supported {
            model: "QL-800",
            dialect: DIALECT_QL,
            ready: false,
            roll_mm: None,
        }
    );
    assert_eq!(
        (r.kind.code(), r.kind.model()),
        ("supported", Some("QL-800"))
    );
    assert!(r.can_print);
    assert_eq!(r.advice, [Advice::Connected { model: "QL-800" }]);
    assert_eq!(r.device, Some(0));
}

#[test]
fn ql800_with_a_clean_status_is_ready() {
    let r = with_status(idle_status(62));
    assert!(matches!(r.kind, Kind::Supported { ready: true, .. }));
    assert!(r.can_print);
}

#[test]
fn model_from_the_device_id_when_the_product_id_is_unknown() {
    for framed in [false, true] {
        let mut d = device(BROTHER, 0x7777, CLASS_PRINTER);
        let mut id = ID.to_vec();
        if framed {
            let n = (id.len() + 2) as u16;
            id.splice(0..0, n.to_be_bytes());
            id.extend([0, 0, 0]); // the rest of the transfer buffer
        }
        d.device_id = Some(DeviceIdBytes::new(id));
        assert!(probe(&[d]).can_print, "framed={framed}");
    }
}

#[test]
fn file_transfer_mode_by_product_id_and_by_class_alone() {
    for d in [
        device(BROTHER, 0x209E, CLASS_MASS_STORAGE),
        UsbFacts {
            vendor: BROTHER,
            product: 0x209E,
            ..UsbFacts::default()
        },
    ] {
        let r = probe(&[d]);
        assert_eq!(
            r.kind,
            Kind::WrongMode {
                model: "QL-800",
                mode: Mode::FileTransfer
            }
        );
        assert_eq!(
            (r.kind.code(), r.kind.model()),
            ("wrong_mode", Some("QL-800"))
        );
        assert!(!r.can_print);
        assert_eq!(
            r.advice,
            [
                Advice::InFileMode {
                    model: Some("QL-800")
                },
                Advice::LeaveFileMode(FileModeStep::HoldEditorLiteButton),
                Advice::LeaveFileMode(FileModeStep::Reconnect),
            ]
        );
    }
    // A product id nobody has told us about.
    let r = probe(&[device(BROTHER, 0x20FF, CLASS_MASS_STORAGE)]);
    assert_eq!(r.kind.model(), Some("unknown"));
    assert_eq!(
        r.advice,
        [
            Advice::InFileMode { model: None },
            Advice::LeaveFileMode(FileModeStep::TurnOffFileMode),
            Advice::LeaveFileMode(FileModeStep::Reconnect),
        ]
    );
    // A model known by its printer id, showing a disk.
    let r = probe(&[device(BROTHER, 0x209C, CLASS_MASS_STORAGE)]);
    assert_eq!(r.kind.model(), Some("QL-810W"));
}

#[test]
fn every_model_row() {
    let rows: Vec<_> = MODELS
        .iter()
        .map(|m| {
            (
                m.name,
                m.printer_product,
                m.storage_product,
                m.verified,
                m.printable,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("QL-800", 0x209B, Some(0x209E), true, true),
            ("QL-810W", 0x209C, None, false, false),
            ("QL-820NWB", 0x209D, None, false, false),
        ]
    );
    for m in MODELS {
        let r = probe(&[device(BROTHER, m.printer_product, CLASS_PRINTER)]);
        assert_eq!(r.can_print, m.printable, "{}", m.name);
        if !m.printable {
            assert!(matches!(
                r.kind,
                Kind::Unsupported {
                    why: Why::NotYetSupported,
                    ..
                }
            ));
            assert_eq!(
                r.advice,
                [
                    Advice::NotYetSupported { model: m.name },
                    Advice::UseSupported {
                        models: vec!["QL-800"]
                    },
                ]
            );
        }
    }
}

#[test]
fn every_problem_a_status_can_report() {
    let base = idle_status(62);
    let bit = |n: u16| QlStatus {
        errors: ErrorSet(1 << n),
        ..base
    };
    let mut die_cut = idle_status(62);
    die_cut.media.as_mut().unwrap().kind = MediaKind::DieCut;
    die_cut.raw[11] = 0x0B;
    let cases = [
        (bit(0), Problem::NoMedia),
        (bit(1), Problem::EndOfMedia),
        (bit(2), Problem::CutterJam),
        (bit(3), Problem::PrinterError),
        (bit(4), Problem::PrinterInUse),
        (bit(5), Problem::PrinterError),
        (bit(8), Problem::ReplaceMedia),
        (bit(12), Problem::CoverOpen),
        (bit(14), Problem::MediaCannotBeFed),
        (bit(15), Problem::PrinterError),
        (idle_status(0), Problem::NoMedia),
        (idle_status(63), Problem::WrongMedia),
        (die_cut, Problem::WrongMedia),
        (
            QlStatus {
                phase: Phase::Printing,
                ..base
            },
            Problem::StillPrinting,
        ),
    ];
    for (status, want) in cases {
        let r = with_status(status);
        assert_eq!(
            r.kind,
            Kind::NeedsAttention {
                model: "QL-800",
                problems: vec![want]
            }
        );
        assert_eq!(
            (r.kind.code(), r.kind.model()),
            ("needs_attention", Some("QL-800"))
        );
        assert!(!r.can_print);
        assert_eq!(r.advice, [Advice::Fix(want)]);
    }
}

#[test]
fn a_truncated_or_alien_status_blocks_printing() {
    let good = encode_status(&idle_status(62));
    for bad in [&good[..31], &good[..0], &[0u8; 32][..]] {
        let mut d = ql800();
        d.status = Some(StatusBytes::new(bad));
        let r = probe(&[d]);
        assert!(
            matches!(&r.kind, Kind::NeedsAttention { problems, .. } if problems == &[Problem::NoReply])
        );
        assert!(!r.can_print);
    }
}

#[test]
fn unknown_printers_are_named_and_refused() {
    // A foreign maker claiming our model name is still not ours.
    let mut d = device(0x1234, 0x209B, CLASS_PRINTER);
    d.device_id = Some(DeviceIdBytes::new(ID));
    let r = probe(&[d]);
    assert_eq!(r.kind.code(), "unsupported");
    assert!(matches!(
        r.kind,
        Kind::Unsupported {
            why: Why::UnknownPrinter,
            vendor: 0x1234,
            ..
        }
    ));
    assert!(!r.can_print);
    assert_eq!(name_of(&r), Some("Brother QL-800"));

    // A Brother printer of an unknown model; descriptor strings are used.
    let mut d = device(BROTHER, 0x0001, CLASS_PRINTER);
    d.manufacturer = Some(BoundedText::cut("Brother"));
    d.name = Some(BoundedText::cut("HL-L2350"));
    let r = probe(&[d]);
    assert_eq!(name_of(&r), Some("Brother HL-L2350"));
    assert!(!r.can_print);

    // Nothing but numbers.
    let r = probe(&[device(2, 3, CLASS_PRINTER)]);
    assert_eq!(name_of(&r), None);
    no_brand(&r);
}

#[test]
fn other_devices_are_not_printers() {
    for d in [
        device(1, 2, 3),
        device(1, 2, CLASS_MASS_STORAGE),
        device(BROTHER, 0x0001, 3),
    ] {
        let r = probe(&[d]);
        assert!(matches!(
            r.kind,
            Kind::Unsupported {
                why: Why::NotAPrinter,
                ..
            }
        ));
        assert!(!r.can_print);
        no_brand(&r);
    }
}

#[test]
fn a_device_id_that_cannot_be_read_stops_our_printer() {
    for bad in [&b"not an id"[..], &[0, 1], &[0, 99, b'M'], &[0xff; 40]] {
        let mut d = device(2, 3, CLASS_PRINTER);
        d.device_id = Some(DeviceIdBytes::new(bad));
        let r = probe(&[d]);
        assert!(matches!(
            r.kind,
            Kind::Unsupported {
                why: Why::UnknownPrinter,
                ..
            }
        ));
        let mut q = ql800();
        q.device_id = Some(DeviceIdBytes::new(bad));
        let r = probe(&[q]);
        assert!(!r.can_print, "{bad:?}");
        assert_eq!(r.advice[0], Advice::Conflicting);
    }
    // Nothing at all is not an ID.
    for none in [&b""[..], &[0; 64]] {
        let mut q = ql800();
        q.device_id = Some(DeviceIdBytes::new(none));
        assert!(probe(&[q]).can_print);
    }
}

#[test]
fn a_serial_number_never_comes_out() {
    let mut d = device(2, 3, CLASS_PRINTER);
    d.device_id = Some(DeviceIdBytes::new(
        b"MFG:Acme;MDL:Box 000X9Z123456;SN:000X9Z123456;",
    ));
    let r = probe(&[d]);
    assert!(!format!("{r:?}").contains("000X9Z"));
    assert_eq!(name_of(&r), Some("Acme"));
}

#[test]
fn long_and_control_character_names_are_bounded() {
    let mut d = device(2, 3, CLASS_PRINTER);
    d.name = Some(BoundedText::cut(&"a\n\u{7}".repeat(1000)));
    let r = probe(&[d]);
    let name = name_of(&r).expect("a name");
    assert!(name.len() < 300 && !name.contains('\n'));
}

#[test]
fn the_most_useful_device_wins() {
    let keyboard = device(1, 2, 3);
    let other = device(2, 3, CLASS_PRINTER);
    let mut confused = ql800();
    confused.device_id = Some(DeviceIdBytes::new(&b"MFG:Maker;MDL:QL-810W;"[..]));
    let later = device(BROTHER, 0x209C, CLASS_PRINTER);
    let disk = device(BROTHER, 0x209E, CLASS_MASS_STORAGE);
    let mut open = ql800();
    let mut cover = idle_status(62);
    cover.errors = ErrorSet(1 << 12);
    open.status = Some(StatusBytes::new(encode_status(&cover).to_vec()));
    let mut ladder = vec![keyboard, other, confused, later, disk];
    // Each new device is better than all before it.
    for n in 1..=ladder.len() {
        assert_eq!(probe(&ladder[..n]).device, Some(n - 1), "{n}");
    }
    for best in [open.clone(), ql800()] {
        ladder.push(best);
        assert_eq!(probe(&ladder).device, Some(ladder.len() - 1));
        ladder.pop();
    }
    // Two we could drive: neither is chosen, whatever their state.
    ladder.extend([open, ql800()]);
    let r = probe(&ladder);
    assert_eq!(r.kind, Kind::Several { count: 2 });
    assert_eq!((r.kind.code(), r.kind.model()), ("several", None));
    assert!(!r.can_print && r.device.is_none());
    assert_eq!(r.advice, [Advice::ConnectOnlyOne]);
    let each = probe_each(&ladder);
    assert_eq!(each.len(), ladder.len());
    assert!(each[6].can_print && each[6].device == Some(6));
}

#[test]
fn arbitrary_input_never_panics_and_only_ql800_can_print() {
    // A small xorshift: the same cases every run.
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for _ in 0..20_000 {
        let n = next();
        let mut d = device(
            [BROTHER, 1][(n & 1) as usize],
            [0x209B, 0x209E, 0x209C, 5][((n >> 1) & 3) as usize],
            (n >> 8) as u8 % 10,
        );
        let mut bytes: Vec<u8> = (0..(n >> 16) % 48).map(|_| next() as u8).collect();
        d.device_id = Some(DeviceIdBytes::new(bytes.clone()));
        if n & 8 != 0 {
            bytes.resize(32, 0);
            bytes[..3].copy_from_slice(&[0x80, 0x20, 0x42]);
        }
        d.status = Some(StatusBytes::new(bytes));
        let vendor = d.vendor;
        let r = probe(&[d]);
        if r.can_print {
            assert_eq!(vendor, BROTHER);
            assert_eq!(r.kind.model(), Some("QL-800"));
        }
    }
}

#[test]
fn problem_codes_are_stable_and_distinct() {
    let all = [
        Problem::NoMedia,
        Problem::WrongMedia,
        Problem::EndOfMedia,
        Problem::ReplaceMedia,
        Problem::MediaCannotBeFed,
        Problem::CoverOpen,
        Problem::CutterJam,
        Problem::StillPrinting,
        Problem::PrinterInUse,
        Problem::NoReply,
        Problem::PrinterError,
    ];
    let mut codes: Vec<_> = all.iter().map(|p| p.code()).collect();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), all.len());
    assert_eq!(Problem::NoMedia.code(), "no_media");
}

/// Some devices name their class in the device descriptor and list no
/// interface. The class still says what they are.
#[test]
fn the_device_descriptors_class_counts_like_an_interface() {
    let classed = |vendor, product, class| UsbFacts {
        vendor,
        product,
        class,
        ..UsbFacts::default()
    };
    // Our maker, a disk by its device class: file-transfer mode.
    let r = probe(&[classed(0x04F9, 0x1234, CLASS_MASS_STORAGE)]);
    assert_eq!(r.kind.code(), "wrong_mode");
    assert!(!r.can_print);
    // A printer by its device class only is known to be a printer, and still
    // cannot be printed to without a printer interface.
    let r = probe(&[classed(0x04F9, 0x209B, CLASS_PRINTER)]);
    assert!(
        matches!(&r.kind, Kind::NeedsAttention { problems, .. }
            if *problems == [Problem::NoPrinterInterface]),
        "{:?}",
        r.kind
    );
    assert!(!r.can_print);
    let r = probe(&[classed(0x1234, 1, CLASS_PRINTER)]);
    assert!(matches!(
        r.kind,
        Kind::Unsupported {
            why: Why::UnknownPrinter,
            ..
        }
    ));
    // Both faces, one of them from the device class: refused.
    let mut both = ql800();
    both.class = CLASS_MASS_STORAGE;
    let r = probe(&[both]);
    assert!(matches!(
        r.kind,
        Kind::Unsupported {
            why: Why::Conflicting,
            ..
        }
    ));
    assert!(!r.can_print);
}
