//! Inputs chosen to break things, and every boundary of the small fields.

use printer_model::compact::{
    age_units, printer, printer_word, system, Entry, Frame, FrameError, Observed, MAX_PRINTERS,
};
use printer_model::media::{standard, MediaError, MediaRequest};
use printer_model::{
    diff_status, DeviceState, JobTag, JobTagError, JobTicket, LabelId, LabelIdError, PrinterStatus,
    Reason, ReasonKind, ReasonList, Severity, TicketError, VendorOptions, VendorStatus,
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
