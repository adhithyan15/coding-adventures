//! Inputs chosen to break things, and every boundary of the small fields.

use print_raster::{PixelLayout, Resolution};
use printer_model::compact::{
    age_units, printer, printer_word, system, Entry, Frame, FrameError, Observed, MAX_PRINTERS,
};
use printer_model::media::{standard, Colorants, Hmm, MediaError, MediaRequest, MediaShape};
use printer_model::{
    diff_status, merge, CapabilityReport, Completion, CustomRange, CutSupport, DeviceKey,
    DeviceKeyError, DeviceState, DocumentFormat, FeatureSet, InputForm, JobTag, JobTagError,
    JobTicket, LabelId, LabelIdError, Loaded, MediaSupport, PageFlow, PrinterCapabilities,
    PrinterStatus, RasterAccept, Reason, ReasonKind, ReasonList, Severity, StatusModel,
    TicketError, VendorOptions, VendorStatus, MAX_DEVICE_KEY,
};

fn entry(slot: u8) -> Entry {
    Entry {
        slot,
        word: printer::CONNECTED,
        age: 0,
    }
}

fn encoded(ticket: &JobTicket) -> Vec<u8> {
    let mut bytes = Vec::new();
    ticket.encode(&mut bytes);
    bytes
}

#[test]
fn every_truncation_of_a_ticket_is_refused() {
    let mut ticket = JobTicket {
        media: MediaRequest::Exact(standard::iso_a4()),
        ..JobTicket::default()
    };
    ticket.vendor.insert("density", &[1, 2]).unwrap();
    let bytes = encoded(&ticket);
    for end in 0..bytes.len() {
        assert!(JobTicket::decode(&bytes[..end]).is_err(), "{end}");
    }
    let mut longer = bytes.clone();
    longer.push(0);
    assert_eq!(JobTicket::decode(&longer), Err(TicketError::TrailingBytes));
    let mut other = bytes;
    other[0] = 2;
    assert_eq!(JobTicket::decode(&other), Err(TicketError::Version));
}

/// Every single-byte change either fails or yields a ticket that encodes back
/// to exactly the changed bytes: the form is canonical.
#[test]
fn every_byte_change_is_refused_or_canonical() {
    let mut ticket = JobTicket::default();
    ticket.vendor.insert("a", b"x").unwrap();
    ticket.vendor.insert("b", b"").unwrap();
    let plain = encoded(&ticket);
    ticket.media = MediaRequest::Exact(standard::na_letter());
    for start in [plain, encoded(&ticket)] {
        for at in 0..start.len() {
            for value in 0..=255 {
                let mut bytes = start.clone();
                bytes[at] = value;
                if let Ok(t) = JobTicket::decode(&bytes) {
                    assert_eq!(encoded(&t), bytes);
                }
            }
        }
    }
}

#[test]
fn ticket_limits() {
    for copies in [0, 1_000, u16::MAX] {
        let t = JobTicket {
            copies,
            ..JobTicket::default()
        };
        assert_eq!(t.validate(), Err(TicketError::Copies));
        assert_eq!(JobTicket::decode(&encoded(&t)), Err(TicketError::Copies));
    }
    let mut bad = standard::iso_a4();
    bad.width.0 = 0;
    let t = JobTicket {
        media: MediaRequest::Exact(bad),
        ..JobTicket::default()
    };
    assert_eq!(t.validate(), Err(TicketError::Media(MediaError::ZeroSize)));

    let mut options = VendorOptions::default();
    for i in 0..16 {
        options.insert(&format!("k{i:02}"), &[0; 128]).unwrap();
    }
    assert_eq!(options.insert("z", &[]), Err(TicketError::TooManyOptions));
    assert_eq!(options.insert("k00", &[]), Err(TicketError::BadOption));
    let long = "k".repeat(33);
    for key in ["", " ", "a\n", "é", long.as_str()] {
        assert_eq!(
            VendorOptions::default().insert(key, &[]),
            Err(TicketError::BadOption)
        );
    }
    assert_eq!(
        VendorOptions::default().insert("k", &[0; 129]),
        Err(TicketError::BadOption)
    );
    assert_eq!(options.iter().count(), 16);

    // 17 announced pairs.
    let mut bytes = encoded(&JobTicket::default());
    *bytes.last_mut().unwrap() = 17;
    assert_eq!(JobTicket::decode(&bytes), Err(TicketError::TooManyOptions));
}

#[test]
fn label_text() {
    assert_eq!(LabelId(0).to_text().as_str(), "J0000000000000");
    assert_eq!(LabelId(u64::MAX).to_text().as_str(), "JFZZZZZZZZZZZZ");
    assert_eq!(LabelId::parse("JFZZZZZZZZZZZZ"), Ok(LabelId(u64::MAX)));
    use LabelIdError::*;
    for (text, error) in [
        ("", Length),
        ("J00000000000000", Length),
        ("K0000000000000", Prefix),
        ("j0000000000000", Prefix),
        ("J000000000000I", Alphabet),
        ("J000000000000O", Alphabet),
        ("J000000000000a", Alphabet),
        ("J00000000000é", Alphabet),
        ("JG000000000000", Range),
    ] {
        assert_eq!(LabelId::parse(text), Err(error), "{text}");
    }
    assert_eq!(format!("{:?}", LabelId(1).to_text()), "\"J0000000000001\"");
}

#[test]
fn job_tags() {
    assert_eq!(JobTag::new("J1 #2").unwrap().as_str(), "J1 #2");
    assert_eq!(format!("{:?}", JobTag::new("a").unwrap()), "\"a\"");
    assert!(JobTag::new(&"x".repeat(48)).is_ok());
    let long = "x".repeat(49);
    for bad in ["", long.as_str(), "a\tb", "é", "\u{7f}"] {
        assert_eq!(JobTag::new(bad), Err(JobTagError));
    }
}

#[test]
fn seventeen_distinct_reasons_keep_the_worst() {
    let mut list = ReasonList::new();
    for &kind in &ReasonKind::ALL[..16] {
        list.insert(Reason {
            kind,
            severity: Severity::Report,
        });
    }
    let worst = Reason {
        kind: ReasonKind::Other,
        severity: Severity::Error,
    };
    list.insert(worst);
    assert!(list.overflowed());
    assert_eq!(list.severity(ReasonKind::Other), Some(Severity::Error));
    assert_eq!(list.as_slice().len(), 16);
    // A milder one does not push anything out.
    list.insert(Reason {
        kind: ReasonKind::Busy,
        severity: Severity::Report,
    });
    assert_eq!(list.severity(ReasonKind::Busy), None);
    let status = PrinterStatus {
        state: DeviceState::Idle,
        reasons: list,
        ..PrinterStatus::default()
    };
    assert!(status.has_error() && !status.is_ready());
}

#[test]
fn status_basics() {
    let nothing = PrinterStatus::default();
    assert!(!nothing.is_ready() && !nothing.has_error());
    assert!(diff_status(&nothing, &nothing).is_empty());
    let long = VendorStatus::new("t", &[7; 300]);
    assert!(long.truncated);
    assert_eq!(long.raw.as_slice().len(), 256);
    assert_eq!(format!("{:?}", VendorStatus::new("t", &[1]).raw), "[1]");
}

#[test]
fn frame_sizes_and_rejections() {
    for n in 0..=MAX_PRINTERS {
        let entries: Vec<_> = (0..n as u8).map(entry).collect();
        let frame = Frame::full(u32::MAX, &entries).unwrap();
        assert_eq!(frame.system(), system::KNOWN);
        let mut bytes = Vec::new();
        frame.encode(&mut bytes);
        assert_eq!(bytes.len(), 6 + 6 * n);
        assert_eq!(Frame::decode(&bytes), Ok(frame));
        for end in 0..bytes.len() {
            assert_eq!(Frame::decode(&bytes[..end]), Err(FrameError::Length));
        }
        bytes.push(0);
        assert_eq!(Frame::decode(&bytes), Err(FrameError::Length));
    }
    let nine: Vec<_> = (0..9).map(entry).collect();
    assert_eq!(Frame::full(0, &nine), Err(FrameError::TooManyPrinters));
    assert_eq!(
        Frame::full(0, &[entry(1), entry(1)]),
        Err(FrameError::DuplicateSlot)
    );
    assert_eq!(
        Frame::decode(&[1, 0, 0, 0, 0, 9]),
        Err(FrameError::TooManyPrinters)
    );
    let mut twice = vec![1, 0, 0, 0, 0, 2];
    twice.extend_from_slice(&[5, 0, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0]);
    assert_eq!(Frame::decode(&twice), Err(FrameError::DuplicateSlot));
    for version in [0, 2, 0x82, 0x7F] {
        assert_eq!(
            Frame::decode(&[version, 0, 0, 0, 0, 0]),
            Err(FrameError::Version)
        );
    }
}

/// One printer is the 12-byte frame.
#[test]
fn the_twelve_bytes() {
    let frame = Frame::full(
        system::HEALTHY | system::JOURNAL_OK,
        &[Entry {
            slot: 7,
            word: printer::CONNECTED | printer::READY,
            age: 4,
        }],
    )
    .unwrap();
    let mut bytes = Vec::new();
    frame.encode(&mut bytes);
    assert_eq!(bytes, [1, 3, 0, 0, 0, 1, 7, 3, 0, 0, 0, 4]);
    assert!(!frame.is_delta());
}

#[test]
fn ages_bearers_and_names() {
    for seconds in 0..3_000 {
        let want = (seconds / 10).min(255) as u8;
        assert_eq!(age_units(Some(seconds)), want);
    }
    assert_eq!(age_units(None), 255);
    assert_eq!(age_units(Some(u64::MAX)), 255);
    for n in 0..8 {
        assert_eq!(system::bearer(n << 6), if n == 7 { 0 } else { n as u8 });
    }
    assert_eq!(system::NAMES.len() as u32, system::KNOWN.count_ones());
    assert_eq!(printer::NAMES.len() as u32, printer::KNOWN.count_ones());
    let bit = |name| printer::NAMES.iter().position(|n| *n == name).unwrap();
    assert_eq!(1 << bit("WRONG_MODE"), printer::WRONG_MODE);
    assert_eq!(1 << bit("OTHER_FAULT"), printer::OTHER_FAULT);
    let bit = |name| system::NAMES.iter().position(|n| *n == name).unwrap();
    assert_eq!(1 << bit("DEGRADED"), system::DEGRADED);
}

/// Every reason at every severity: which bit it sets, and that it clears.
#[test]
fn each_reason_sets_its_bit_and_recovery_clears_it() {
    use printer::*;
    let bits = [
        NO_MEDIA,
        MEDIA_END,
        0,
        FEED_ERROR,
        MEDIA_MISMATCH,
        COVER_OPEN,
        CUTTER_JAM,
        0,
        0,
        OVERHEAT,
        OVERHEAT,
        BUFFER_FULL,
        POWER_OFF,
        0,
        TRANSMISSION_ERROR,
        HARDWARE_FAULT,
        BUSY,
        0,
    ];
    let healthy = PrinterStatus {
        state: DeviceState::Idle,
        ..PrinterStatus::default()
    };
    let word = |status: &PrinterStatus| {
        printer_word(&Observed {
            connected: true,
            status: Some(status),
            ..Observed::default()
        })
    };
    assert_eq!(word(&healthy), CONNECTED | READY);
    for (kind, own) in ReasonKind::ALL.into_iter().zip(bits) {
        for severity in [Severity::Report, Severity::Warning, Severity::Error] {
            let mut status = healthy.clone();
            status.reasons.insert(Reason { kind, severity });
            let want = match severity {
                Severity::Report => CONNECTED | READY,
                Severity::Warning if own == 0 => CONNECTED | READY,
                Severity::Warning => CONNECTED | own,
                Severity::Error if own == 0 => CONNECTED | OTHER_FAULT,
                Severity::Error => CONNECTED | own,
            };
            assert_eq!(word(&status), want, "{kind:?} {severity:?}");
            status.reasons.remove(kind);
            assert_eq!(word(&status), CONNECTED | READY);
        }
    }
    // Never observed is exactly STALE; a busy state is printing, not ready.
    assert_eq!(printer_word(&Observed::default()), STALE);
    let mut processing = healthy.clone();
    processing.state = DeviceState::Processing;
    assert_eq!(word(&processing), CONNECTED | PRINTING);
}

/// A report that asks for more than the model has, or that is nonsense, can
/// only take things away.
#[test]
fn a_hostile_capability_report_only_narrows() {
    let every = RasterAccept {
        layouts: vec![PixelLayout::Mono1, PixelLayout::Rgb8],
        resolutions: vec![Resolution {
            x_dpi: u16::MAX,
            y_dpi: 0,
        }],
        max_width_px: u32::MAX,
        max_length_px: None,
    };
    let fixed = PrinterCapabilities {
        inputs: vec![InputForm::Raster(RasterAccept {
            layouts: vec![PixelLayout::Mono1],
            resolutions: vec![Resolution {
                x_dpi: 300,
                y_dpi: 300,
            }],
            max_width_px: 720,
            max_length_px: Some(1_000),
        })],
        media: MediaSupport {
            supported: vec![standard::iso_a4()],
            ..MediaSupport::default()
        },
        features: features(CutSupport::EveryPage, 1),
        status_model: StatusModel {
            unsolicited: false,
            poll_idle: true,
            poll_busy: false,
            completion: Completion::None,
            page_flow: PageFlow::Stream,
        },
    };
    let mut broken = standard::iso_a4();
    broken.width = Hmm(u32::MAX);
    let greedy = CapabilityReport {
        inputs: Some(vec![
            InputForm::Raster(every),
            InputForm::Document(DocumentFormat::Pdf),
        ]),
        supported: Some(vec![standard::na_letter(), broken.clone()]),
        loaded: Some(Loaded::Medium(broken.clone())),
        features: Some(features(CutSupport::Both, u16::MAX)),
    };
    let out = merge(&fixed, None, Some(&greedy));
    assert!(out.inputs.is_empty(), "no resolution in common");
    assert!(out.media.supported.is_empty());
    assert_eq!(out.media.loaded, None);
    assert_eq!(out.features.cut, CutSupport::EveryPage);
    assert_eq!(out.features.native_copies, 1);
    assert!(!out.can_print_media(&broken));
    assert!(!out.can_print_media(&standard::iso_a4()));
    // Recovery: the next report is read against the fixed table again.
    let honest = CapabilityReport {
        loaded: Some(Loaded::Medium(standard::iso_a4())),
        ..CapabilityReport::default()
    };
    let out = merge(&fixed, None, Some(&honest));
    assert_eq!(out.inputs, fixed.inputs);
    assert!(out.can_print_media(&standard::iso_a4()));
    assert_eq!(out.media.loaded, Some(standard::iso_a4()));
}

#[test]
fn custom_sizes_stay_inside_the_range() {
    let mut caps = PrinterCapabilities {
        inputs: vec![],
        media: MediaSupport::default(),
        features: features(CutSupport::None, 1),
        status_model: StatusModel {
            unsolicited: false,
            poll_idle: false,
            poll_busy: false,
            completion: Completion::None,
            page_flow: PageFlow::Stream,
        },
    };
    let a4 = standard::iso_a4();
    assert!(!caps.can_print_media(&a4));
    caps.media.custom = Some(CustomRange {
        min_width: a4.width,
        max_width: a4.width,
        min_length: Hmm(1),
        max_length: Hmm(u32::MAX),
    });
    assert!(caps.can_print_media(&a4));
    assert!(!caps.can_print_media(&standard::na_letter()));
    let mut red = a4.clone();
    red.colorants = Colorants::BlackRed;
    assert!(!caps.can_print_media(&red));
    let roll = standard::continuous_roll(a4.width, Hmm(1_000), Hmm(50_000));
    assert!(caps.can_print_media(&roll));
    // A custom size is a plain rectangle; a die shape has to be listed.
    let mut round = a4.clone();
    round.shape = MediaShape::Ellipse;
    assert!(!caps.can_print_media(&round));
}

#[test]
fn device_keys_are_bounded_and_not_shown() {
    assert_eq!(DeviceKey::new(b""), Err(DeviceKeyError));
    assert_eq!(
        DeviceKey::new(&[7; MAX_DEVICE_KEY + 1]),
        Err(DeviceKeyError)
    );
    let key = DeviceKey::new(&[b'a'; MAX_DEVICE_KEY]).unwrap();
    assert_eq!(key.as_bytes().len(), MAX_DEVICE_KEY);
    assert_eq!(format!("{key:?}"), "<device>");
}

fn features(cut: CutSupport, native_copies: u16) -> FeatureSet {
    FeatureSet {
        cut,
        duplex: false,
        native_copies,
        colors: vec![],
        qualities: vec![],
        cancel_while_printing: false,
    }
}

/// Raster narrowing takes the shorter of two limits, "unbounded" being the
/// longest, and a form with no room left is dropped. Every pair of cut abilities
/// yields what both have.
#[test]
fn narrowing_at_its_edges() {
    let raster = |max_width_px, max_length_px| {
        InputForm::Raster(RasterAccept {
            layouts: vec![PixelLayout::Mono1],
            resolutions: vec![Resolution {
                x_dpi: 300,
                y_dpi: 300,
            }],
            max_width_px,
            max_length_px,
        })
    };
    let caps = |form, cut| PrinterCapabilities {
        inputs: vec![form],
        media: MediaSupport::default(),
        features: features(cut, 1),
        status_model: StatusModel {
            unsolicited: false,
            poll_idle: false,
            poll_busy: false,
            completion: Completion::None,
            page_flow: PageFlow::Stream,
        },
    };
    let report = |form, cut| CapabilityReport {
        inputs: Some(vec![InputForm::Document(DocumentFormat::Pdf), form]),
        features: Some(features(cut, 0)),
        ..CapabilityReport::default()
    };
    for (held, said, want) in [
        (None, None, Some(raster(8, None))),
        (None, Some(5), Some(raster(8, Some(5)))),
        (Some(5), None, Some(raster(8, Some(5)))),
        (Some(5), Some(3), Some(raster(8, Some(3)))),
        (Some(5), Some(0), None),
    ] {
        let fixed = caps(raster(8, held), CutSupport::Both);
        let out = merge(
            &fixed,
            Some(&report(raster(9, said), CutSupport::Both)),
            None,
        );
        assert_eq!(out.inputs.first(), want.as_ref(), "{held:?} {said:?}");
    }
    let fixed = caps(raster(8, None), CutSupport::Both);
    let out = merge(
        &fixed,
        Some(&report(raster(0, None), CutSupport::None)),
        None,
    );
    assert!(out.inputs.is_empty());
    let all = [
        CutSupport::None,
        CutSupport::EveryPage,
        CutSupport::EndOfJob,
        CutSupport::Both,
    ];
    for a in all {
        for b in all {
            let want = match (a, b) {
                (x, y) if x == y => x,
                (CutSupport::Both, other) | (other, CutSupport::Both) => other,
                _ => CutSupport::None,
            };
            let out = merge(
                &caps(raster(8, None), a),
                None,
                Some(&report(raster(8, None), b)),
            );
            assert_eq!(out.features.cut, want, "{a:?} {b:?}");
            assert_eq!(out.features.native_copies, 1);
        }
    }
}

/// A report of the media it takes also ends the custom range: otherwise "I
/// take nothing" would still print anything.
#[test]
fn a_supported_report_also_withdraws_custom_sizes() {
    let a4 = standard::iso_a4();
    let fixed = PrinterCapabilities {
        inputs: vec![],
        media: MediaSupport {
            supported: vec![a4.clone()],
            custom: Some(CustomRange {
                min_width: Hmm(1),
                max_width: Hmm(u32::MAX),
                min_length: Hmm(1),
                max_length: Hmm(u32::MAX),
            }),
            ..MediaSupport::default()
        },
        features: features(CutSupport::None, 1),
        status_model: StatusModel {
            unsolicited: false,
            poll_idle: false,
            poll_busy: false,
            completion: Completion::None,
            page_flow: PageFlow::Stream,
        },
    };
    let nothing = CapabilityReport {
        supported: Some(vec![]),
        ..CapabilityReport::default()
    };
    let out = merge(&fixed, None, Some(&nothing));
    assert!(!out.can_print_media(&a4));
    assert!(!out.can_print_media(&standard::na_letter()));
    // A report silent about media leaves the range alone.
    let silent = CapabilityReport::default();
    let out = merge(&fixed, None, Some(&silent));
    assert!(out.can_print_media(&standard::na_letter()));
}

/// A stopped printer that gives no reason is faulted, not healthy.
#[test]
fn stopped_without_a_reason_is_a_fault() {
    let status = PrinterStatus {
        state: DeviceState::Stopped,
        ..PrinterStatus::default()
    };
    for job_at_printer in [false, true] {
        let word = printer_word(&Observed {
            connected: true,
            job_at_printer,
            status: Some(&status),
            ..Observed::default()
        });
        assert_eq!(word & printer::FAULTS, printer::OTHER_FAULT);
        assert_eq!(word & printer::READY, 0);
    }
    let mut jam = status;
    jam.reasons.insert(Reason {
        kind: ReasonKind::MediaJam,
        severity: Severity::Error,
    });
    let word = printer_word(&Observed {
        status: Some(&jam),
        ..Observed::default()
    });
    assert_eq!(word & printer::FAULTS, printer::FEED_ERROR);
}

/// Saying "nothing is loaded" is not the same as saying nothing.
#[test]
fn a_report_can_say_nothing_is_loaded() {
    let a4 = standard::iso_a4();
    let fixed = PrinterCapabilities {
        inputs: vec![],
        media: MediaSupport {
            loaded: Some(a4.clone()),
            ..MediaSupport::default()
        },
        features: features(CutSupport::None, 1),
        status_model: StatusModel {
            unsolicited: false,
            poll_idle: false,
            poll_busy: false,
            completion: Completion::None,
            page_flow: PageFlow::Stream,
        },
    };
    let says = |loaded| CapabilityReport {
        loaded,
        ..CapabilityReport::default()
    };
    let out = merge(&fixed, None, Some(&says(Some(Loaded::Nothing))));
    assert_eq!(out.media.loaded, None);
    let out = merge(&fixed, None, Some(&says(None)));
    assert_eq!(out.media.loaded, Some(a4.clone()));
    // Recovery: the next report names the roll again.
    let found = says(Some(Loaded::Nothing));
    let live = says(Some(Loaded::Medium(a4.clone())));
    let out = merge(&fixed, Some(&found), Some(&live));
    assert_eq!(out.media.loaded, Some(a4));
}

/// A list that had to leave something out is an error even when everything it
/// left out was mild.
#[test]
fn overflow_alone_is_an_error() {
    let mut status = PrinterStatus {
        state: DeviceState::Idle,
        ..PrinterStatus::default()
    };
    for kind in ReasonKind::ALL {
        status.reasons.insert(Reason {
            kind,
            severity: Severity::Report,
        });
    }
    assert!(status.has_error());
    assert!(!status.is_ready());
    let word = printer_word(&Observed {
        connected: true,
        status: Some(&status),
        ..Observed::default()
    });
    assert_eq!(word & printer::FAULTS, printer::OTHER_FAULT);
}

#[test]
fn a_delta_for_an_unknown_slot_adds_nothing() {
    let mut held = Frame::full(0, &[entry(1)]).unwrap();
    let mut bytes = vec![0x81, 0, 0, 0, 0, 1, 9];
    bytes.extend_from_slice(&printer::READY.to_le_bytes());
    bytes.push(0);
    held.apply(&Frame::decode(&bytes).unwrap());
    assert_eq!(held.printers(), [entry(1)]);
}

#[test]
fn a_repeated_vendor_key_is_invalid() {
    let mut ticket = JobTicket::default();
    ticket.vendor.insert("a", b"").unwrap();
    ticket.vendor.insert("b", b"").unwrap();
    let mut bytes = encoded(&ticket);
    // The second key, three bytes from the end: length, key, value length.
    let at = bytes.len() - 2;
    bytes[at] = b'a';
    assert_eq!(JobTicket::decode(&bytes), Err(TicketError::Invalid));
}
