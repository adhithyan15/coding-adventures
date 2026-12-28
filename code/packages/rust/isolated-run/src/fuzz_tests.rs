//! Fuzzing of the two parsers: the record the parent reads from an untrusted
//! child, and the request the child reads from its environment. Both must be
//! total: every input ends in a value, never a panic.

use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};

use crate::child::Request;
use crate::record::{encode, scan, Kind, Scan, MAX_PAYLOAD};

const ITERATIONS: usize = 20_000;

fn options() -> FuzzOptions {
    FuzzOptions {
        max_iterations: ITERATIONS,
        seed: 0x7F02,
        max_input_len: 2048,
        base_energy: 10,
    }
}

#[test]
fn the_record_parser_is_total() {
    let good = format!("noise\n{}\n", encode("n1", Kind::Ok, "value"));
    let seeds = vec![
        good.clone().into_bytes(),
        good.repeat(2).into_bytes(),
        b"ISOLATED-RUN/1 n1 panic ff\nISOLATED-RUN/1 n1 ok".to_vec(),
        Vec::new(),
    ];
    let report = fuzz_target(&seeds, &options(), |data, coverage| {
        match scan("n1", data) {
            Scan::Absent => coverage.record_edge(1),
            Scan::Invalid => coverage.record_edge(2),
            Scan::Record(kind, payload) => {
                coverage.record_edge(3 + kind as usize);
                // Whatever is accepted was bounded and was really there.
                assert!(payload.len() <= MAX_PAYLOAD && 2 * payload.len() <= data.len());
            }
        }
        FuzzOutcome::Pass
    });
    assert_eq!(report.iterations, ITERATIONS);
    assert!(report.is_clean(), "{} crash(es)", report.crashes.len());
}

#[test]
fn the_request_parser_is_total_and_canonical() {
    let seed = Request {
        nonce: "n1".into(),
        stack_bytes: 4096,
        watchdog_ms: 10,
        depth: 1,
        runner: 77,
        case: "case".into(),
        input: "input".into(),
        args: "--exact\0child_entry".into(),
    };
    let seeds = vec![seed.encode().into_bytes(), b"1 n 1 1 1 1   ".to_vec()];
    let report = fuzz_target(&seeds, &options(), |data, coverage| {
        match std::str::from_utf8(data).ok().and_then(Request::parse) {
            Some(request) => {
                coverage.record_edge(1);
                // An accepted request means exactly one thing.
                assert_eq!(Request::parse(&request.encode()), Some(request));
            }
            None => coverage.record_edge(2),
        }
        FuzzOutcome::Pass
    });
    assert_eq!(report.iterations, ITERATIONS);
    assert!(report.is_clean(), "{} crash(es)", report.crashes.len());
}
