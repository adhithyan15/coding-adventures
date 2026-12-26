//! The toy language's own parsers against hostile and random bytes, and each
//! fault of `FaultyDialect`: injected, seen, and gone on the next job.

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use command_stream::validate::JobValidator;
use fault_plan::FaultPlan;
use print_media::{Orientation, Sides};
use print_raster::{PixelLayout, Raster, RasterError, RasterLimits, RasterSpec, RowSource};
use printer_dialect::testing::toy::*;
use printer_dialect::testing::{drain_encoder, frame_all, DialectEffect, DialectOp, FaultyDialect};
use printer_dialect::*;
use printer_model::testing::ScriptedJob;
use printer_model::{
    BoundedText, ColorMode, Completion, DeviceAddress, DeviceIdentity, DeviceJob, JobSourceError,
    JobTag, JobTicket, PageData,
};

coding_adventures_test_bootstrap::install_counting_allocator!();

fn identity() -> DeviceIdentity {
    DeviceIdentity::new(DeviceAddress::Usb {
        bus_path: BoundedText::cut("2-1"),
    })
}

fn job() -> ScriptedJob {
    let page = Raster::new(
        RasterSpec::mono(TOY_WIDTH_PX, 30, TOY_DPI),
        RasterLimits::DEFAULT,
    )
    .unwrap();
    ScriptedJob::new(JobTag::new("t").unwrap(), vec![page.clone(), page])
}

fn begin<D: StreamDialect>(
    d: &mut D,
    job: &ScriptedJob,
    ticket: &JobTicket,
) -> Result<(D::Encoder, Expectations), DialectError> {
    let specs = [RasterSpec::mono(TOY_WIDTH_PX, 30, TOY_DPI); 2];
    let header = JobHeader {
        tag: job.tag(),
        page_count: 2,
        page_specs: &specs,
    };
    let media = d.capabilities(&identity()).media.resolved.remove(0);
    let encoder = d.begin_job(&header, &media, ticket)?;
    Ok((encoder, d.expectations(&header, &media, ticket)))
}

fn validate(expect: Expectations, bytes: &[u8]) -> bool {
    let mut v = ToyGate.for_job(&expect).unwrap();
    v.push(bytes).is_ok() && v.finish().is_ok()
}

#[test]
fn every_fault_of_the_faulty_dialect_is_visible_and_passes() {
    let clean = {
        let mut d = ToyDialect::default();
        let mut j = job();
        let (mut e, _) = begin(&mut d, &j, &JobTicket::default()).unwrap();
        drain_encoder(&mut e, &mut j, &[512]).unwrap()
    };
    let effects = [
        DialectEffect::Source,
        DialectEffect::SpecChanged,
        DialectEffect::Corrupt { at: 0 },
        DialectEffect::Corrupt { at: 9_999 },
        DialectEffect::Truncate,
    ];
    // On the first call, and twice in the middle of the job.
    for (effect, skip) in effects
        .into_iter()
        .flat_map(|effect| [0, 1, 3].map(|skip| (effect, skip)))
    {
        let mut plan = FaultPlan::new();
        plan.queue_after(DialectOp::Encode, skip, effect);
        let mut d = FaultyDialect::new(ToyDialect::default(), plan);
        assert_eq!(d.name(), "toy");
        assert!(d.completion_needs_busy());
        assert_eq!(d.connect_bytes(&identity()), b"");
        assert_eq!(d.pending(), 1);
        let mut j = job();
        let (mut e, expect) = begin(&mut d, &j, &JobTicket::default()).unwrap();
        let mut out = [0; 512];
        let failure = match effect {
            DialectEffect::Source => Some(EncodeError::Source(JobSourceError::Unavailable)),
            DialectEffect::SpecChanged => Some(EncodeError::SpecChanged),
            _ => None,
        };
        match failure {
            Some(error) => {
                for _ in 0..skip {
                    assert!(matches!(e.next(&mut j, &mut out), Ok(Emit::Bytes { .. })));
                }
                // The failure, and the same one from then on.
                for _ in 0..3 {
                    assert_eq!(e.next(&mut j, &mut out), Err(error), "{effect:?} {skip}");
                }
            }
            // A lie about the bytes: the second opinion must see it.
            None => {
                let bytes = drain_encoder(&mut e, &mut j, &[512]).unwrap();
                assert_ne!(bytes, clean, "{effect:?} {skip}");
                if effect == (DialectEffect::Corrupt { at: 0 }) || effect == DialectEffect::Truncate
                {
                    assert!(!validate(expect, &bytes), "{effect:?} {skip}");
                }
            }
        }
        assert_eq!(d.pending(), 0);
        // Recovery: the next job from the same dialect is clean.
        let mut j = job();
        let (mut e, expect) = begin(&mut d, &j, &JobTicket::default()).unwrap();
        let bytes = drain_encoder(&mut e, &mut j, &[512]).unwrap();
        assert_eq!(bytes, clean);
        assert!(validate(expect, &bytes));
    }
}

#[test]
fn the_faulty_dialect_passes_replies_through() {
    let mut d = FaultyDialect::new(ToyDialect::default(), FaultPlan::new());
    let mut out = [0; 512];
    d.reset_framing();
    assert_eq!(
        d.status_request(&identity(), JobPhase::Idle, &mut out),
        Some(4)
    );
    assert_eq!(out[..4], TOY_QUERY);
    assert_eq!(d.status_model(&identity()), ToyDialect::REPORTED);
    let reply = toy_reply(TOY_MODEL, event::IDLE, 0, TOY_WIDTH_MM);
    let (frames, errors) = frame_all(&mut d, &[&[0][..], &reply].concat(), 3);
    assert_eq!((frames.len(), errors), (1, 1));
    let report = d.interpret(&frames[0], JobPhase::Idle);
    assert_eq!(report.verdict, Verdict::Idle);
    assert_eq!(report.model, ModelMatch::Expected);
}

#[test]
fn the_validator_refuses_each_breach_and_stays_refused_until_reset() {
    let expect = Expectations {
        pages: 1,
        raster_lines: Some(1),
        loaded_width_mm: Some(TOY_WIDTH_MM),
    };
    let cmd = |op: u8, payload: &[u8]| {
        let mut v = vec![0xA5, op, payload.len() as u8, 0];
        v.extend_from_slice(payload);
        v
    };
    let j = cmd(b'J', &1u32.to_le_bytes());
    let p = cmd(b'P', &[8, 0, 1, 0]);
    let r = cmd(b'R', &[0xFF]);
    let e = cmd(b'E', &[1]);
    let good = [&j[..], &p, &r, &e].concat();
    assert!(validate(expect, &good));
    assert_eq!(
        toy_command_ends(&good).map(|e| e.len()),
        Some(4),
        "the decoder reads it"
    );
    for (rule, bytes) in [
        ("TOY-MARK", vec![0]),
        ("TOY-ORDER", p.clone()),
        ("TOY-COUNT", cmd(b'J', &2u32.to_le_bytes())),
        ("TOY-SHAPE", [&j[..], &cmd(b'P', &[0, 0, 1, 0])].concat()),
        ("TOY-SHAPE", [&j[..], &cmd(b'P', &[0x41, 1, 1, 0])].concat()),
        ("TOY-ORDER", [&j[..], &p, &cmd(b'R', &[0, 0])].concat()),
        ("TOY-LAST", [&j[..], &p, &r, &cmd(b'E', &[0])].concat()),
        ("TOY-COUNT", cmd(b'J', &0u32.to_le_bytes())),
        ("TOY-SHAPE", [&j[..], &cmd(b'P', &[8, 0, 0, 0])].concat()),
        ("TOY-ORDER", [&j[..], &p, &r, &r].concat()),
        ("TOY-ORDER", [&good[..], &j].concat()),
    ] {
        let mut v = ToyGate.for_job(&expect).unwrap();
        let err = v.push(&bytes).unwrap_err();
        assert_eq!(err.rule.0, rule, "{bytes:?}");
        assert_eq!(v.push(&good), Err(err));
        assert_eq!(v.finish(), Err(err));
        v.reset();
        v.push(&good).unwrap();
        assert!(v.finish().unwrap().media_checked);
        assert_eq!(v.finish().unwrap_err().rule.0, "TOY-FINISHED");
    }
    // Truncated at every offset.
    for end in 0..good.len() {
        assert!(!validate(expect, &good[..end]), "{end}");
    }
    let wrong = Expectations {
        loaded_width_mm: Some(25),
        ..expect
    };
    assert!(!validate(wrong, &good));
    assert!(toy_command_ends(&good[..3]).is_none());
}

#[test]
fn tickets_and_shapes_the_toy_printer_cannot_do_are_refused() {
    let j = job();
    let mut d = ToyDialect::default();
    let ticket = |edit: fn(&mut JobTicket)| {
        let mut t = JobTicket::default();
        edit(&mut t);
        t
    };
    for (t, want) in [
        (ticket(|t| t.copies = 0), DialectError::BadCopies),
        (ticket(|t| t.copies = 1_000), DialectError::BadCopies),
        (
            ticket(|t| t.finishing.punch = true),
            DialectError::UnsupportedOption,
        ),
        (
            ticket(|t| t.finishing.staple = true),
            DialectError::UnsupportedOption,
        ),
        (
            ticket(|t| t.orientation = Orientation::Landscape),
            DialectError::UnsupportedOption,
        ),
        (
            ticket(|t| t.sides = Sides::TwoLongEdge),
            DialectError::UnsupportedOption,
        ),
        (
            ticket(|t| t.color = ColorMode::Color),
            DialectError::UnsupportedOption,
        ),
        (
            ticket(|t| {
                t.vendor.insert("a", b"b").unwrap();
            }),
            DialectError::UnsupportedOption,
        ),
    ] {
        assert_eq!(begin(&mut d, &j, &t).map(|_| ()), Err(want));
    }
    let media = d.capabilities(&identity()).media.resolved.remove(0);
    let mut shape = |count: u32, specs: &[RasterSpec], media: &ResolvedMedia| {
        let header = JobHeader {
            tag: j.tag(),
            page_count: count,
            page_specs: specs,
        };
        d.begin_job(&header, media, &JobTicket::default())
            .map(|_| ())
            .unwrap_err()
    };
    let ok = RasterSpec::mono(8, 8, TOY_DPI);
    assert_eq!(shape(0, &[], &media), DialectError::EmptyPage);
    let mut gray = ok;
    gray.layout = PixelLayout::Gray8;
    assert_eq!(shape(1, &[gray], &media), DialectError::UnsupportedInput);
    let mut oblong = ok;
    oblong.resolution.y_dpi = 300;
    assert_eq!(
        shape(1, &[oblong], &media),
        DialectError::WrongResolution { page: 0 }
    );
    assert_eq!(
        shape(1, &[RasterSpec::mono(8, 0, TOY_DPI)], &media),
        DialectError::EmptyPage
    );
    assert_eq!(shape(2, &[ok], &media), DialectError::UnsupportedInput);
    assert_eq!(
        shape(1, &[RasterSpec::mono(8, 8, 300)], &media),
        DialectError::WrongResolution { page: 0 }
    );
    assert_eq!(
        shape(1, &[RasterSpec::mono(0, 8, TOY_DPI)], &media),
        DialectError::EmptyPage
    );
    assert_eq!(
        shape(1, &[RasterSpec::mono(321, 8, TOY_DPI)], &media),
        DialectError::TooWide { page: 0, max: 320 }
    );
    assert_eq!(
        shape(1, &[RasterSpec::mono(8, 10_001, TOY_DPI)], &media),
        DialectError::TooLong {
            page: 0,
            max: 10_000
        }
    );
    let mut other = media.clone();
    other.printable_width_px += 1;
    assert_eq!(shape(1, &[ok], &other), DialectError::UnsupportedMedia);
    // Too small a buffer is an error, not a short write.
    let mut j = job();
    let (mut e, _) = begin(&mut d, &j, &JobTicket::default()).unwrap();
    assert_eq!(
        e.next(&mut j, &mut [0; 511]),
        Err(EncodeError::BufferTooSmall)
    );
}

/// E4 (PRN03): replies and jobs from random bytes, 10,000 cases, with heap
/// and progress budgets.
#[test]
fn fuzz_replies_and_jobs() {
    let good = {
        let mut d = ToyDialect::default();
        let mut j = job();
        let (mut e, _) = begin(&mut d, &j, &JobTicket::default()).unwrap();
        drain_encoder(&mut e, &mut j, &[512]).unwrap()
    };
    let seeds = vec![
        good[..200].to_vec(),
        toy_reply(TOY_MODEL, 3, 0, TOY_WIDTH_MM).to_vec(),
    ];
    let options = FuzzOptions {
        max_iterations: 10_000,
        seed: 0x0D10_0003,
        max_input_len: 4096,
        base_energy: 10,
    };
    let report = fuzz_target(&seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                let mut d = ToyDialect::default();
                let chunk = 1 + usize::from(input.first().copied().unwrap_or(0) % 40);
                // `frame_all` asserts progress and never over-consuming.
                let (frames, errors) = frame_all(&mut d, input, chunk);
                for f in &frames {
                    coverage.record_edge(d.interpret(f, JobPhase::Idle).verdict as usize);
                }
                coverage.record_edge(16 + errors.min(64));
                let expect = Expectations {
                    pages: 2,
                    raster_lines: None,
                    loaded_width_mm: None,
                };
                let mut v = ToyGate.for_job(&expect).unwrap();
                for piece in input.chunks(chunk) {
                    if v.push(piece).is_err() {
                        break;
                    }
                }
                let _ = v.finish();
                let _ = toy_command_ends(input);
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec!["toy".into()],
            },
            Ok(()) if stats.is_none_or(|s| s.bytes_allocated > 1 << 20) => FuzzOutcome::Oom,
            Ok(()) => FuzzOutcome::Pass,
        }
    });
    assert_eq!(report.iterations, 10_000);
    assert!(report.is_clean(), "ooms={}", report.ooms);
}

/// DI-P6: an encoder that failed stays failed, even with a sound job, so
/// nothing can quietly carry on with a gap in the bytes; one that finished
/// stays finished.
#[test]
fn a_failed_encoder_stays_failed_and_a_finished_one_stays_finished() {
    let mut d = ToyDialect::default();
    let mut j = job();
    let (mut e, _) = begin(&mut d, &j, &JobTicket::default()).unwrap();
    let mut out = [0; 512];
    j.fail_opening(0, printer_model::testing::JobFault::OpenFails);
    let first = e.next(&mut j, &mut out).unwrap_err();
    assert_eq!(e.next(&mut job(), &mut out), Err(first));
    let mut j = job();
    let (mut e, _) = begin(&mut d, &j, &JobTicket::default()).unwrap();
    drain_encoder(&mut e, &mut j, &[512]).unwrap();
    assert_eq!(e.next(&mut j, &mut out), Ok(Emit::Done));
}

/// PRN03 contract 6: a dialect whose status model does not report completion
/// never says a page or a job is done, whatever bytes arrive.
#[test]
fn without_reported_completion_nothing_is_ever_done() {
    for completion in [Completion::None, Completion::InferredFromIdle] {
        let mut model = ToyDialect::REPORTED;
        model.completion = completion;
        let mut d = ToyDialect::new(model);
        for code in [event::PAGE_DONE, event::JOB_DONE] {
            let reply = toy_reply(TOY_MODEL, code, 0, TOY_WIDTH_MM);
            let report = d.interpret(&reply, JobPhase::Idle);
            assert_eq!(report.verdict, Verdict::Continue, "{completion:?} {code}");
        }
    }
}

/// Only the device's report may say what is loaded (the engine fills it in),
/// so the dialect's own expectations never claim a media check.
#[test]
fn the_dialect_never_says_what_is_loaded() {
    let mut d = ToyDialect::default();
    let mut j = job();
    let (mut e, expect) = begin(&mut d, &j, &JobTicket::default()).unwrap();
    assert_eq!(expect.loaded_width_mm, None);
    let bytes = drain_encoder(&mut e, &mut j, &[512]).unwrap();
    let mut v = ToyGate.for_job(&expect).unwrap();
    v.push(&bytes).unwrap();
    assert!(!v.finish().unwrap().media_checked);
}

/// A job source that panics, on opening the second page or half way down it.
struct Panics {
    inner: ScriptedJob,
    on_open: bool,
}

struct PanicRows(RasterSpec, u32);

impl RowSource for PanicRows {
    fn spec(&self) -> RasterSpec {
        self.0
    }
    fn next_row(&mut self, _: &mut [u8]) -> Result<bool, RasterError> {
        assert!(self.1 > 0, "row source panics");
        self.1 -= 1;
        Ok(true)
    }
}

impl DeviceJob for Panics {
    fn tag(&self) -> &JobTag {
        self.inner.tag()
    }
    fn page_count(&self) -> u32 {
        self.inner.page_count()
    }
    fn open_page(&mut self, index: u32) -> Result<PageData, JobSourceError> {
        if index == 0 {
            return self.inner.open_page(index);
        }
        assert!(!self.on_open, "open_page panics");
        let spec = RasterSpec::mono(TOY_WIDTH_PX, 30, TOY_DPI);
        Ok(PageData::Rows(Box::new(PanicRows(spec, 15))))
    }
}

/// DI-P6: a panic out of the job source, caught by the caller, leaves the
/// encoder failed. It does not carry on from where it was.
#[test]
fn a_panic_in_the_source_leaves_the_encoder_failed() {
    for on_open in [true, false] {
        let mut d = ToyDialect::default();
        let mut j = Panics {
            inner: job(),
            on_open,
        };
        let (mut e, _) = begin(&mut d, &j.inner, &JobTicket::default()).unwrap();
        let mut out = [0; 512];
        let mut sent = 0;
        let panicked = loop {
            match catch_unwind(AssertUnwindSafe(|| e.next(&mut j, &mut out))) {
                Ok(Ok(Emit::Bytes { len, .. })) => sent += len,
                Ok(other) => panic!("{other:?}"),
                Err(_) => break true,
            }
        };
        assert!(panicked && sent > 0, "mid-job");
        let want = Err(EncodeError::Source(JobSourceError::Unavailable));
        for _ in 0..3 {
            assert_eq!(e.next(&mut job(), &mut out), want, "{on_open}");
        }
    }
}
