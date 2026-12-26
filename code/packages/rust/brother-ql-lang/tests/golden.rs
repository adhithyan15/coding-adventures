//! Bytes a real QL-800 accepted, and the status it sent.

mod common;

use brother_ql_lang::{frame_status, parse_status, table, DecodedEvent, Job, QlDecoder, TABLE};
use command_stream::listing::Listing;
use command_stream::stream::{Event, Mode, StreamParser};
use command_stream::Error;
use common::*;

/// The idle reply observed with 62 mm continuous tape (PRN04).
pub const IDLE: [u8; 32] = [
    0x80, 0x20, 0x42, 0x34, 0x38, 0x30, 0, 0, 0, 0, 0x3E, 0x0A, 0, 0, 0x15, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0x01, 0, 0, 0, 0, 0, 0,
];

#[test]
fn the_table_and_order_are_sound() {
    assert!(TABLE.check());
    assert!(table::ORDER.check());
    assert!(table::INFO.check());
    assert!(MODEL.is_consistent());
    assert!(brother_ql_lang::status::STATUS.check());
    assert_eq!(brother_ql_lang::status::STATUS.fixed_len(), Some(32));
}

#[test]
fn both_hardware_jobs_validate_and_round_trip() {
    for fixture in [CUPS_JOB, IOKIT_JOB] {
        for chunk in [1, 7, 64, 4096, fixture.len()] {
            let summary = validate(HARDWARE, fixture, chunk).unwrap();
            assert_eq!((summary.pages, summary.raster_lines), (1, 170));
            assert_eq!(summary.bytes, 16_247);
            assert!(summary.media_checked);
        }
        let mut out = Vec::new();
        let mut parser = StreamParser::new(&TABLE, Mode::Strict, table::LIMITS);
        parser
            .parse_all::<Error>(fixture, &mut |e| match e {
                Event::Command(n) => {
                    TABLE.encode(n.id, &n.values, n.payload, &table::LIMITS, &mut out)
                }
                Event::Opaque { .. } => unreachable!("strict mode"),
            })
            .unwrap();
        assert_eq!(out, fixture);
    }
}

#[test]
fn the_listing_names_the_commands_and_hides_the_raster() {
    let mut listing = Listing::new(2000);
    let mut parser = StreamParser::new(&TABLE, Mode::Lenient, table::LIMITS);
    parser
        .parse_all::<Error>(IOKIT_JOB, &mut |e| {
            TABLE.describe(&e, &mut listing);
            Ok(())
        })
        .unwrap();
    let text = listing.into_string();
    for part in [
        "Invalidate x400",
        "media=0xa(continuous)",
        "width_mm=0x3e",
        "lines=0xaa",
        "RasterLine length=0x5a payload=[90 bytes]",
        "...[cut]",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
}

#[test]
fn a_built_job_of_two_pages_validates() {
    let bytes = job(2, 150);
    let expect = brother_ql_lang::Expectations {
        pages: 2,
        ..HARDWARE
    };
    assert_eq!(validate(expect, &bytes, 100).unwrap().pages, 2);
}

#[test]
fn the_observed_status_reply() {
    let status = parse_status(&IDLE).unwrap();
    assert_eq!(
        (status.model, status.width_mm, status.media),
        (0x38, 62, 0x0A)
    );
    assert_eq!(
        (
            status.errors,
            status.status_type,
            status.phase,
            status.length_mm
        ),
        (0, 0, 0, 0)
    );
    assert_eq!(status.raw, IDLE);
    let values = brother_ql_lang::status::values(&status).unwrap();
    assert_eq!(
        brother_ql_lang::status::STATUS.encode(&values).unwrap(),
        IDLE
    );
    let mut error = IDLE;
    error[8] = 0x01;
    error[9] = 0x10;
    assert_eq!(parse_status(&error).unwrap().errors, 0x1001);
}

#[test]
fn status_framing_always_makes_progress() {
    assert!(parse_status(&IDLE[..31]).is_err());
    assert!(parse_status(&[&IDLE[..], &[0]].concat()).is_err());
    let stream = [&[0x55, 0x80, 0x21][..], &IDLE, &IDLE[..10]].concat();
    let (mut at, mut found) = (0, 0);
    loop {
        match frame_status(&stream[at..]) {
            (0, _) => break,
            (n, status) => {
                at += n;
                found += usize::from(status.is_some());
            }
        }
    }
    assert_eq!((found, stream.len() - at), (1, 10));
    // Every value of every byte: only the three header bytes can be refused.
    for i in 0..32 {
        for v in 0..=255 {
            let mut bytes = IDLE;
            bytes[i] = v;
            assert_eq!(parse_status(&bytes).is_ok(), i > 2 || bytes[i] == IDLE[i]);
        }
    }
}

#[test]
fn both_hardware_jobs_round_trip_through_the_ast_and_decode() {
    for fixture in [CUPS_JOB, IOKIT_JOB] {
        let job = Job::parse(fixture, &MODEL).unwrap();
        assert_eq!((job.invalidate, job.pages.len()), (400, 1));
        assert_eq!(job.write(&MODEL).unwrap(), fixture);
        let mut decoder = QlDecoder::new(MODEL);
        let events = decoder.push(fixture).unwrap();
        decoder.finish().unwrap();
        let Some(DecodedEvent::Page(page)) = events.last() else {
            panic!("no page");
        };
        assert_eq!((page.width(), page.height()), (696, 170));
        assert!(page.cut && page.last_page && page.first_page);
        assert_eq!(page.to_mono1().len(), 87 * 170);
        assert!(page.to_mono1().iter().any(|&b| b != 0));
        // Outside the page there is no ink.
        assert!(!page.dot(696, 0) && !page.dot(0, 170) && !page.dot(usize::MAX, usize::MAX));
    }
}
