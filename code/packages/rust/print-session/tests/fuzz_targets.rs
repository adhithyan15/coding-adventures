//! E4: arbitrary reply bytes from the device, with link faults.

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use common::*;
use device_link::fake::{LinkEffect, LinkOp, MemoryLink};
use device_link::*;
use mono_clock::{SimClock, Wait};
use print_raster::{Raster, RasterLimits, RasterSpec};
use printer_model::testing::ScriptedJob;
use printer_model::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

const CASES: usize = 3_000;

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

/// Replies are a length byte, then either raw bytes or a status built from the
/// next few bytes, so that valid frames are common.
fn replies(mut input: &[u8]) -> std::collections::VecDeque<Vec<u8>> {
    let mut all = std::collections::VecDeque::new();
    while let Some((&n, rest)) = input.split_first() {
        input = rest;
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

#[test]
fn any_reply_bytes_end_the_job() {
    let options = FuzzOptions {
        max_iterations: CASES,
        seed: 0x0D10_0052,
        max_input_len: 400,
        base_energy: 10,
    };
    let seeds = [vec![
        0u8, 0, 0, 0, 0, 0, 2, 6, 1, 0, 0, 0, 1, 1, 0, 0, 0, 6, 0, 0, 0, 0,
    ]];
    let report = fuzz_target(&seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                run_case(input, &mut |edge| coverage.record_edge(edge))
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
}
