//! Input built to break a reader: every first byte, every truncation, lying
//! lengths and counts, endless runs, and models that contradict themselves.
//! Each refusal is typed, and the same instance then takes a clean job.

mod common;

use brother_ql_lang::model::{INVALIDATE_CEILING, LINE_CEILING, PAGE_CEILING};
use brother_ql_lang::validator::MODEL_RULE;
use brother_ql_lang::{
    DecodeErrorKind as Kind, DecodedEvent, Expectations, Job, ModelLimits, QlDecoder, QlValidator,
    Tape,
};
use command_stream::validate::JobValidator;
use common::*;

/// A model small enough that a whole job can be attacked at every offset.
const SMALL: ModelLimits = ModelLimits {
    min_lines: 1,
    ..ModelLimits::QL_800
};

/// Offsets of the parts of a one-page job.
const AT_LINE_COUNT: usize = AT_INFO + 7;

fn small_job() -> Vec<u8> {
    job(1, 1)
}

/// Pushes and finishes; on failure checks stickiness and recovery.
fn decode_error(d: &mut QlDecoder, bytes: &[u8]) -> Option<Kind> {
    let pushed = d.push(bytes).err().map(|failed| failed.error);
    let error = pushed.or_else(|| d.finish().err())?;
    let again = d.push(b"\0").unwrap_err();
    assert_eq!(
        (again.error, again.events),
        (error, Vec::new()),
        "not sticky"
    );
    assert_eq!(d.finish().unwrap_err(), error);
    assert!(!d.is_idle() && d.lines_buffered() == 0);
    assert!(!error.rule().0.is_empty());
    d.reset();
    let events = d.push(&small_job()).expect("recovery");
    assert!(matches!(events.last(), Some(DecodedEvent::Page(_))));
    d.finish().expect("recovery");
    assert!(d.is_idle());
    Some(error.kind)
}

fn with(at: usize, value: &[u8]) -> Vec<u8> {
    let mut bytes = small_job();
    bytes[at..at + value.len()].copy_from_slice(value);
    bytes
}

fn splice(at: usize, extra: &[u8]) -> Vec<u8> {
    let mut bytes = small_job();
    bytes.splice(at..at, extra.iter().copied());
    bytes
}

#[test]
fn each_decoder_refusal_is_typed_and_recovered_from() {
    let line_at = AT_LINES;
    let end = small_job().len() - 1;
    let mut cases: Vec<(&str, Vec<u8>, Kind)> = vec![
        ("unknown byte", splice(0, b"q"), Kind::UnknownCommand),
        ("half prefix", b"\x1bi".to_vec(), Kind::Truncated),
        (
            "compression",
            splice(line_at, b"M\x00"),
            Kind::UnsupportedCommand,
        ),
        ("zero line", splice(line_at, b"Z"), Kind::UnsupportedCommand),
        (
            "notify mode",
            splice(AT_SWITCH, b"\x1bi!\x01"),
            Kind::UnsupportedCommand,
        ),
        ("mode 2", with(AT_SWITCH + 3, &[2]), Kind::BadParameter),
        ("die-cut", with(AT_INFO + 4, &[0x0B]), Kind::BadParameter),
        ("length", with(AT_INFO + 6, &[29]), Kind::BadParameter),
        ("width 63", with(AT_INFO + 5, &[63]), Kind::BadParameter),
        (
            "zero lines",
            with(AT_LINE_COUNT, &[0, 0, 0, 0]),
            Kind::BadParameter,
        ),
        (
            "4 billion lines",
            with(AT_LINE_COUNT, &[0xFF; 4]),
            Kind::TooManyLines,
        ),
        ("margin 0", with(AT_MARGIN + 3, &[0]), Kind::BadParameter),
        ("line of 255", with(line_at + 2, &[0xFF]), Kind::Truncated),
        (
            "line of 0",
            splice(line_at, &[0x67, 0, 0]),
            Kind::BadLineLength,
        ),
        (
            "ink on the margin",
            with(line_at + 3, &[0x80]),
            Kind::InkOutsidePrintArea,
        ),
        (
            "one line short",
            with(AT_LINE_COUNT, &[2]),
            Kind::LineCountMismatch,
        ),
        (
            "one line extra",
            splice(line_at, &line()),
            Kind::LineCountMismatch,
        ),
        ("page cut off", small_job()[..end].to_vec(), Kind::Truncated),
        ("no switch", cut(AT_SWITCH, AT_INFO), Kind::NotRasterMode),
        (
            "no information",
            cut(AT_INFO, AT_VARIOUS),
            Kind::MissingPrintInfo,
        ),
        (
            "print with no page",
            splice(AT_SWITCH, b"\x1a"),
            Kind::MissingPrintInfo,
        ),
        (
            "status mid page",
            splice(line_at, b"\x1biS"),
            Kind::OutOfOrder,
        ),
        (
            "mode mid page",
            splice(line_at, b"\x1bia\x01"),
            Kind::OutOfOrder,
        ),
        (
            "setting after a line",
            splice(end, b"\x1biK\x08"),
            Kind::OutOfOrder,
        ),
    ];
    let mut decoder = QlDecoder::new(SMALL);
    for (name, bytes, want) in cases.drain(..) {
        assert_eq!(decode_error(&mut decoder, &bytes), Some(want), "{name}");
        decoder.reset();
    }
}

fn cut(from: usize, to: usize) -> Vec<u8> {
    let mut bytes = small_job();
    bytes.drain(from..to);
    bytes
}

/// What a printer takes that a validator of one job does not.
#[test]
fn a_decoder_takes_many_jobs_status_requests_and_abandoned_pages() {
    let mut d = QlDecoder::new(SMALL);
    let mut stream = b"\x1biS".to_vec();
    // Half a page, abandoned by a new preamble.
    stream.extend_from_slice(&small_job()[..AT_LINES + 93]);
    stream.extend_from_slice(&job(2, 1));
    stream.extend_from_slice(b"\x1biS");
    stream.extend_from_slice(&small_job());
    let events = d.push(&stream).unwrap();
    d.finish().unwrap();
    let count = |want: fn(&DecodedEvent) -> bool| events.iter().filter(|e| want(e)).count();
    assert_eq!(count(|e| matches!(e, DecodedEvent::Initialized)), 3);
    assert_eq!(count(|e| matches!(e, DecodedEvent::StatusRequested)), 2);
    assert_eq!(count(|e| matches!(e, DecodedEvent::Line)), 4);
    assert_eq!(count(|e| matches!(e, DecodedEvent::Page(_))), 3);
    assert!(d.is_idle());
}

/// Every cut of a good job is refused by the validator and the parser, and by
/// the decoder wherever something is left half done. Nothing is printed from it.
#[test]
fn truncation_at_every_offset() {
    let bytes = small_job();
    let expect = Expectations {
        model: SMALL,
        ..HARDWARE
    };
    for end in 0..bytes.len() {
        assert!(
            validate(expect, &bytes[..end], usize::MAX).is_err(),
            "{end}"
        );
        assert!(Job::parse(&bytes[..end], &SMALL).is_err(), "{end}");
        let mut d = QlDecoder::new(SMALL);
        let events = d.push(&bytes[..end]).expect("a cut is not yet an error");
        assert!(!events.iter().any(|e| matches!(e, DecodedEvent::Page(_))));
        let clean_boundary = [
            0, AT_INIT, AT_SWITCH, AT_INFO,
            // Raster mode on, no page open yet.
        ];
        let finished = d.finish();
        if finished.is_ok() {
            assert!(
                end <= AT_INIT || clean_boundary.contains(&end),
                "{end} accepted"
            );
        }
    }
}

#[test]
fn every_first_byte_is_handled() {
    for byte in 0..=255u8 {
        assert!(validate(HARDWARE, &[byte], 1).is_err());
        assert!(Job::parse(&[byte], &SMALL).is_err());
        let mut d = QlDecoder::new(SMALL);
        let ok = d.push(&[byte]).is_ok() && d.finish().is_ok();
        // A lone zero is an invalidate run; `0C` and `1A` have no page.
        assert_eq!(ok, byte == 0, "{byte:#x}");
    }
}

/// A megabyte of zeros is counted, not held; a megabyte of commands gives
/// events in proportion.
#[test]
fn long_runs_are_bounded() {
    let mut d = QlDecoder::new(SMALL);
    for _ in 0..256 {
        assert!(d.push(&[0; 4096]).unwrap().is_empty());
    }
    let inits = b"\x1b@".repeat(5000);
    assert_eq!(d.push(&inits).unwrap().len(), 5000);
}

/// A model that contradicts itself accepts nothing, anywhere.
#[test]
fn an_inconsistent_model_fails_closed() {
    const NO_TAPE: &[Tape] = &[];
    const WIDE: &[Tape] = &[Tape {
        width_mm: 62,
        right_pins: 700,
        print_pins: 21,
    }];
    const BLANK: &[Tape] = &[Tape {
        width_mm: 62,
        right_pins: 0,
        print_pins: 0,
    }];
    let good = ModelLimits::QL_800;
    let bad = [
        ModelLimits {
            line_bytes: 0,
            ..good
        },
        ModelLimits {
            min_lines: 0,
            ..good
        },
        ModelLimits {
            max_lines: 149,
            ..good
        },
        ModelLimits {
            max_lines: LINE_CEILING + 1,
            ..good
        },
        ModelLimits {
            min_margin: 1501,
            ..good
        },
        ModelLimits {
            min_invalidate: INVALIDATE_CEILING + 1,
            ..good
        },
        ModelLimits {
            max_invalidate: 0,
            ..good
        },
        ModelLimits {
            max_invalidate: 399,
            ..good
        },
        ModelLimits {
            max_invalidate: INVALIDATE_CEILING + 1,
            ..good
        },
        ModelLimits {
            max_pages: 0,
            ..good
        },
        ModelLimits {
            max_pages: PAGE_CEILING + 1,
            ..good
        },
        ModelLimits {
            tapes: NO_TAPE,
            ..good
        },
        ModelLimits {
            tapes: WIDE,
            ..good
        },
        ModelLimits {
            tapes: BLANK,
            ..good
        },
    ];
    let tree = Job::parse(&job(1, 150), &good).unwrap();
    for model in bad {
        assert!(!model.is_consistent(), "{model:?}");
        let mut v = QlValidator::new(Expectations { model, ..HARDWARE });
        assert_eq!(v.push(b"\0").unwrap_err().rule, MODEL_RULE);
        v.reset();
        assert_eq!(v.finish().unwrap_err().rule, MODEL_RULE);
        assert_eq!(
            Job::parse(&job(1, 150), &model).unwrap_err().rule,
            MODEL_RULE
        );
        assert_eq!(tree.write(&model).unwrap_err().rule, MODEL_RULE);
        let mut d = QlDecoder::new(model);
        let error = d.push(b"\0").unwrap_err().error;
        assert_eq!((error.kind, error.rule()), (Kind::BadModel, MODEL_RULE));
        d.reset();
        assert_eq!(d.finish().unwrap_err().kind, Kind::BadModel);
    }
}

/// A tree the rules refuse is not written, and a huge one is refused before it
/// is built.
#[test]
fn the_writer_refuses_what_the_parser_would() {
    let good = Job::parse(&job(2, 150), &MODEL).unwrap();
    type Edit = fn(&mut Job);
    let edits: [Edit; 12] = [
        |j| j.invalidate = 399,
        |j| j.invalidate = 0,
        |j| j.invalidate = u32::MAX,
        |j| j.pages.clear(),
        |j| j.pages[0].lines.truncate(149),
        |j| j.pages[0].lines[0].push(0),
        |j| j.pages[0].lines[0] = vec![0; 256],
        |j| j.pages[0].lines[0][0] = 0x80,
        |j| j.pages[1].info.media = 0x0B,
        |j| j.pages[1].margin = 34,
        |j| j.pages[0].various = 0,
        |j| j.pages[0].expanded = 0xFF,
    ];
    for (i, edit) in edits.iter().enumerate() {
        let mut bad = good.clone();
        edit(&mut bad);
        assert!(bad.write(&MODEL).is_err(), "edit {i} written");
    }
    assert_eq!(good.write(&MODEL).unwrap(), job(2, 150));
}

/// `is_idle` is false for each thing that can be left open, and the offset of a
/// cut-off stream is where it ended.
#[test]
fn an_open_page_or_command_is_not_idle() {
    let mut d = QlDecoder::new(SMALL);
    assert!(d.is_idle());
    d.push(&small_job()[..AT_VARIOUS]).unwrap();
    // A page is open at a command boundary, with no line yet.
    assert!(!d.is_idle() && d.lines_buffered() == 0);
    let error = d.finish().unwrap_err();
    assert_eq!((error.kind, error.at), (Kind::Truncated, AT_VARIOUS as u64));
    d.reset();
    d.push(b"\x1bi").unwrap();
    assert!(!d.is_idle(), "half a command");
}

/// `finish` ends the stream: the next one starts from nothing, so it must
/// switch to raster mode again, and its offsets start at 0.
#[test]
fn finish_forgets_the_mode_and_the_offsets() {
    let bytes = small_job();
    let mut d = QlDecoder::new(SMALL);
    d.push(&bytes[..AT_INFO]).unwrap();
    d.finish().unwrap();
    let error = d.push(&bytes[AT_INFO..AT_VARIOUS]).unwrap_err().error;
    assert_eq!(error.kind, Kind::NotRasterMode);

    let mut d = QlDecoder::new(SMALL);
    d.push(&bytes).unwrap();
    d.finish().unwrap();
    d.push(&bytes[AT_SWITCH..AT_VARIOUS]).unwrap();
    let error = d.finish().unwrap_err();
    assert_eq!(
        (error.kind, error.at),
        (Kind::Truncated, (AT_VARIOUS - AT_SWITCH) as u64)
    );
}

/// Print information and every setting, each on its own after a preamble with
/// no raster-mode switch: nothing later in the stream does the refusing.
#[test]
fn settings_without_raster_mode_are_refused() {
    let good = small_job();
    let settings: [(&str, &[u8]); 5] = [
        ("print information", &good[AT_INFO..AT_VARIOUS]),
        ("various mode", b"\x1biM\x40"),
        ("cut every", b"\x1biA\x01"),
        ("expanded mode", b"\x1biK\x08"),
        ("margin", b"\x1bid\x23\x00"),
    ];
    let mut d = QlDecoder::new(SMALL);
    for (name, command) in settings {
        let mut bytes = good[..AT_SWITCH].to_vec();
        bytes.extend_from_slice(command);
        let error = d.push(&bytes).unwrap_err().error;
        assert_eq!(
            (error.kind, error.at),
            (Kind::NotRasterMode, AT_SWITCH as u64),
            "{name}"
        );
        d.reset();
    }
}

/// A good page followed by junk in one push is reported, then the junk.
#[test]
fn a_page_before_junk_is_not_lost() {
    let mut bytes = small_job();
    bytes.push(0xFF);
    let mut d = QlDecoder::new(SMALL);
    let failed = d.push(&bytes).unwrap_err();
    assert_eq!(failed.error.kind, Kind::UnknownCommand);
    assert!(matches!(failed.events.last(), Some(DecodedEvent::Page(_))));
}
