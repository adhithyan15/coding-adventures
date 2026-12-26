//! E4: arbitrary reply bytes through framing and interpretation, and
//! byte-decoded pages and tickets through the encoder and the validator.

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use brother_ql_lang::{DecodedEvent, QlDecoder};
use brother_ql_raster::*;
use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use command_stream::validate::JobValidator;
use common::*;
use print_raster::Pixel;
use printer_dialect::testing::frame_all;
use printer_dialect::{
    Emit, Expectations, JobEncoder, JobHeader, JobPhase, StreamDialect, ValidatorFactory,
};
use printer_model::{CutChoice, DeviceJob, JobTicket, Quality};

coding_adventures_test_bootstrap::install_counting_allocator!();

const GATE: QlGate = QlGate {
    model: ModelLimits::QL_800,
};

fn run(
    cases: usize,
    max_len: usize,
    seeds: &[Vec<u8>],
    target: impl Fn(&[u8], &mut dyn FnMut(usize)),
) {
    let options = FuzzOptions {
        max_iterations: cases,
        seed: 0x0D10_0005,
        max_input_len: max_len,
        base_energy: 10,
    };
    let report = fuzz_target(seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                target(input, &mut |edge| coverage.record_edge(edge))
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec!["ql".into()],
            },
            Ok(()) if stats.is_none_or(|s| s.bytes_allocated > HEAP_BUDGET as _) => {
                FuzzOutcome::Oom
            }
            Ok(()) => FuzzOutcome::Pass,
        }
    });
    assert_eq!(report.iterations, cases);
    assert!(
        report.is_clean(),
        "crashes={} ooms={}",
        report.crashes.len(),
        report.ooms
    );
}

#[test]
fn arbitrary_reply_bytes() {
    let good = encode_status(&idle_status(62)).to_vec();
    run(20_000, 200, &[good], |input, edges| {
        let mut d = Ql800::new(ModelLimits::QL_800);
        let chunk = input.first().map_or(1, |&b| usize::from(b % 40) + 1);
        let (frames, errors) = frame_all(&mut d, input, chunk);
        for f in &frames {
            let report = d.interpret(f, JobPhase::Preflight);
            edges(report.verdict as usize);
        }
        edges(16 + frames.len().min(8));
        edges(32 + errors.min(64));
    });
}

/// The full count runs in release (the BUILD runs both): debug reads every
/// dot back and takes minutes.
const ENCODER_CASES: usize = if cfg!(debug_assertions) {
    1_000
} else {
    10_000
};

/// PRN04's heap budget for one case.
const HEAP_BUDGET: usize = 2 << 20;

/// The most encoder calls any case below may need: a step budget, so that an
/// encoder that stops making progress is a failure and not a hang.
const MAX_CALLS: usize = 256;

/// E4 for the encoder: byte-decoded tapes, pages, tickets, margins and buffer
/// sizes.
/// Every accepted job passes the independent validator; heap and step budgets
/// hold.
#[test]
fn arbitrary_pages_and_tickets_encode_to_valid_jobs() {
    run(
        ENCODER_CASES,
        64,
        &[vec![100, 0, 200, 1, 0, 1, 2, 3], vec![184, 2, 0, 2, 9, 1]],
        |input, edges| {
            let byte = |i: usize| input.get(i).copied().unwrap_or(0);
            let (width_mm, pins) = [
                (12, 106),
                (29, 306),
                (38, 413),
                (50, 554),
                (54, 590),
                (62, 696),
            ][usize::from(byte(6)) % 6];
            let width = 1 + u32::from(u16::from_le_bytes([byte(0), byte(1)])) % pins;
            // Mostly short pages; some past the 150-line minimum.
            let height = 1 + u32::from(byte(2)) % if byte(5) % 8 == 0 { 256 } else { 16 };
            let mut p = page(width, height);
            for dot in input.get(10..).unwrap_or(&[]).chunks(2) {
                p.set(
                    i64::from(dot[0]) * 3,
                    i64::from(dot.get(1).copied().unwrap_or(0)),
                    Pixel::Mono(true),
                )
                .unwrap();
            }
            let mut ticket = JobTicket {
                copies: 1 + u16::from(byte(3) % 3),
                quality: match byte(7) % 2 {
                    0 => Quality::High,
                    _ => Quality::Standard,
                },
                ..JobTicket::default()
            };
            if byte(7) & 2 != 0 {
                ticket.finishing.cut = CutChoice::None;
            }
            let mut medium = media(width_mm);
            medium.offset_y_px = 35 + u32::from(u16::from_le_bytes([byte(8), byte(9)])) % 1466;
            let chunk = 512 + usize::from(byte(4)) * 64;
            let specs = [p.spec()];
            let mut j = job(vec![p.clone()]);
            let tag = *j.tag();
            let header = JobHeader {
                tag: &tag,
                page_count: 1,
                page_specs: &specs,
            };
            let mut encoder = Ql800::new(ModelLimits::QL_800)
                .begin_job(&header, &medium, &ticket)
                .unwrap();
            let mut v = GATE
                .for_job(&Expectations {
                    pages: u32::from(ticket.copies),
                    raster_lines: None,
                    loaded_width_mm: Some(width_mm),
                })
                .unwrap();
            let mut out = vec![0; chunk];
            let mut calls = 0;
            let mut sent = Vec::new();
            loop {
                calls += 1;
                assert!(calls <= MAX_CALLS, "step budget");
                match encoder.next(&mut j, &mut out).unwrap() {
                    Emit::Bytes { len, .. } => {
                        v.push(&out[..len]).unwrap();
                        sent.extend_from_slice(&out[..len]);
                    }
                    Emit::Done => break,
                }
            }
            let summary = v.finish().unwrap();
            // LG-P3: what a printer makes of the bytes is the intended image.
            let mut printer = QlDecoder::new(ModelLimits::QL_800);
            let mut printed = 0;
            for event in printer.push(&sent).unwrap() {
                let DecodedEvent::Page(got) = event else {
                    continue;
                };
                printed += 1;
                assert_eq!(got.height(), height.max(150) as usize);
                for y in 0..got.height() {
                    for x in 0..pins as usize {
                        let want = p.get(x as u32, y as u32) == Some(Pixel::Mono(true));
                        assert_eq!(got.dot(x, y), want, "{x},{y}");
                    }
                }
            }
            assert_eq!(printed, usize::from(ticket.copies));
            assert_eq!(
                summary.raster_lines,
                u64::from(height.max(150)) * u64::from(ticket.copies)
            );
            edges(usize::from(height >= 150));
            edges(2 + usize::from(ticket.copies));
            edges(8 + calls.min(64));
        },
    );
}
