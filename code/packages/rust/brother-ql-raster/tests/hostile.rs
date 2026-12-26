//! Refused jobs, every status byte value, truncated replies.

mod common;

use brother_ql_lang::Tape;
use brother_ql_raster::*;
use common::*;
use print_raster::RasterSpec;
use printer_dialect::{DialectError, FrameError, JobHeader, JobPhase, StreamDialect, Verdict};
use printer_model::{CutChoice, JobTag, JobTicket, Quality};

fn begin(
    specs: &[RasterSpec],
    ticket: &JobTicket,
    dialect: &mut Ql800,
) -> Result<(), DialectError> {
    let tag = JobTag::new("t").unwrap();
    let header = JobHeader {
        tag: &tag,
        page_count: specs.len() as u32,
        page_specs: specs,
    };
    dialect.begin_job(&header, &media(62), ticket).map(|_| ())
}

#[test]
fn jobs_refused_before_any_byte() {
    let ok = RasterSpec::mono(696, 150, 300);
    let d = &mut Ql800::new(ModelLimits::QL_800);
    let t = JobTicket::default();
    assert_eq!(begin(&[ok], &t, d), Ok(()));
    assert_eq!(begin(&[], &t, d), Err(DialectError::EmptyPage));
    let cases = [
        (RasterSpec::mono(0, 5, 300), DialectError::EmptyPage),
        (RasterSpec::mono(5, 0, 300), DialectError::EmptyPage),
        (
            RasterSpec::mono(697, 5, 300),
            DialectError::TooWide { page: 1, max: 696 },
        ),
        (
            RasterSpec::mono(5, 11_812, 300),
            DialectError::TooLong {
                page: 1,
                max: 11_811,
            },
        ),
        (
            RasterSpec::mono(5, 5, 600),
            DialectError::WrongResolution { page: 1 },
        ),
    ];
    for (spec, want) in cases {
        assert_eq!(begin(&[ok, spec], &t, d), Err(want));
    }
    for copies in [0, 1000, u16::MAX] {
        let t = JobTicket {
            copies,
            ..JobTicket::default()
        };
        assert_eq!(begin(&[ok], &t, d), Err(DialectError::BadCopies));
    }
    let mut end_of_job = JobTicket::default();
    end_of_job.finishing.cut = CutChoice::EndOfJob;
    let draft = JobTicket {
        quality: Quality::Draft,
        ..JobTicket::default()
    };
    let mut vendor = JobTicket::default();
    vendor.vendor.insert("x", b"1").unwrap();
    for t in [end_of_job, draft, vendor] {
        assert_eq!(begin(&[ok], &t, d), Err(DialectError::UnsupportedOption));
    }
    let mut packed = Ql800::new(ModelLimits::QL_800);
    packed.compression = Compression::PackBits;
    assert_eq!(
        begin(&[ok], &t, &mut packed),
        Err(DialectError::UnsupportedOption)
    );
}

/// The feed margin is the medium's: one the model does not have, or that was
/// never filled in, is refused rather than replaced.
#[test]
fn a_medium_with_an_unknown_margin_is_refused() {
    let tag = JobTag::new("t").unwrap();
    let specs = [RasterSpec::mono(8, 8, 300)];
    let header = JobHeader {
        tag: &tag,
        page_count: 1,
        page_specs: &specs,
    };
    for margin in [0, 34, 1501, u32::MAX] {
        let mut m = media(62);
        m.offset_y_px = margin;
        assert!(matches!(
            Ql800::new(ModelLimits::QL_800).begin_job(&header, &m, &JobTicket::default()),
            Err(DialectError::UnsupportedMedia)
        ));
    }
    // A configured margin outside the model's publishes no medium at all.
    let mut odd = Ql800::new(ModelLimits::QL_800);
    odd.feed_margin_dots = 34;
    assert!(odd.capabilities(&identity()).media.resolved.is_empty());
}

/// A model this encoder cannot serve takes no job; a sound one that allows
/// fewer pages holds the job to them.
#[test]
fn an_odd_model_is_refused_and_the_page_cap_holds() {
    let tag = JobTag::new("t").unwrap();
    let specs = [RasterSpec::mono(8, 8, 300); 2];
    let header = JobHeader {
        tag: &tag,
        page_count: 2,
        page_specs: &specs,
    };
    let sound = ModelLimits::QL_800;
    for model in [
        ModelLimits {
            line_bytes: 162,
            ..sound
        },
        ModelLimits {
            max_pages: 0,
            ..sound
        },
        ModelLimits {
            min_lines: 20_000,
            ..sound
        },
        ModelLimits {
            tapes: &[],
            ..sound
        },
        // A preamble this encoder does not write.
        ModelLimits {
            min_invalidate: 500,
            ..sound
        },
        ModelLimits {
            min_invalidate: 0,
            max_invalidate: 399,
            ..sound
        },
        // Pins that are not where this encoder puts them.
        ModelLimits {
            tapes: &[Tape {
                width_mm: 62,
                right_pins: 13,
                print_pins: 696,
            }],
            ..sound
        },
        ModelLimits {
            tapes: &[Tape {
                width_mm: 62,
                right_pins: 12,
                print_pins: 695,
            }],
            ..sound
        },
    ] {
        let mut d = Ql800::new(model);
        assert!(d.capabilities(&identity()).media.resolved.is_empty());
        assert!(matches!(
            d.begin_job(&header, &media(62), &JobTicket::default()),
            Err(DialectError::UnsupportedMedia)
        ));
    }
    for (copies, ok) in [(499, true), (500, false), (999, false)] {
        let ticket = JobTicket {
            copies,
            ..JobTicket::default()
        };
        let got = Ql800::new(sound).begin_job(&header, &media(62), &ticket);
        assert_eq!(got.is_ok(), ok, "{copies}");
    }
}

/// The gate counts lines: a job one line off is refused, and stays refused.
#[test]
fn the_gate_refuses_a_miscounted_job() {
    use command_stream::validate::JobValidator;
    use printer_dialect::{Expectations, ValidatorFactory};
    let bytes = encode(&[page(8, 8)], &JobTicket::default(), 62, &[512]).unwrap();
    let gate = QlGate {
        model: ModelLimits::QL_800,
    };
    let expect = |lines| Expectations {
        pages: 1,
        raster_lines: lines,
        loaded_width_mm: None,
    };
    for (lines, ok) in [(Some(150), true), (None, true), (Some(151), false)] {
        let mut v = gate.for_job(&expect(lines)).unwrap();
        v.push(&bytes).unwrap();
        let first = v.finish();
        assert_eq!(first.is_ok(), ok, "{lines:?}");
        if let Err(e) = first {
            // The same refusal from then on, not the inner validator's own.
            assert_eq!(v.finish(), Err(e));
            assert_eq!(v.push(&[]), Err(e));
            assert_eq!(v.push(&bytes), Err(e));
            v.reset();
            assert!(v.push(&bytes).is_ok());
        }
    }
}

#[test]
fn a_medium_the_printer_does_not_have_is_refused() {
    let tag = JobTag::new("t").unwrap();
    let specs = [RasterSpec::mono(8, 8, 300)];
    let header = JobHeader {
        tag: &tag,
        page_count: 1,
        page_specs: &specs,
    };
    let mut wrong = media(62);
    wrong.media.width = print_media::Hmm(6100);
    let mut fine = media(62);
    fine.dpi_x = 600;
    for m in [wrong, fine] {
        assert!(matches!(
            Ql800::new(ModelLimits::QL_800).begin_job(&header, &m, &JobTicket::default()),
            Err(DialectError::UnsupportedMedia)
        ));
    }
    assert_eq!(media_continuous(0, &ModelLimits::QL_800), None);
    assert_eq!(media_continuous(255, &ModelLimits::QL_800), None);
}

#[test]
fn replies_truncated_at_every_offset_and_every_byte_value() {
    let mut d = Ql800::new(ModelLimits::QL_800);
    let good = encode_status(&idle_status(62));
    for n in 0..32 {
        let framed = d.frame_status(&good[..n]);
        assert_eq!((framed.consumed, framed.frame), (0, None), "{n}");
        assert!(matches!(
            parse_status(&good[..n]),
            Err(StatusError::Length { .. })
        ));
    }
    for at in 0..32 {
        for value in 0..=255u8 {
            let mut bytes = good;
            bytes[at] = value;
            match parse_status(&bytes) {
                Ok(s) => {
                    let report = d.interpret(&s, JobPhase::Preflight);
                    // Ready only with no error bit and no error status.
                    assert!(!report.status.is_ready() || (s.errors.0 == 0 && bytes[18] != 2));
                }
                Err(e) => assert!(at < 3, "{e:?} at {at}"),
            }
        }
    }
    let framed = d.frame_status(&[0x55; 40]);
    assert_eq!(framed.frame, Some(Err(FrameError::Unrecognised)));
    assert_eq!(framed.consumed, 1);
}

#[test]
fn verdicts_and_cooling_memory() {
    let mut d = Ql800::new(ModelLimits::QL_800);
    let phase = JobPhase::Sending { page: 0 };
    let mut s = idle_status(62);
    let mut verdict = |kind, ql_phase, notification, d: &mut Ql800| {
        s.kind = kind;
        s.phase = ql_phase;
        s.notification = notification;
        d.interpret(&s, phase)
    };
    use Notification as N;
    use Phase as P;
    use StatusKind as K;
    let rows = [
        (K::Completed, P::Printing, N::None, Verdict::PageDone),
        (K::PhaseChange, P::Receiving, N::None, Verdict::ReadyForNext),
        (K::PhaseChange, P::Printing, N::None, Verdict::Busy),
        (K::TurnedOff, P::Receiving, N::None, Verdict::Lost),
        (K::Error, P::Receiving, N::None, Verdict::Error),
        (K::Reply, P::Receiving, N::None, Verdict::Continue),
        (K::Other(9), P::Other(9), N::Other(9), Verdict::Continue),
    ];
    for (k, p, n, want) in rows {
        assert_eq!(verdict(k, p, n, &mut d).verdict, want);
    }
    let cooling = verdict(K::Notification, P::Printing, N::CoolingStarted, &mut d);
    assert_eq!(cooling.verdict, Verdict::Extend);
    let still = verdict(K::Reply, P::Receiving, N::None, &mut d);
    assert_eq!(still.status.reasons.as_slice().len(), 1);
    let done = verdict(K::Notification, P::Printing, N::CoolingFinished, &mut d);
    assert!(done.status.reasons.as_slice().is_empty());
}

#[test]
fn a_tiny_buffer_is_refused() {
    use printer_dialect::{EncodeError, JobEncoder};
    let tag = JobTag::new("t").unwrap();
    let specs = [RasterSpec::mono(8, 8, 300)];
    let header = JobHeader {
        tag: &tag,
        page_count: 1,
        page_specs: &specs,
    };
    let mut e = Ql800::new(ModelLimits::QL_800)
        .begin_job(&header, &media(62), &JobTicket::default())
        .unwrap();
    let mut j = job(vec![page(8, 8)]);
    assert_eq!(
        e.next(&mut j, &mut [0; 511]),
        Err(EncodeError::BufferTooSmall)
    );
    // A page that changed shape since it was accepted.
    let mut changed = job(vec![page(8, 9)]);
    assert_eq!(
        e.next(&mut changed, &mut [0; 512])
            .and_then(|_| e.next(&mut changed, &mut [0; 512])),
        Err(EncodeError::SpecChanged)
    );
}

#[test]
fn every_unsupported_ticket_option_and_page_shape_is_refused() {
    use print_media::{Orientation, Sides};
    use print_raster::PixelLayout;
    use printer_model::ColorMode;
    let ok = RasterSpec::mono(8, 8, 300);
    let d = &mut Ql800::new(ModelLimits::QL_800);
    let mut tickets = vec![JobTicket::default(); 5];
    tickets[0].orientation = Orientation::Landscape;
    tickets[1].sides = Sides::TwoLongEdge;
    tickets[2].color = ColorMode::Color;
    tickets[3].finishing.staple = true;
    tickets[4].finishing.punch = true;
    for t in &tickets {
        assert_eq!(begin(&[ok], t, d), Err(DialectError::UnsupportedOption));
    }
    let mut grey = ok;
    grey.layout = PixelLayout::Gray8;
    assert_eq!(
        begin(&[grey], &JobTicket::default(), d),
        Err(DialectError::UnsupportedInput)
    );
    // A header whose page count is not its specs'.
    let tag = JobTag::new("t").unwrap();
    let header = JobHeader {
        tag: &tag,
        page_count: 2,
        page_specs: &[ok],
    };
    assert!(matches!(
        d.begin_job(&header, &media(62), &JobTicket::default()),
        Err(DialectError::UnsupportedInput)
    ));
}

/// Pass-through bytes are not a page of rows.
#[test]
fn a_page_that_is_not_rows_stops_the_job() {
    use printer_dialect::{EncodeError, JobEncoder};
    use printer_model::{ByteSource, DeviceJob, DocumentFormat, JobSourceError, PageData};
    struct Empty;
    impl ByteSource for Empty {
        fn read(&mut self, _: &mut [u8]) -> Result<usize, JobSourceError> {
            Ok(0)
        }
    }
    struct Bytes(JobTag);
    impl DeviceJob for Bytes {
        fn tag(&self) -> &JobTag {
            &self.0
        }
        fn page_count(&self) -> u32 {
            1
        }
        fn open_page(&mut self, _: u32) -> Result<PageData, JobSourceError> {
            Ok(PageData::Encoded {
                format: DocumentFormat::Pdf,
                bytes: Box::new(Empty),
            })
        }
    }
    let tag = JobTag::new("t").unwrap();
    let specs = [RasterSpec::mono(8, 8, 300)];
    let header = JobHeader {
        tag: &tag,
        page_count: 1,
        page_specs: &specs,
    };
    let mut e = Ql800::new(ModelLimits::QL_800)
        .begin_job(&header, &media(62), &JobTicket::default())
        .unwrap();
    assert_eq!(
        e.next(&mut Bytes(tag), &mut [0; 512]),
        Err(EncodeError::SpecChanged)
    );
}

/// Every buffer size over two lines' worth, so that each command meets the end
/// of a buffer: the bytes do not change.
#[test]
fn every_buffer_size_gives_the_same_bytes() {
    let pages = [page(8, 8), page(8, 8)];
    let t = JobTicket::default();
    let whole = encode(&pages, &t, 62, &[1 << 16]).unwrap();
    for size in 512..1100 {
        assert_eq!(encode(&pages, &t, 62, &[size]).unwrap(), whole, "{size}");
    }
}

/// Every media type, status type, phase and notification byte survives the
/// codec, including the spellings the printer itself uses.
#[test]
fn every_status_field_value_round_trips() {
    for at in [11, 18, 19, 22] {
        for value in 0..=255u8 {
            let mut raw = encode_status(&idle_status(62));
            raw[at] = value;
            let status = parse_status(&raw).unwrap();
            assert_eq!(encode_status(&status), raw, "{at} {value:#x}");
        }
    }
    assert!(idle_status(0).media.is_none());
    assert!(to_printer_status(&idle_status(0), &ModelLimits::QL_800)
        .loaded_media
        .is_none());
}

/// A reply cut at any offset, and another right behind it: the second is
/// delivered, however the bytes are chunked.
#[test]
fn a_cut_reply_never_swallows_the_next() {
    use printer_dialect::testing::frame_all;
    let mut first = idle_status(62);
    first.kind = StatusKind::PhaseChange;
    first.phase = Phase::Printing;
    let mut second = idle_status(62);
    second.kind = StatusKind::Completed;
    for cut in 0..32 {
        let mut stream = encode_status(&first)[..cut].to_vec();
        stream.extend(encode_status(&second));
        for chunk in [1, 7, stream.len()] {
            let mut d = Ql800::new(ModelLimits::QL_800);
            let (frames, _) = frame_all(&mut d, &stream, chunk);
            let want = parse_status(&encode_status(&second)).unwrap();
            assert_eq!(frames, vec![want], "cut {cut}, chunk {chunk}");
        }
    }
}

/// A cooling notice does not outlive the printer being turned off, or the job.
#[test]
fn the_cooling_warning_is_cleared() {
    let mut hot = idle_status(62);
    hot.kind = StatusKind::Notification;
    hot.notification = Notification::CoolingStarted;
    let mut off = idle_status(62);
    off.kind = StatusKind::TurnedOff;
    let reasons = |d: &mut Ql800, s: &QlStatus| {
        let report = d.interpret(s, JobPhase::Preflight);
        report.status.reasons.as_slice().len()
    };
    let mut d = Ql800::new(ModelLimits::QL_800);
    assert_eq!(reasons(&mut d, &hot), 1);
    assert_eq!(reasons(&mut d, &off), 0);
    assert_eq!(reasons(&mut d, &idle_status(62)), 0);
    assert_eq!(reasons(&mut d, &hot), 1);
    begin(
        &[RasterSpec::mono(8, 8, 300)],
        &JobTicket::default(),
        &mut d,
    )
    .unwrap();
    assert_eq!(reasons(&mut d, &idle_status(62)), 0);
}
