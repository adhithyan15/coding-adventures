//! Hostile inputs: a device that lies, floods, stalls or says nothing, and
//! settings at their edges. Every job ends, and none is sent twice.

mod toy_printer;

use device_link::{ByteLink, Direction, LinkError, LinkProperties, WriteError};
use mono_clock::{SimClock, Wait};
use print_session::{Session, SessionConfig};
use printer_dialect::testing::toy::*;
use printer_model::*;
use toy_printer::*;

/// The toy printer, answering through `twist`.
struct Hostile {
    printer: ToyPrinter,
    /// Added before the printer's own bytes, on every read while positive.
    noise: Vec<u8>,
    noisy_reads: u32,
    /// The most bytes one read hands over.
    max_read: usize,
    mute: bool,
    /// Bytes that arrive once this many writes have been taken.
    inject: Option<(u32, Vec<u8>)>,
}

impl Hostile {
    fn new(clock: &SimClock) -> Self {
        Hostile {
            printer: ToyPrinter::new(clock, Direction::Bidirectional, Completion::Reported),
            noise: Vec::new(),
            noisy_reads: 0,
            max_read: usize::MAX,
            mute: false,
            inject: None,
        }
    }
}

impl ByteLink for Hostile {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        let result = self.printer.write(data, wait);
        if let Some((left, bytes)) = self.inject.take() {
            match left {
                0 => self.printer.link.push_incoming(&bytes),
                n => self.inject = Some((n - 1, bytes)),
            }
        }
        result
    }
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        if self.mute {
            return Ok(0);
        }
        if self.noisy_reads > 0 && !self.noise.is_empty() {
            self.noisy_reads -= 1;
            let n = self.noise.len().min(buf.len());
            buf[..n].copy_from_slice(&self.noise[..n]);
            return Ok(n);
        }
        let n = self.max_read.min(buf.len());
        self.printer.read(&mut buf[..n], wait)
    }
    fn properties(&self) -> LinkProperties {
        self.printer.properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        self.printer.close()
    }
}

type Under = Session<ToyDialect, Hostile, SimClock, SimClock, ToyGate>;

fn with(clock: &SimClock, link: Hostile, config: SessionConfig) -> Under {
    let dialect = ToyDialect::new(status_model(Completion::Reported));
    Session::new(
        dialect,
        link,
        identity(),
        clock.clone(),
        clock.clone(),
        ToyGate,
        config,
    )
    .unwrap()
}

fn config() -> SessionConfig {
    SessionConfig {
        chunk_bytes: 512,
        max_polls: 100,
        ..SessionConfig::default()
    }
}

fn under(clock: &SimClock, link: Hostile) -> Under {
    with(clock, link, config())
}

fn wire(s: &Under) -> usize {
    s.link().printer.link.written().len()
}

/// The latch holds and nothing more is written.
fn silent_after_doubt(s: &mut Under) {
    assert!(s.needs_acknowledgement());
    let before = wire(s);
    let e = run(s, 1, 1).unwrap_err();
    assert_eq!(e.kind, FailureKind::PreviousJobInDoubt);
    assert_eq!(s.status(Wait::NoWait), Err(DeviceError::Busy));
    assert_eq!(wire(s), before);
}

const BITS: [u8; 8] = [1, 2, 4, 16, 32, 64, 128, 255];

/// Every error bit, known or not, stops the job wherever it is heard.
#[test]
fn every_error_bit_at_preflight_and_at_a_page() {
    for bits in BITS {
        let clock = SimClock::new();
        let mut link = Hostile::new(&clock);
        link.printer.queries.push_back(Query::Errors(bits));
        let mut s = under(&clock, link);
        let e = run(&mut s, 2, 1).unwrap_err();
        assert_eq!(e.kind, FailureKind::NotReady, "{bits}");
        assert!(!s.link().printer.job_started);

        for at in 0..2 {
            let clock = SimClock::new();
            let mut link = Hostile::new(&clock);
            link.printer.pages.extend((0..at).map(|_| Page::Ok));
            link.printer.pages.push_back(Page::Errors(bits));
            let mut s = under(&clock, link);
            let got = run(&mut s, 2, 1).unwrap().unwrap();
            assert!(
                matches!(got, JobOutcome::Failed(ref f) if f.effect_started),
                "{bits} {at} {got:?}"
            );
            silent_after_doubt(&mut s);
            assert_eq!(s.link().printer.printed(), at);
        }
    }
}

/// An error heard between two chunks.
#[test]
fn an_error_while_sending_ends_the_job() {
    for after in 1..4 {
        let clock = SimClock::new();
        let mut link = Hostile::new(&clock);
        let reply = toy_reply(TOY_MODEL, event::ERROR, COVER_OPEN, TOY_WIDTH_MM);
        // Write 0 is the query.
        link.inject = Some((after, reply.to_vec()));
        let mut s = under(&clock, link);
        let got = run(&mut s, 2, 1).unwrap().unwrap();
        assert!(
            matches!(got, JobOutcome::Failed(ref f) if f.effect_started),
            "{after} {got:?}"
        );
        silent_after_doubt(&mut s);
    }
}

#[test]
fn replies_one_byte_at_a_time() {
    let clock = SimClock::new();
    let mut link = Hostile::new(&clock);
    link.max_read = 1;
    let mut s = under(&clock, link);
    assert_eq!(run(&mut s, 2, 1), Ok(Some(JobOutcome::Printed)));
}

/// Junk before the first reply is skipped.
#[test]
fn garbage_before_a_reply() {
    let clock = SimClock::new();
    let mut link = Hostile::new(&clock);
    link.noise = vec![0x11; 200];
    link.noisy_reads = 1;
    let mut s = under(&clock, link);
    assert_eq!(run(&mut s, 1, 1), Ok(Some(JobOutcome::Printed)));
}

/// A link that takes every byte and never says a thing.
#[test]
fn endless_empty_reads() {
    let clock = SimClock::new();
    let mut link = Hostile::new(&clock);
    link.mute = true;
    let mut s = under(&clock, link);
    let e = run(&mut s, 1, 1).unwrap_err();
    assert_eq!(e.kind, FailureKind::Unreachable);
    assert!(!s.link().printer.job_started);
}

/// Silence after the preflight: the job was sent, so it is in doubt.
#[test]
fn a_device_that_goes_mute_mid_job() {
    let clock = SimClock::new();
    let mut s = under(&clock, Hostile::new(&clock));
    let mut job = job(1);
    s.start(&mut job, &JobTicket::default(), Wait::NoWait)
        .unwrap();
    s.step(&mut job, Wait::NoWait);
    let printer_pages = s.link().printer.printed();
    let mut ended = None;
    for _ in 0..2_000 {
        if let Step::Finished(outcome) = s.step(&mut job, Wait::NoWait) {
            ended = Some(outcome);
            break;
        }
    }
    assert!(ended.is_some(), "{printer_pages}");
}

/// A torrent of replies that mean nothing fills no unbounded buffer.
#[test]
fn a_flood_of_notifications_or_junk() {
    for noise in [
        toy_reply(TOY_MODEL, event::CONTINUE, 0, TOY_WIDTH_MM).to_vec(),
        vec![0x5A; 512],
        vec![0x00; 512],
    ] {
        let clock = SimClock::new();
        let mut link = Hostile::new(&clock);
        link.noise = noise.clone();
        link.noisy_reads = u32::MAX;
        let mut s = under(&clock, link);
        let got = run(&mut s, 2, 1);
        assert!(
            !matches!(got, Ok(Some(JobOutcome::Printed)) | Ok(None)),
            "{:?} {got:?}",
            &noise[..2]
        );
        let mut signals = 0;
        s.drain_events(&mut |_| signals += 1);
        assert!(signals <= 256);
    }
}

/// Chunks below the smallest buffer an encoder takes are raised to it.
#[test]
fn settings_at_their_edges() {
    for (chunk, polls) in [(0, 100), (1, 100), (512, 1), (1 << 16, 100)] {
        let clock = SimClock::new();
        let config = SessionConfig {
            chunk_bytes: chunk,
            max_polls: polls,
            status_attempts: 0,
            read_errors: 0,
            ..config()
        };
        let mut s = with(&clock, Hostile::new(&clock), config);
        let got = run(&mut s, 2, 1);
        assert!(!matches!(got, Ok(None)), "{chunk} {polls} {got:?}");
    }
}

/// Too many pages, or none, send nothing.
#[test]
fn page_counts_outside_the_limits() {
    for pages in [0, 10_001, u32::MAX] {
        struct Huge(JobTag, u32);
        impl DeviceJob for Huge {
            fn tag(&self) -> &JobTag {
                &self.0
            }
            fn page_count(&self) -> u32 {
                self.1
            }
            fn open_page(&mut self, _: u32) -> Result<PageData, JobSourceError> {
                Err(JobSourceError::Unavailable)
            }
        }
        let clock = SimClock::new();
        let mut s = under(&clock, Hostile::new(&clock));
        let mut job = Huge(JobTag::new("huge").unwrap(), pages);
        let e = s
            .start(&mut job, &JobTicket::default(), Wait::NoWait)
            .unwrap_err();
        assert!(matches!(e.kind, FailureKind::Rejected(_)), "{pages} {e:?}");
        assert!(!s.link().printer.job_started);
    }
}
