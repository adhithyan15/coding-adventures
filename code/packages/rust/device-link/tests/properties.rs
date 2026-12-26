//! DL-P1 to DL-P8 of DIO00, each run against the real code and against a
//! deliberately broken wrapper.

use std::time::Duration;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use device_link::fake::{LinkEffect, LinkOp, MemoryConnector, MemoryLink, MemoryPacketLink};
use device_link::*;
use fault_plan::FaultPlan;
use mono_clock::{MonoClock, SimClock, Ticks, Wait};

type Plan = FaultPlan<LinkOp, LinkEffect>;

const SEED: u64 = 0x0D10_00B0;

/// `is_ci: true`: a failure reports a digest, never the generated input.
fn check<T, P>(gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    let options = PbtOptions {
        num_tests: 500,
        max_retries: 100,
        max_shrink_steps: 50,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

fn props() -> LinkProperties {
    LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Full,
        delivery: Delivery::Buffered,
        epoch: 0,
    }
}

fn link(plan: Plan) -> (MemoryLink, SimClock) {
    let clock = SimClock::new();
    (MemoryLink::new(clock.clone(), props(), plan), clock)
}

fn chunks(rng: &mut SplitMix64) -> Vec<Vec<u8>> {
    (0..1 + rng.bounded(5))
        .map(|_| {
            (0..rng.bounded(12))
                .map(|_| rng.bounded(256) as u8)
                .collect()
        })
        .collect()
}

/// A write as the property sees it, so that a mutant can replace it.
type WriteFn = fn(&mut MemoryLink, &[u8], Wait) -> Result<(), WriteError>;
fn real_write(l: &mut MemoryLink, d: &[u8], w: Wait) -> Result<(), WriteError> {
    l.write(d, w)
}

// ── DL-P1: without faults, written bytes are the concatenation ──────────────

fn dl_p1(write: WriteFn) -> Verdict {
    check(chunks, move |cs| {
        let (mut l, _) = link(Plan::new());
        cs.iter().all(|c| write(&mut l, c, Wait::NoWait).is_ok()) && l.written() == cs.concat()
    })
}

#[test]
fn dl_p1_writes_concatenate() {
    assert_eq!(dl_p1(real_write), Verdict::Pass);
    // Mutant: drops the last byte of every chunk.
    let mutant: WriteFn = |l, d, w| l.write(&d[..d.len().saturating_sub(1)], w);
    assert_ne!(dl_p1(mutant), Verdict::Pass);
}

// ── DL-P2: a failed write grew the far end by a prefix >= progress ──────────

fn effect(rng: &mut SplitMix64) -> LinkEffect {
    let n = rng.bounded(16) as usize;
    match rng.bounded(5) {
        0 => LinkEffect::Timeout,
        1 => LinkEffect::Partial { accept: n },
        2 => LinkEffect::Disconnect { after: n },
        3 => LinkEffect::Busy,
        _ => LinkEffect::Os(5),
    }
}

fn dl_p2(write: WriteFn) -> Verdict {
    check(
        |rng| (chunks(rng), effect(rng), rng.bounded(3) as u32),
        move |(cs, effect, skip)| {
            let mut plan = Plan::new();
            plan.queue_after(LinkOp::Write, *skip, *effect);
            let (mut l, clock) = link(plan);
            cs.iter().all(|c| {
                let before = l.written().to_vec();
                let wait = Wait::after(&clock, Duration::from_millis(1));
                let result = write(&mut l, c, wait);
                let grown = l.written()[before.len()..].to_vec();
                match result {
                    Ok(()) => grown == *c,
                    Err(e) => {
                        c.starts_with(&grown)
                            && grown.len() >= e.progress.at_least()
                            && (matches!(e.progress, Progress::AtLeast(_))
                                || grown.len() == e.progress.at_least())
                    }
                }
            })
        },
    )
}

#[test]
fn dl_p2_progress_is_honest() {
    assert_eq!(dl_p2(real_write), Verdict::Pass);
    // Mutant: reports the requested length as progress.
    let mutant: WriteFn = |l, d, w| {
        l.write(d, w).map_err(|e| WriteError {
            error: e.error,
            progress: Progress::Exact(d.len()),
        })
    };
    assert_ne!(dl_p2(mutant), Verdict::Pass);
}

// ── DL-P3: after disconnect or close everything fails ───────────────────────

/// Mutant: a link that quietly reconnects after a failure.
struct Reconnects(MemoryLink);
impl ByteLink for Reconnects {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        if self.0.write(data, wait).is_err() {
            self.0 = link(Plan::new()).0;
        }
        Ok(())
    }
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        self.0.read(buf, wait)
    }
    fn properties(&self) -> LinkProperties {
        self.0.properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        self.0.close()
    }
}

fn dl_p3<L: ByteLink>(wrap: fn(MemoryLink) -> L) -> Verdict {
    check(
        |rng| (rng.bounded(2) == 0, rng.bounded(8) as usize, chunks(rng)),
        move |(close, after, later)| {
            let mut plan = Plan::new();
            if !close {
                plan.queue(LinkOp::Write, LinkEffect::Disconnect { after: *after });
            }
            let mut l = wrap(link(plan).0);
            if *close {
                l.close().unwrap();
            } else {
                let _ = l.write(b"abc", Wait::NoWait);
            }
            let want = if *close {
                LinkError::Closed
            } else {
                LinkError::Disconnected
            };
            later.iter().all(|c| {
                l.write(c, Wait::NoWait) == Err(WriteError::nothing_sent(want))
                    && l.read(&mut [0; 4], Wait::NoWait) == Err(want)
            })
        },
    )
}

#[test]
fn dl_p3_dead_links_stay_dead() {
    assert_eq!(dl_p3(|l| l), Verdict::Pass);
    assert_eq!(dl_p3(|l| Box::new(l) as Box<dyn ByteLink>), Verdict::Pass);
    assert_ne!(dl_p3(Reconnects), Verdict::Pass);
}

// ── DL-P4: short and empty reads lose nothing ───────────────────────────────

/// Mutant: throws away what a short read left behind.
struct DiscardsTail(MemoryLink);
impl ByteLink for DiscardsTail {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        self.0.write(data, wait)
    }
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        let n = self.0.read(buf, wait)?;
        if n > 0 && n < buf.len() {
            while self.0.read(&mut [0; 64], Wait::NoWait)? > 0 {}
        }
        Ok(n)
    }
    fn properties(&self) -> LinkProperties {
        self.0.properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        self.0.close()
    }
}

fn dl_p4<L: ByteLink>(wrap: fn(MemoryLink) -> L) -> Verdict {
    check(
        |rng| (rng.next_u64(), chunks(rng), 1 + rng.bounded(9) as usize),
        move |(seed, cs, size)| {
            let table = vec![
                (LinkOp::Read, LinkEffect::Short { max: 1 }),
                (LinkOp::Read, LinkEffect::ZeroLength),
            ];
            let (mut inner, _) = link(Plan::random(*seed, 500, table, 40));
            let all = cs.concat();
            inner.push_incoming(&all);
            let mut l = wrap(inner);
            let mut got = Vec::new();
            let mut buf = vec![0; *size];
            for _ in 0..500 {
                match l.read(&mut buf, Wait::NoWait) {
                    Ok(n) => got.extend_from_slice(&buf[..n]),
                    Err(_) => return false,
                }
            }
            got == all
        },
    )
}

#[test]
fn dl_p4_reads_lose_nothing() {
    assert_eq!(dl_p4(|l| l), Verdict::Pass);
    assert_ne!(dl_p4(DiscardsTail), Verdict::Pass);
}

// ── DL-P5: nothing succeeds past its deadline ───────────────────────────────

fn dl_p5(write: fn(&mut MemoryLink, &[u8], Wait) -> Result<(), WriteError>) -> Verdict {
    check(
        |rng| (rng.bounded(20), rng.bounded(20), rng.bounded(20)),
        move |&(start, deadline, slow)| {
            let mut plan = Plan::new();
            plan.queue(LinkOp::Write, LinkEffect::Slow(Duration::from_micros(slow)));
            let (mut l, clock) = link(plan);
            clock.advance(Duration::from_micros(start));
            let ok = write(&mut l, b"x", Wait::Until(Ticks(deadline))).is_ok();
            !ok || clock.now() < Ticks(deadline)
        },
    )
}

#[test]
fn dl_p5_deadlines_hold() {
    assert_eq!(dl_p5(real_write), Verdict::Pass);
    // Mutant: ignores the deadline it was given.
    assert_ne!(
        dl_p5(|l, d, _| l.write(d, Wait::Until(Ticks(u64::MAX)))),
        Verdict::Pass
    );
}

// ── DL-P6, DL-P7: the packet adapter ────────────────────────────────────────

/// What the adapter is asked to do, so that a broken one can stand in.
struct Stream {
    write: fn(&mut PacketStream<MemoryPacketLink>, &[u8]) -> bool,
    /// Loses whatever of a packet the caller's buffer did not take.
    lose_remainder: bool,
}

fn packet_link(max: usize) -> MemoryPacketLink {
    MemoryPacketLink::new(SimClock::new(), props(), max, Plan::new())
}

fn drain(mut l: impl ByteLink, size: usize) -> Vec<u8> {
    let mut got = Vec::new();
    let mut buf = vec![0; size];
    loop {
        match l.read(&mut buf, Wait::NoWait) {
            Ok(0) | Err(_) => return got,
            Ok(n) => got.extend_from_slice(&buf[..n]),
        }
    }
}

fn dl_p6_p7(stream: Stream) -> Verdict {
    check(
        |rng| {
            (
                chunks(rng),
                1 + rng.bounded(9) as usize,
                1 + rng.bounded(9) as usize,
            )
        },
        move |(cs, max, size)| {
            let mut s = PacketStream::new(packet_link(*max)).unwrap();
            if !cs.iter().all(|c| (stream.write)(&mut s, c)) {
                return false;
            }
            let packets = s.inner().sent().to_vec();
            if packets.concat() != cs.concat() || packets.iter().any(|p| p.len() > *max) {
                return false;
            }
            // Play them back as what the device says.
            let mut back = packet_link(*max);
            for p in &packets {
                assert!(back.push_incoming_packet(p));
            }
            let got = if stream.lose_remainder {
                let mut s = PacketStream::new(back).unwrap();
                let mut got = Vec::new();
                let mut buf = vec![0; *max];
                while let Ok(n @ 1..) = s.read(&mut buf, Wait::NoWait) {
                    got.extend_from_slice(&buf[..n.min(*size)]);
                }
                got
            } else {
                drain(PacketStream::new(back).unwrap(), *size)
            };
            got == cs.concat()
        },
    )
}

#[test]
fn dl_p6_p7_packet_stream_preserves_bytes_and_size_limit() {
    let real = |s: &mut PacketStream<MemoryPacketLink>, d: &[u8]| s.write(d, Wait::NoWait).is_ok();
    assert_eq!(
        dl_p6_p7(Stream {
            write: real,
            lose_remainder: false
        }),
        Verdict::Pass
    );
    // DL-P6 mutant: loses the remainder of a packet.
    assert_ne!(
        dl_p6_p7(Stream {
            write: real,
            lose_remainder: true
        }),
        Verdict::Pass
    );
    // DL-P7 mutant: chunks one byte too long (the link refuses them).
    let off_by_one = |s: &mut PacketStream<MemoryPacketLink>, d: &[u8]| {
        let mut ok = true;
        for c in d.chunks(s.inner().max_payload() + 1) {
            ok &= s.write(c, Wait::NoWait).is_ok()
                && s.inner().sent().last().map(Vec::len) == Some(c.len());
        }
        ok
    };
    assert_ne!(
        dl_p6_p7(Stream {
            write: off_by_one,
            lose_remainder: false
        }),
        Verdict::Pass
    );
}

// ── DL-P8: epochs strictly increase ─────────────────────────────────────────

fn dl_p8(reuse: bool) -> Verdict {
    check(
        |rng| (rng.next_u64(), 2 + rng.bounded(10)),
        move |&(seed, n)| {
            let clock = SimClock::new();
            let faults = Plan::random(seed, 300, vec![(LinkOp::Connect, LinkEffect::Busy)], 5);
            let c2 = clock.clone();
            let mut connector = MemoryConnector::new(clock.clone(), faults, move |_| {
                MemoryLink::new(c2.clone(), props(), Plan::new())
            });
            let mut epochs = Vec::new();
            for _ in 0..n + 5 {
                if let Ok(l) = connector.connect(Wait::NoWait) {
                    // Mutant: every link claims the first epoch.
                    epochs.push(if reuse { 1 } else { l.properties().epoch });
                }
            }
            epochs.windows(2).all(|w| w[0] < w[1])
        },
    )
}

#[test]
fn dl_p8_epochs_increase() {
    assert_eq!(dl_p8(false), Verdict::Pass);
    assert_ne!(dl_p8(true), Verdict::Pass);
}
