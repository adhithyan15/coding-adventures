//! E4: arbitrary reply bytes from the device, with link faults, for each
//! status model and for the QL: 10,000 cases each.

mod common;
#[allow(dead_code)]
mod toy_printer;

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use common::*;
use device_link::fake::{LinkEffect, LinkOp, MemoryLink};
use device_link::*;
use mono_clock::{SimClock, Wait};
use print_media::{Hmm, MediaRequest};
use print_raster::{Raster, RasterLimits, RasterSpec};
use print_session::{Session, SessionConfig};
use printer_dialect::testing::toy::*;
use printer_model::testing::ScriptedJob;
use printer_model::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

const CASES: usize = 10_000;

/// Says whatever the input says, one piece after each write. Nothing about it
/// is a printer.
struct Babbler {
    link: MemoryLink,
    replies: std::collections::VecDeque<Vec<u8>>,
    written: usize,
}

impl ByteLink for Babbler {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        self.written += data.len();
        if let Some(reply) = self.replies.pop_front() {
            self.link.push_incoming(&reply);
        }
        self.link.write(data, wait)
    }
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        self.link.read(buf, wait)
    }
    fn properties(&self) -> LinkProperties {
        self.link.properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        self.link.close()
    }
}

/// One reply per write; a zero byte is silence. Seeds that answer the query,
/// say nothing to some chunks and then confirm a page, for several chunk
/// counts.
fn seeds(query: &[u8], page: &[u8]) -> Vec<Vec<u8>> {
    (0..8)
        .map(|quiet| {
            let mut seed = query.to_vec();
            for _ in 0..2 {
                seed.extend(vec![0; quiet]);
                seed.extend_from_slice(page);
            }
            seed
        })
        .collect()
}

/// Replies are a length byte, then either raw bytes or a status built from the
/// next few bytes, so that valid frames are common.
fn replies(mut input: &[u8]) -> std::collections::VecDeque<Vec<u8>> {
    let mut all = std::collections::VecDeque::new();
    while let Some((&n, rest)) = input.split_first() {
        input = rest;
        if n == 0 {
            all.push_back(Vec::new());
            continue;
        }
        let mut reply = Vec::new();
        for _ in 0..1 + n % 3 {
            let take = |i: usize| input.get(i).copied().unwrap_or(0);
            if n % 5 == 4 {
                reply.extend_from_slice(&input[..input.len().min(9)]);
            } else {
                let mut s = brother_ql_raster::encode_status(&brother_ql_raster::idle_status(62));
                s[18] = take(0) % 7;
                s[19] = take(1) % 2;
                s[8] = if take(2) > 250 { take(3) } else { 0 };
                s[22] = take(4) % 5;
                reply.extend_from_slice(&s);
            }
            input = &input[input.len().min(5)..];
        }
        all.push_back(reply);
    }
    all
}

fn run_case(input: &[u8], edges: &mut dyn FnMut(usize)) {
    let clock = SimClock::new();
    let mut plan = Plan::new();
    let first = input.first().copied().unwrap_or(0);
    if first % 4 == 0 {
        plan.queue_after(
            LinkOp::Read,
            u32::from(first / 16),
            LinkEffect::Short { max: 1 },
        );
    }
    let link = Babbler {
        link: MemoryLink::new(clock.clone(), properties(Direction::Bidirectional), plan),
        replies: replies(input),
        written: 0,
    };
    let mut s = session(link, &clock);
    let page = Raster::new(RasterSpec::mono(8, 8, 300), RasterLimits::DEFAULT).unwrap();
    let mut j = ScriptedJob::new(JobTag::new("f").unwrap(), vec![page.clone(), page]);
    match run(&mut s, &mut j, &ticket(1)) {
        Err(e) => {
            assert!(!e.effect_started);
            assert!(s.link().written <= QUERY_BYTES);
            edges(1);
        }
        Ok(outcome) => {
            let outcome = outcome.expect("the job must end");
            edges(match outcome {
                JobOutcome::Printed => 2,
                JobOutcome::Sent => 3,
                JobOutcome::Failed(_) => 4,
                JobOutcome::InDoubt(_) => 5,
            });
        }
    }
    // The query plus at most one copy of the job.
    assert!(s.link().written <= QUERY_BYTES + 40_000);
}

/// Fuzzes `case` for [`CASES`] inputs: no panic, bounded memory. Returns how
/// often each ending was reached, by edge number.
fn fuzz(seed: u64, seeds: &[Vec<u8>], case: impl Fn(&[u8], &mut dyn FnMut(usize))) -> [u32; 6] {
    let mut reached = [0u32; 6];
    let options = FuzzOptions {
        max_iterations: CASES,
        seed,
        max_input_len: 400,
        base_energy: 10,
    };
    let report = fuzz_target(seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                case(input, &mut |edge| {
                    reached[edge] += 1;
                    coverage.record_edge(edge);
                })
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec!["session".into()],
            },
            Ok(()) if stats.is_none_or(|s| s.bytes_allocated > 16 << 20) => FuzzOutcome::Oom,
            Ok(()) => FuzzOutcome::Pass,
        }
    });
    assert_eq!(report.iterations, CASES);
    assert!(
        report.is_clean(),
        "crashes={} ooms={}",
        report.crashes.len(),
        report.ooms
    );
    reached
}

#[test]
fn any_reply_bytes_end_the_job() {
    let seeds = seeds(
        &[3, 0, 0, 0, 0, 0],
        &[2, 6, 1, 0, 0, 0, 1, 1, 0, 0, 0, 6, 0, 0, 0, 0],
    );
    let reached = fuzz(0x0D10_0052, &seeds, run_case);
    // Refused, printed and in doubt were all reached.
    assert!(
        reached[1] > 0 && reached[2] > 0 && reached[5] > 0,
        "{reached:?}"
    );
}

/// Replies for the toy printer: a length byte, then either a frame built from
/// the next bytes (mostly well formed) or raw bytes.
fn toy_replies(mut input: &[u8]) -> std::collections::VecDeque<Vec<u8>> {
    let mut all = std::collections::VecDeque::new();
    while let Some((&n, rest)) = input.split_first() {
        input = rest;
        if n == 0 {
            all.push_back(Vec::new());
            continue;
        }
        let mut reply = Vec::new();
        for _ in 0..1 + n % 3 {
            let take = |i: usize| input.get(i).copied().unwrap_or(0);
            if n % 7 == 6 {
                reply.extend_from_slice(&input[..input.len().min(9)]);
            } else {
                let errors = if take(1) > 230 { take(2) } else { 0 };
                let model = if take(3) > 250 {
                    TOY_MODEL + 1
                } else {
                    TOY_MODEL
                };
                let width = if take(3) % 31 == 30 { 25 } else { TOY_WIDTH_MM };
                reply.extend_from_slice(&toy_reply(model, take(0) % 11, errors, width));
            }
            input = &input[input.len().min(4)..];
        }
        all.push_back(reply);
    }
    all
}

/// A job over the toy dialect under `model`, with whatever the input says.
fn toy_case(model: StatusModel, input: &[u8], edges: &mut dyn FnMut(usize)) {
    let clock = SimClock::new();
    let link = Babbler {
        link: MemoryLink::new(
            clock.clone(),
            properties(Direction::Bidirectional),
            Plan::new(),
        ),
        replies: toy_replies(input),
        written: 0,
    };
    let config = SessionConfig {
        chunk_bytes: 512,
        max_polls: 50,
        ..SessionConfig::default()
    };
    let mut s = Session::new(
        ToyDialect::new(model),
        link,
        identity(),
        clock.clone(),
        clock.clone(),
        ToyGate,
        config,
    )
    .unwrap();
    let mut j = toy_printer::job(2);
    // With no query nothing says what is loaded: the job has to.
    let mut ticket = ticket(1);
    if !model.poll_idle {
        ticket.media = MediaRequest::Size {
            width: Hmm(u32::from(TOY_WIDTH_MM) * 100),
            length: None,
        };
    }
    match run(&mut s, &mut j, &ticket) {
        Err(e) => {
            assert!(!e.effect_started);
            assert!(s.link().written <= 2 * TOY_QUERY.len());
            edges(1);
        }
        Ok(outcome) => {
            let outcome = outcome.expect("the job must end");
            // Accepted bytes are proof of nothing.
            assert!(
                model.completion == Completion::Reported || outcome != JobOutcome::Printed,
                "{model:?}"
            );
            if s.needs_acknowledgement() {
                let written = s.link().written;
                assert!(run(&mut s, &mut j, &ticket).is_err());
                assert_eq!(s.link().written, written);
            }
            edges(match outcome {
                JobOutcome::Printed => 2,
                JobOutcome::Sent => 3,
                JobOutcome::Failed(_) => 4,
                JobOutcome::InDoubt(_) => 5,
            });
        }
    }
    // Two queries and at most one copy of the job.
    assert!(s.link().written <= 8_000, "{}", s.link().written);
}

fn toy_fuzz(seed: u64, change: fn(&mut StatusModel)) {
    let mut model = ToyDialect::REPORTED;
    change(&mut model);
    // To the query "continue"; to a page "busy", "page done", "ready".
    let seeds = seeds(&[3, 0, 0, 0, 0], &[2, 1, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0]);
    let reached = fuzz(seed, &seeds, |input, edges| toy_case(model, input, edges));
    let success = match model.completion {
        Completion::Reported => 2,
        _ => 3,
    };
    // Without an idle query nothing can be refused.
    let refused = reached[1] > 0 || !model.poll_idle;
    assert!(
        refused && reached[success] > 0 && reached[5] + reached[4] > 0,
        "{model:?} {reached:?}"
    );
}

#[test]
fn any_reply_bytes_with_reported_completion() {
    toy_fuzz(0x0D10_0061, |_| {});
}

#[test]
fn any_reply_bytes_with_inferred_completion() {
    toy_fuzz(0x0D10_0062, |m| m.completion = Completion::InferredFromIdle);
}

#[test]
fn any_reply_bytes_with_no_completion() {
    toy_fuzz(0x0D10_0063, |m| m.completion = Completion::None);
}

#[test]
fn any_reply_bytes_with_a_streaming_busy_polling_model() {
    toy_fuzz(0x0D10_0064, |m| {
        m.page_flow = PageFlow::Stream;
        m.poll_busy = true;
    });
}

#[test]
fn any_reply_bytes_with_no_idle_query() {
    toy_fuzz(0x0D10_0065, |m| m.poll_idle = false);
}
