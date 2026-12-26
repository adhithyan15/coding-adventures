//! E4: byte-decoded operation sequences with faults, against a two-vector model
//! of what the far end may have received and what the caller may read.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use device_link::fake::{LinkEffect, LinkOp, MemoryLink, MemoryPacketLink};
use device_link::*;
use fault_plan::FaultPlan;
use mono_clock::{MonoClock, SimClock, Wait};

coding_adventures_test_bootstrap::install_counting_allocator!();

const CASES: usize = 100_000;
const MAX_INPUT: usize = 256;
const MAX_BYTES_PER_CASE: u64 = 1024 * 1024;

fn byte(input: &mut &[u8]) -> u8 {
    match input.split_first() {
        Some((&b, rest)) => {
            *input = rest;
            b
        }
        None => 0,
    }
}

fn effect(input: &mut &[u8]) -> LinkEffect {
    let kind = byte(input) % 13;
    let n = match byte(input) {
        255 => usize::MAX,
        n => usize::from(n % 12),
    };
    match kind {
        0 => LinkEffect::Timeout,
        1 => LinkEffect::Partial { accept: n },
        2 => LinkEffect::Disconnect { after: n },
        3 => LinkEffect::Busy,
        4 => LinkEffect::Slow(Duration::from_micros(n as u64)),
        5 => LinkEffect::ZeroLength,
        6 => LinkEffect::Short { max: n },
        7 => LinkEffect::DropPacket,
        8 => LinkEffect::DuplicatePacket,
        9 => LinkEffect::AccessDenied,
        10 => LinkEffect::Protocol,
        11 => LinkEffect::Overclaim,
        _ => LinkEffect::Os(n as i64),
    }
}

fn props() -> LinkProperties {
    LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Full,
        delivery: Delivery::Buffered,
        epoch: 1,
    }
}

fn wait(input: &mut &[u8], clock: &SimClock) -> Wait {
    match byte(input) % 3 {
        0 => Wait::NoWait,
        n => Wait::after(clock, Duration::from_micros(u64::from(n - 1) * 8)),
    }
}

/// Drives any `ByteLink`; `far` reports what the other end has so far and
/// whether the link can duplicate or lose packets (then only sizes are judged).
fn drive<L: ByteLink>(
    input: &mut &[u8],
    link: &mut L,
    clock: &SimClock,
    far: impl Fn(&L) -> Vec<u8>,
    exact: bool,
    protocol_is_fatal: bool,
    edges: &mut dyn FnMut(usize),
) {
    let mut dead = false;
    let mut next = 0u8;
    while !input.is_empty() {
        let action = byte(input) % 3;
        let w = wait(input, clock);
        let started = clock.now();
        match action {
            0 => {
                let data: Vec<u8> = (0..byte(input) % 16)
                    .map(|_| {
                        next = next.wrapping_add(1);
                        next
                    })
                    .collect();
                let before = far(link);
                let result = link.write(&data, w);
                let after = far(link);
                assert!(!dead || result.is_err() || data.is_empty());
                if exact {
                    let grown = &after[before.len()..];
                    assert!(data.starts_with(grown));
                    match result {
                        Ok(()) => assert_eq!(grown, data),
                        Err(e) => assert!(grown.len() >= e.progress.at_least()),
                    }
                }
                if result.is_ok() && !data.is_empty() {
                    assert!(!w.is_expired(started));
                }
                dead |= matches!(result, Err(e) if e.error == LinkError::Disconnected
                    || (protocol_is_fatal && e.error == LinkError::Protocol));
                edges(usize::from(result.is_ok()));
            }
            1 => {
                let mut buf = vec![0; usize::from(byte(input) % 16)];
                let result = link.read(&mut buf, w);
                assert!(!dead || result.is_err());
                if let Ok(n) = result {
                    assert!(n <= buf.len());
                }
                dead |= result == Err(LinkError::Disconnected)
                    || (protocol_is_fatal && result == Err(LinkError::Protocol));
                edges(8 + usize::from(result.is_ok()));
            }
            _ => {
                if byte(input).is_multiple_of(8) {
                    let _ = link.close();
                    dead = true;
                    edges(16);
                }
            }
        }
    }
}

fn run(mut input: &[u8], edges: &mut dyn FnMut(usize)) {
    let clock = SimClock::new();
    let mut plan: FaultPlan<LinkOp, LinkEffect> = FaultPlan::new();
    for _ in 0..byte(&mut input) % 6 {
        let op = match byte(&mut input) % 5 {
            0 => LinkOp::Write,
            1 => LinkOp::Read,
            2 => LinkOp::Send,
            3 => LinkOp::Recv,
            _ => LinkOp::Close,
        };
        let skip = u32::from(byte(&mut input) % 4);
        let effect = effect(&mut input);
        plan.queue_after(op, skip, effect);
    }
    let incoming: Vec<u8> = (0..byte(&mut input) % 32).collect();
    if byte(&mut input).is_multiple_of(2) {
        let mut link = MemoryLink::new(clock.clone(), props(), plan);
        link.push_incoming(&incoming);
        drive(
            &mut input,
            &mut link,
            &clock,
            |l| l.written().to_vec(),
            true,
            false,
            edges,
        );
    } else {
        let max = 1 + usize::from(byte(&mut input) % 9);
        let mut inner = MemoryPacketLink::new(clock.clone(), props(), max, plan);
        for p in incoming.chunks(max) {
            inner.push_incoming_packet(p);
        }
        let mut link = PacketStream::new(inner).unwrap();
        drive(
            &mut input,
            &mut link,
            &clock,
            |l| l.inner().sent().concat(),
            false,
            true,
            edges,
        );
        assert!(link.inner().sent().iter().all(|p| p.len() <= max));
        edges(24 + max);
    }
}

#[test]
fn links_keep_their_promises() {
    let options = FuzzOptions {
        max_iterations: CASES,
        seed: 0x0D10_00B1,
        max_input_len: MAX_INPUT,
        base_energy: 10,
    };
    let seeds = [
        vec![1, 0, 0, 2, 5, 8, 0, 0, 1, 7, 1, 1, 6, 0, 2, 0],
        vec![2, 2, 1, 2, 9, 3, 0, 7, 0, 8, 1, 3, 0, 2, 15, 1, 0, 9],
    ];
    let report = fuzz_target(&seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                run(input, &mut |edge| coverage.record_edge(edge))
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec!["links_keep_their_promises".into()],
            },
            Ok(()) if stats.is_none_or(|s| s.bytes_allocated > MAX_BYTES_PER_CASE) => {
                FuzzOutcome::Oom
            }
            Ok(()) => FuzzOutcome::Pass,
        }
    });
    assert_eq!(report.iterations, CASES);
    assert!(
        report.is_clean(),
        "crashes={} timeouts={} ooms={}",
        report.crashes.len(),
        report.timeouts,
        report.ooms
    );
}
