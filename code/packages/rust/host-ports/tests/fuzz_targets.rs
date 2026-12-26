//! E4: byte-decoded sequences of port calls, with faults, through the driver's
//! `perform`. No input may panic, allocate without bound, get the wrong kind of
//! answer back, or make a dead link work again.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use host_ports::effect::{PortCall, PortRequest, PortResult, Ports};
use host_ports::fake::*;
use host_ports::*;
use mono_clock::{MonoClock, SimClock};

coding_adventures_test_bootstrap::install_counting_allocator!();

const CASES: usize = if cfg!(debug_assertions) {
    10_000
} else {
    100_000
};
const MAX_INPUT: usize = 256;
/// One read of the largest size the driver allows, plus everything else.
const MAX_BYTES_PER_CASE: u64 = 4 * 1024 * 1024;

fn byte(input: &mut &[u8]) -> u8 {
    match input.split_first() {
        Some((&b, rest)) => {
            *input = rest;
            b
        }
        None => 0,
    }
}

fn bytes(input: &mut &[u8]) -> Vec<u8> {
    (0..byte(input) % 8).map(|_| byte(input)).collect()
}

/// A connector whose links are `FakeLink`s with scripted faults and replies.
struct Scripted {
    inner: FakeConnector,
    plan: Vec<u8>,
}

impl Connector for Scripted {
    type Link = FakeLink;
    fn connect(&mut self, wait: Wait) -> Result<FakeLink, ConnectError> {
        let mut link = self.inner.connect(wait)?;
        let mut plan = self.plan.as_slice();
        for _ in 0..byte(&mut plan) % 4 {
            let op = if byte(&mut plan).is_multiple_of(2) {
                LinkOp::Write
            } else {
                LinkOp::Read
            };
            let n = usize::from(byte(&mut plan) % 8);
            let effect = match byte(&mut plan) % 5 {
                0 => LinkEffect::Disconnect { after: n },
                1 => LinkEffect::Partial { accept: n },
                2 => LinkEffect::Timeout,
                3 => LinkEffect::ZeroLength,
                _ => LinkEffect::Busy,
            };
            link.inner_mut().faults_mut().queue(op, effect);
            let reply = match byte(&mut plan) % 6 {
                0 => ReplyEffect::Garbage,
                1 => ReplyEffect::Truncated { keep: n },
                2 => ReplyEffect::Duplicated,
                3 => ReplyEffect::Reordered,
                4 => ReplyEffect::Late(Duration::from_secs(n as u64)),
                _ => ReplyEffect::Endless,
            };
            link.next_reply(reply);
            link.reply(b"reply");
        }
        Ok(link)
    }
}

fn call(input: &mut &[u8], huge: &mut bool) -> PortCall {
    let slot = match byte(input) % 3 {
        0 => Slot::PairedServer,
        1 => Slot::DeviceKey,
        _ => Slot::LanClient,
    };
    // At most one absurd size per case, to keep the allocation budget tight.
    let mut size = |input: &mut &[u8]| match byte(input) {
        255 if !*huge => {
            *huge = true;
            usize::MAX
        }
        n => usize::from(n),
    };
    match byte(input) % 16 {
        0 => PortCall::Connect,
        1 => PortCall::Write {
            bytes: bytes(input),
        },
        2 => PortCall::Read { max: size(input) },
        3 => PortCall::CloseLink,
        4 => PortCall::Http {
            request: HttpRequest {
                method: Method::Post,
                url: String::from_utf8_lossy(&bytes(input)).into_owned() + "/echo",
                headers: Vec::new(),
                body: bytes(input),
                max_response: size(input),
            },
        },
        5 => PortCall::SecretLoad { slot },
        6 => PortCall::SecretSave {
            slot,
            value: Secret::new(String::from_utf8_lossy(&bytes(input))),
        },
        7 => PortCall::SecretDelete { slot },
        8 => PortCall::JournalLoad,
        9 => PortCall::JournalAppend {
            bytes: bytes(input),
        },
        10 => PortCall::JournalReplace {
            bytes: bytes(input),
        },
        11 => PortCall::JournalTruncate { len: size(input) },
        12 => PortCall::WallTime,
        13 => PortCall::Random { len: size(input) },
        14 => PortCall::DeviceFacts,
        _ => PortCall::UsbFacts,
    }
}

fn answers(call: &PortCall, result: &PortResult) -> bool {
    use PortCall as C;
    use PortResult as R;
    match (call, result) {
        (C::Read { max }, R::Read(got)) => got.as_ref().map_or(true, |b| b.len() <= *max),
        (C::Random { len }, R::Random(got)) => got.as_ref().map_or(true, |b| b.0.len() == *len),
        (C::Http { request }, R::Http(got)) => got
            .as_ref()
            .map_or(true, |r| r.body.len() <= request.max_response),
        (C::Connect, R::Connected(_))
        | (C::Write { .. }, R::Wrote(_))
        | (C::CloseLink, R::LinkClosed(_))
        | (C::SecretLoad { .. }, R::SecretLoaded(_))
        | (C::SecretSave { .. }, R::SecretSaved(_))
        | (C::SecretDelete { .. }, R::SecretDeleted(_))
        | (C::JournalLoad, R::JournalLoaded(_))
        | (C::JournalAppend { .. }, R::JournalAppended(_))
        | (C::JournalReplace { .. }, R::JournalReplaced(_))
        | (C::JournalTruncate { .. }, R::JournalTruncated(_))
        | (C::WallTime, R::WallTime(_))
        | (C::DeviceFacts, R::DeviceFacts(_))
        | (C::UsbFacts, R::UsbFacts(_)) => true,
        _ => false,
    }
}

fn run(mut input: &[u8], edges: &mut dyn FnMut(usize)) {
    let clock = SimClock::new();
    let properties = LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Full,
        delivery: device_link::Delivery::Acked,
        epoch: 0,
    };
    let mut connector = Scripted {
        inner: FakeConnector::new(clock.clone(), properties),
        plan: bytes(&mut input),
    };
    let mut http = FakeHttp::new(clock.clone(), Box::new(conformance::fake_server));
    let (mut secrets, mut journal) = (FakeSecrets::new(), FakeJournal::new());
    let wall = FakeWallClock::new(1);
    let (mut entropy, mut facts) = (FakeEntropy::new(), FakeFacts::default());
    for _ in 0..byte(&mut input) % 6 {
        match byte(&mut input) % 6 {
            0 => http.inject(HttpEffect::ReplyLost(HttpError::Offline)),
            1 => secrets.inject(SecretOp::Save, SecretEffect::NotKept),
            2 => journal.inject(
                JournalOp::Append,
                JournalEffect::Torn {
                    keep: usize::from(byte(&mut input)),
                },
            ),
            3 => wall.inject(WallEffect::Unset),
            4 => entropy.inject(EntropyEffect::Fail(EntropyError::Unavailable)),
            _ => facts.inject(FactsOp::Usb, FactsEffect::Fail(FactsError::Malformed)),
        }
    }
    let mut pacer = clock.clone();
    let mut ports = Ports {
        connector: &mut connector,
        http: &mut http,
        secrets: &mut secrets,
        journal: &mut journal,
        clock: &clock,
        pacer: &mut pacer,
        wall: &wall,
        entropy: &mut entropy,
        facts: &mut facts,
        link: None,
    };
    let (mut dead, mut huge) = (false, false);
    while !input.is_empty() {
        let call = call(&mut input, &mut huge);
        let deadline = clock
            .now()
            .saturating_add(Duration::from_secs(u64::from(byte(&mut input) % 3)));
        let result = ports.perform(PortRequest {
            call: call.clone(),
            deadline,
        });
        assert!(answers(&call, &result), "{call:?} -> {result:?}");
        match &result {
            // A new connection is the one thing that brings a link back.
            PortResult::Connected(_) => dead = false,
            PortResult::Wrote(Ok(())) | PortResult::Read(Ok(_)) => {
                assert!(!dead, "a dead link worked: {call:?}");
            }
            PortResult::Read(Err(LinkError::Disconnected)) => dead = true,
            PortResult::Wrote(Err(e)) => dead |= e.error == LinkError::Disconnected,
            _ => {}
        }
        edges(usize::from(input.first().copied().unwrap_or(0) % 64));
    }
}

#[test]
fn port_calls_survive_any_sequence() {
    let options = FuzzOptions {
        max_iterations: CASES,
        seed: 0x4850_00E4,
        max_input_len: MAX_INPUT,
        base_energy: 10,
    };
    let seeds = [
        vec![
            5, 1, 0, 2, 0, 5, 0, 0, 0, 1, 0, 1, 3, 1, 2, 3, 1, 1, 2, 9, 1,
        ],
        vec![0, 3, 2, 0, 0, 9, 3, 1, 2, 3, 1, 0, 8, 1, 1, 13, 255, 1],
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
                frames: vec!["port_calls_survive_any_sequence".into()],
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
