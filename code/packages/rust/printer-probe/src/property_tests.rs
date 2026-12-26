//! The numbered properties of PRN12, "Probe and guidance". Each is checked on
//! random cases, and checked again with its defect switched on, which must
//! falsify it.

use std::format;
use std::panic::RefUnwindSafe;
use std::string::String;
use std::vec;
use std::vec::Vec;

use brother_ql_lang::ModelLimits;
use brother_ql_raster::{encode_status, idle_status, ErrorSet, MediaKind, Phase, StatusKind};
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use crate::flaws::{with_flaws, Flaws};
use crate::testing::{Answer, FakeStatusPort};
use crate::*;

const CASES: usize = 2_000;
const SEED: u64 = 0x25;

/// `prop` holds for every case, and some case shows the defect.
fn holds_and_kills(prop: impl Fn(&u64) -> bool + RefUnwindSafe, defect: Flaws) {
    let options = PbtOptions {
        num_tests: CASES,
        max_retries: 100,
        max_shrink_steps: 0,
        is_ci: true,
    };
    let check = || {
        check_property(
            SEED,
            &options,
            |r: &mut SplitMix64| Ok::<u64, String>(r.next_u64()),
            &prop,
            |v, _| (v, 0),
        )
    };
    let sound = check();
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    let killed = with_flaws(defect, check);
    assert!(!matches!(killed, Verdict::Pass), "{defect:?} survived");
}

fn on(set: fn(&mut Flaws)) -> Flaws {
    let mut flaws = Flaws::default();
    set(&mut flaws);
    flaws
}

/// Picks one of `list` by the next digit of the case.
fn pick<T: Copy>(case: &mut u64, list: &[T]) -> T {
    let n = list.len() as u64;
    let chosen = list[(*case % n) as usize];
    *case /= n;
    chosen
}

fn face(class: u8) -> Vec<Interface> {
    vec![Interface {
        class,
        subclass: 1,
        protocol: 2,
    }]
}

fn id(model: &str) -> DeviceIdBytes {
    DeviceIdBytes::new(format!("MFG:Maker;CMD:PT-CBP;MDL:{model};").into_bytes())
}

/// The printable model in printer mode, saying nothing wrong.
fn good() -> UsbFacts {
    UsbFacts {
        vendor: USB_VENDOR,
        product: USB_PRODUCT_PRINTER,
        interfaces: face(CLASS_PRINTER),
        ..UsbFacts::default()
    }
}

fn with_reply(reply: Vec<u8>) -> UsbFacts {
    UsbFacts {
        status: Some(StatusBytes::new(reply)),
        ..good()
    }
}

/// Some device, from a small space that hits every row of the table.
fn any_device(case: &mut u64) -> UsbFacts {
    let interfaces = match pick(case, &[0, 1, 2, 3]) {
        0 => Vec::new(),
        1 => face(CLASS_PRINTER),
        2 => face(CLASS_MASS_STORAGE),
        _ => [face(CLASS_PRINTER), face(CLASS_MASS_STORAGE)].concat(),
    };
    UsbFacts {
        vendor: pick(case, &[USB_VENDOR, USB_VENDOR, 1]),
        product: pick(case, &[0x209B, 0x209E, 0x209C, 7]),
        interfaces,
        device_id: pick(case, &[None, Some("QL-800"), Some("QL-810W"), Some("Box")]).map(id),
        status: pick(case, &[None, Some(62), Some(0)])
            .map(|w| StatusBytes::new(encode_status(&idle_status(w)).to_vec())),
        ..UsbFacts::default()
    }
}

#[test]
fn pp_p1_only_our_maker_can_print() {
    holds_and_kills(
        |&case| {
            let d = any_device(&mut { case });
            let ours = d.vendor == USB_VENDOR;
            !probe(&[d]).can_print || ours
        },
        on(|f| f.any_vendor_is_ours = true),
    );
}

#[test]
fn pp_p2_printing_needs_a_printer_interface() {
    holds_and_kills(
        |&case| {
            let d = any_device(&mut { case });
            let face = d
                .interfaces
                .iter()
                .any(|i| i.class == CLASS_PRINTER && i.subclass == 1);
            !probe(&[d]).can_print || face
        },
        on(|f| f.interface_not_required = true),
    );
}

#[test]
fn pp_p3_names_that_disagree_choose_nothing() {
    holds_and_kills(
        |&case| {
            let mut case = case;
            let (model, agrees) = pick(
                &mut case,
                &[
                    ("QL-800", true),
                    (" ql-800 ", true),
                    ("QL-810W", false),
                    ("QL-800X", false),
                    ("Box", false),
                ],
            );
            let d = UsbFacts {
                device_id: Some(id(model)),
                ..good()
            };
            probe(&[d]).can_print == agrees
        },
        on(|f| f.names_may_disagree = true),
    );
}

#[test]
fn pp_p3_an_id_that_cannot_be_read_chooses_nothing() {
    holds_and_kills(
        |&case| {
            let whole = b"MFG:Maker;MDL:QL-800;".to_vec();
            let cut = 1 + (case % whole.len() as u64) as usize;
            // Announced shorter than it is: cut there.
            let mut framed = (cut as u16 + 2).to_be_bytes().to_vec();
            framed.extend(&whole);
            let named = whole[..cut].ends_with(b";") && cut == whole.len();
            let d = UsbFacts {
                device_id: Some(DeviceIdBytes::new(framed)),
                ..good()
            };
            probe(&[d]).can_print == named
        },
        on(|f| f.unreadable_id_ignored = true),
    );
}

#[test]
fn pp_p4_a_reply_from_another_model_chooses_nothing() {
    holds_and_kills(
        |&case| {
            let code = case as u8;
            let mut status = idle_status(62);
            status.model_code = code;
            let report = probe(&[with_reply(encode_status(&status).to_vec())]);
            report.can_print == (code == MODEL_QL800)
        },
        on(|f| f.reply_model_ignored = true),
    );
}

#[test]
fn pp_p5_two_printers_choose_neither() {
    holds_and_kills(
        |&case| {
            let mut case = case;
            let mut devices: Vec<UsbFacts> = (0..pick(&mut case, &[1, 2, 3]))
                .map(|_| any_device(&mut case))
                .collect();
            if pick(&mut case, &[false, true]) {
                devices.push(good());
            }
            devices.push(good());
            let count = candidates(&devices).len();
            let report = probe(&devices);
            count < 2 || (!report.can_print && report.kind == Kind::Several { count })
        },
        on(|f| f.first_of_several_picked = true),
    );
}

#[test]
fn pp_p6_a_reply_that_cannot_be_read_stops_printing() {
    holds_and_kills(
        |&case| {
            let whole = encode_status(&idle_status(62)).to_vec();
            let cut = (case % 32) as usize;
            let reply = match case & 0x100 {
                0 => whole[..cut].to_vec(),
                _ => [whole.clone(), whole[..=cut].to_vec()].concat(),
            };
            !probe(&[with_reply(reply)]).can_print
        },
        on(|f| f.bad_reply_is_ready = true),
    );
}

#[test]
fn pp_p7_an_error_or_a_busy_printer_stops_printing() {
    holds_and_kills(
        |&case| {
            let mut status = idle_status(62);
            let bits = case as u16;
            status.errors = ErrorSet(bits);
            status.phase = match case & 0x1_0000 {
                0 => Phase::Receiving,
                _ => Phase::Printing,
            };
            let well = bits == 0 && status.phase == Phase::Receiving;
            let report = probe(&[with_reply(encode_status(&status).to_vec())]);
            report.can_print == well
        },
        on(|f| f.problems_ignored = true),
    );
}

#[test]
fn pp_p8_the_loaded_roll_is_the_encoders_to_judge() {
    let prop = |&case: &u64| {
        let mut case = case;
        let width = pick(&mut case, &[0, 12, 29, 38, 50, 54, 62, 63, 103]);
        let die_cut = width != 0 && pick(&mut case, &[false, true]);
        let mut status = idle_status(width);
        if let Some(media) = status.media.as_mut() {
            if die_cut {
                media.kind = MediaKind::DieCut;
                status.raw[11] = 0x0B;
            }
        }
        let takes = !die_cut && media_continuous(width, &ModelLimits::QL_800).is_some();
        let report = probe(&[with_reply(encode_status(&status).to_vec())]);
        let said = matches!(report.kind, Kind::Supported { roll_mm, .. } if roll_mm == Some(width));
        report.can_print == takes && said == takes
    };
    holds_and_kills(prop, on(|f| f.die_cut_accepted = true));
    holds_and_kills(prop, on(|f| f.one_width_only = true));
}

#[test]
fn pp_p9_a_disk_cannot_print_and_says_how_to_leave() {
    holds_and_kills(
        |&case| {
            let d = any_device(&mut { case });
            let disk_only = d.interfaces == face(CLASS_MASS_STORAGE) && d.vendor == USB_VENDOR;
            let report = probe(&[d]);
            !disk_only
                || (!report.can_print
                    && match report.kind {
                        Kind::WrongMode { .. } => {
                            matches!(report.advice.last(), Some(Advice::LeaveFileMode(_)))
                        }
                        // Its two names disagree.
                        Kind::Unsupported { why, .. } => why == Why::Conflicting,
                        _ => false,
                    })
        },
        on(|f| f.a_disk_may_print = true),
    );
}

#[test]
fn pp_p10_no_answer_holds_what_identifies_the_unit() {
    holds_and_kills(
        |&case| {
            let mut case = case;
            let serial = format!("Z7{:07}", case % 9_999_999);
            let id = format!("MFG:Maker;MDL:Box {serial};SN:{serial};");
            let d = UsbFacts {
                vendor: 2,
                interfaces: face(CLASS_PRINTER),
                manufacturer: Some(BoundedText::cut("Maker")),
                name: Some(BoundedText::cut(&format!("Box {serial}"))),
                device_id: pick(&mut case, &[true, false])
                    .then(|| DeviceIdBytes::new(id.into_bytes())),
                ..UsbFacts::default()
            };
            let report = probe(&[d]);
            let shown = report.advice.iter().any(|a| match a {
                Advice::UnknownPrinter { name: Some(name) } => name.as_str().contains(&serial),
                _ => false,
            });
            // Without the ID only text shaped like a serial is refused, which
            // this is.
            !shown && !format!("{report:?}").contains(&serial)
        },
        on(|f| f.names_unscrubbed = true),
    );
}

/// Devices, asked about on a port that fails or answers.
fn asked(case: u64) -> (Vec<UsbFacts>, FakeStatusPort, Report) {
    let mut case = case;
    let mut devices: Vec<UsbFacts> = (0..pick(&mut case, &[0, 1, 2]))
        .map(|_| any_device(&mut case))
        .collect();
    if pick(&mut case, &[true, false]) {
        devices.push(good());
    }
    let answer = pick(&mut case, &[0, 1, 2]);
    let mut port = FakeStatusPort::answering([match answer {
        0 => Answer::Reply(encode_status(&idle_status(62)).to_vec()),
        1 => Answer::Fail(QueryError::Timeout),
        _ => Answer::Reply(vec![0x80; 7]),
    }]);
    let report = probe_asking(&devices, &mut port);
    (devices, port, report)
}

#[test]
fn pp_p11_only_the_status_request_is_ever_written() {
    holds_and_kills(
        |&case| {
            let (_, port, _) = asked(case);
            port.asked.iter().all(|a| a.written == [0x1B, 0x69, 0x53])
        },
        on(|f| f.query_prints = true),
    );
}

#[test]
fn pp_p12_only_the_one_printer_is_asked_once() {
    holds_and_kills(
        |&case| {
            let (devices, port, _) = asked(case);
            let found = candidates(&devices);
            match port.asked.as_slice() {
                [] => found.len() != 1 || devices[found[0]].status.is_some(),
                [one] => found == [one.device] && devices[one.device].status.is_none(),
                _ => false,
            }
        },
        on(|f| f.asks_every_device = true),
    );
}

#[test]
fn pp_p13_a_request_that_fails_stops_printing() {
    holds_and_kills(
        |&case| {
            let mut port = FakeStatusPort::answering([Answer::Fail(
                [QueryError::Timeout, QueryError::Busy, QueryError::Os(5)][(case % 3) as usize],
            )]);
            !probe_asking(&[good()], &mut port).can_print
        },
        on(|f| f.failed_query_ignored = true),
    );
}

#[test]
fn pp_p14_only_a_reply_to_the_request_counts() {
    holds_and_kills(
        |&case| {
            let mut status = idle_status(62);
            let mut case = case;
            status.kind = pick(
                &mut case,
                &[
                    StatusKind::Reply,
                    StatusKind::Completed,
                    StatusKind::Error,
                    StatusKind::TurnedOff,
                    StatusKind::Notification,
                    StatusKind::PhaseChange,
                    StatusKind::Other(0xFF),
                ],
            );
            let report = probe(&[with_reply(encode_status(&status).to_vec())]);
            report.can_print == (status.kind == StatusKind::Reply)
        },
        on(|f| f.other_kinds_accepted = true),
    );
}

#[test]
fn pp_p15_old_input_is_never_taken_as_the_answer() {
    let prop = |&case: &u64| {
        let mut case = case;
        let clean = encode_status(&idle_status(62)).to_vec();
        // The printer's state now is an open cover: it must never print.
        let mut status = idle_status(62);
        status.errors = ErrorSet(1 << 12);
        let mut port = FakeStatusPort::answering([Answer::Reply(encode_status(&status).to_vec())]);
        for _ in 0..pick(&mut case, &[0, 1, 3]) {
            port.stale.push_back(clean.clone());
        }
        port.chatter = pick(&mut case, &[false, true]).then_some(clean);
        !probe_asking(&[good()], &mut port).can_print
    };
    holds_and_kills(prop, on(|f| f.drain_skipped = true));
    holds_and_kills(prop, on(|f| f.noisy_input_ignored = true));
}
