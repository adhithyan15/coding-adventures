//! HP-P1 to HP-P10. Each runs random cases, must hold for the code as built and
//! must fail for the one switch that brings back its bug.

extern crate std;

use std::boxed::Box;
use std::format;
use std::panic::RefUnwindSafe;
use std::string::String;
use std::time::Duration;
use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use device_link::fake::{LinkEffect, LinkOp};
use effect_machine::Outbox;
use mono_clock::SimClock;

use crate::conformance;
use crate::effect::{PortCall, PortInput, PortRequest, PortResult, Ports};
use crate::fake::*;
use crate::flaws::{with_flaws, Flaws};
use crate::*;

const SEED: u64 = 0x4850_0001;
const CASES: usize = if cfg!(debug_assertions) { 500 } else { 5_000 };

/// The property holds for the code as built, and is falsified once the one
/// named defect is switched on.
fn holds_and_kills<T: std::fmt::Debug + Clone + 'static>(
    gen: impl Fn(&mut SplitMix64) -> T,
    prop: impl Fn(&T) -> bool + RefUnwindSafe,
    defect: Flaws,
) {
    let options = PbtOptions {
        num_tests: CASES,
        max_retries: 100,
        max_shrink_steps: 100,
        is_ci: true,
    };
    let check = || check_property(SEED, &options, |r| Ok(gen(r)), &prop, |v, _| (v, 0));
    let sound = check();
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    let killed = with_flaws(defect, check);
    assert!(!matches!(killed, Verdict::Pass), "{defect:?} survived");
}

fn on(set: fn(&mut Flaws)) -> Flaws {
    let mut flaws = Flaws::default();
    set(&mut flaws);
    flaws
}

/// A script of small numbers, each choosing one step.
fn script(rng: &mut SplitMix64) -> Vec<u8> {
    (0..1 + rng.bounded(30))
        .map(|_| rng.bounded(64) as u8)
        .collect()
}

fn props() -> LinkProperties {
    LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Full,
        delivery: device_link::Delivery::Acked,
        epoch: 1,
    }
}

// ---- HP-P1 -------------------------------------------------------------------

/// HP-P1: once a link has said `Disconnected` or `Closed`, every later read
/// and write fails. The defect forgets to kill a link that said it was gone.
#[test]
fn hp_p1_a_dead_link_stays_dead() {
    fn run(steps: &[u8]) -> bool {
        use LinkError::*;
        let errors = [Timeout, Disconnected, Busy, Closed, Protocol, Os(1)];
        let clock = SimClock::new();
        let fresh = || FakeLink::new(clock.clone(), props(), Default::default());
        let mut link = fresh();
        let mut dead = false;
        for &step in steps {
            let wait = Wait::after(&clock, Duration::from_secs(1));
            let outcome = match step % 5 {
                0 => link.write(b"x", wait).map_err(|e| e.error),
                1 => {
                    link.reply(b"y");
                    link.read(&mut [0; 4], wait).map(|_| ())
                }
                2 => {
                    link.fail_next(errors[usize::from(step / 5) % errors.len()]);
                    continue;
                }
                3 => {
                    let after = usize::from(step / 5) % 3;
                    link.inner_mut()
                        .faults_mut()
                        .queue(LinkOp::Write, LinkEffect::Disconnect { after });
                    continue;
                }
                _ => {
                    let _ = link.close();
                    dead = true;
                    continue;
                }
            };
            if dead && outcome.is_ok() {
                return false;
            }
            if matches!(outcome, Err(Disconnected | Closed)) {
                dead = true;
            }
        }
        true
    }
    holds_and_kills(script, |s| run(s), on(|f| f.forced_death_ignored = true));
}

// ---- HP-P2 -------------------------------------------------------------------

/// HP-P2: no `Debug` of USB facts, or of a port call or result, shows a
/// device's bytes, and so the serial in them. The defect prints the bytes.
#[test]
fn hp_p2_a_serial_number_is_never_printed() {
    let gen = |rng: &mut SplitMix64| -> String {
        (0..6 + rng.bounded(10))
            .map(|_| char::from(b'G' + rng.bounded(20) as u8))
            .collect()
    };
    #[allow(clippy::ptr_arg)]
    fn prop(serial: &String) -> bool {
        let id = format!("MFG:x;SN:{serial};");
        let usb = UsbFacts {
            device_id: Some(DeviceIdBytes::new(id.as_bytes())),
            // Devices repeat their serial in their own words and replies.
            manufacturer: Some(BoundedText::cut(&format!("Maker {serial}"))),
            name: Some(BoundedText::cut(serial)),
            status: Some(StatusBytes::new(serial.as_bytes())),
            ..UsbFacts::default()
        };
        let raw = serial.as_bytes().to_vec();
        let results = [
            PortResult::UsbFacts(Ok(vec![usb.clone()])),
            PortResult::Read(Ok(raw.clone())),
            PortResult::JournalLoaded(Ok(raw.clone())),
        ];
        let calls = [
            PortCall::Write { bytes: raw.clone() },
            PortCall::JournalAppend { bytes: raw.clone() },
            PortCall::JournalReplace { bytes: raw },
        ];
        let effect = Outbox::<(), ()>::new().effect(());
        let input = PortInput::Done(effect, results[0].clone());
        let shown = format!("{usb:?}{results:#?}{calls:?}{input:?}");
        let numbers = format!("{:?}", serial.as_bytes());
        !shown.contains(serial.as_str()) && !shown.contains(numbers.trim_matches(['[', ']']))
    }
    holds_and_kills(gen, prop, on(|f| f.debug_shows_device_bytes = true));
}

// ---- HP-P3 -------------------------------------------------------------------

/// HP-P3: whatever the fault, after a restart the journal holds the log as it
/// was before the last change or as it was meant to be after it; only an append
/// may stop part way, and then it keeps a prefix. The defect replaces the log
/// in place, so a crash part way loses both.
#[test]
fn hp_p3_a_journal_is_old_or_new() {
    fn run(steps: &[u8]) -> bool {
        let mut log = FakeJournal::new();
        let mut model: Vec<u8> = Vec::new();
        for (i, &step) in steps.iter().enumerate() {
            let record = vec![i as u8, step, b'\n'];
            let keep = usize::from(step / 16);
            let effect = match (step / 4) % 6 {
                0 => Some(JournalEffect::Fail(JournalError::Full)),
                1 => Some(JournalEffect::Crash),
                2 => Some(JournalEffect::Torn { keep }),
                3 => Some(JournalEffect::DoneThenCrash),
                _ => None,
            };
            let (op, wanted) = match step % 3 {
                0 => (JournalOp::Append, [model.clone(), record.clone()].concat()),
                1 => (JournalOp::Replace, record.clone()),
                _ => (JournalOp::Truncate, model[..keep.min(model.len())].to_vec()),
            };
            if let Some(e) = effect {
                log.inject(op, e);
            }
            let done = match op {
                JournalOp::Append => log.append(&record),
                JournalOp::Replace => log.replace(&record),
                _ => log.truncate(keep),
            };
            log.reboot();
            let disk = log.durable();
            let fine = if done.is_ok() {
                disk == wanted
            } else if op == JournalOp::Append {
                disk.starts_with(&model) && wanted.starts_with(disk)
            } else {
                disk == model || disk == wanted
            };
            if !fine {
                return false;
            }
            model = disk.to_vec();
        }
        true
    }
    holds_and_kills(script, |s| run(s), on(|f| f.replace_in_two_steps = true));
}

// ---- HP-P4 -------------------------------------------------------------------

/// HP-P4: no response is longer than the caller allowed, whatever happens on
/// the wire. The defect forgets the limit.
#[test]
fn hp_p4_a_reply_never_exceeds_the_limit() {
    fn run(steps: &[u8]) -> bool {
        let clock = SimClock::new();
        let mut http = FakeHttp::new(clock.clone(), Box::new(conformance::fake_server));
        steps.iter().all(|&step| {
            let effect = match (step / 8) % 5 {
                0 => Some(HttpEffect::Truncate {
                    keep: usize::from(step),
                }),
                1 => Some(HttpEffect::NotJson),
                2 => Some(HttpEffect::Duplicate),
                3 => Some(HttpEffect::ReplyLost(HttpError::Offline)),
                _ => None,
            };
            if let Some(e) = effect {
                http.inject(e);
            }
            let max = usize::from(step % 8);
            let request = HttpRequest {
                method: Method::Post,
                url: "https://x.test/echo".into(),
                headers: Vec::new(),
                body: vec![b'a'; usize::from(step)],
                max_response: max,
            };
            let wait = Wait::after(&clock, Duration::from_secs(1));
            http.send(&request, wait)
                .map_or(true, |reply| reply.body.len() <= max)
        })
    }
    holds_and_kills(script, |s| run(s), on(|f| f.reply_limit_ignored = true));
}

// ---- HP-P5 -------------------------------------------------------------------

/// HP-P5: each connection has a larger epoch than every earlier one, whatever
/// failed or was swapped in between. The defect starts counting again after a
/// failure.
#[test]
fn hp_p5_epochs_only_go_up() {
    fn run(steps: &[u8]) -> bool {
        let clock = SimClock::new();
        let mut connector = FakeConnector::new(clock.clone(), props());
        let mut last = 0;
        for &step in steps {
            match step % 4 {
                0 => connector.inject(IdentityEffect::Fail(ConnectError::Busy)),
                1 => connector.inject(IdentityEffect::Swapped(step)),
                _ => {}
            }
            match connector.connect(Wait::after(&clock, Duration::from_secs(1))) {
                Ok(link) => {
                    let epoch = link.properties().epoch;
                    if epoch <= last {
                        return false;
                    }
                    last = epoch;
                }
                Err(_) => {}
            }
        }
        true
    }
    holds_and_kills(script, |s| run(s), on(|f| f.epochs_restart = true));
}

// ---- HP-P6 and HP-P7: the driver ---------------------------------------------

/// Every port of one host, and the call performed against it.
fn with_ports<R>(clock: &SimClock, body: impl FnOnce(&mut Ports<'_, FakeConnector>) -> R) -> R {
    let mut connector = FakeConnector::new(clock.clone(), props());
    let mut http = FakeHttp::new(clock.clone(), Box::new(conformance::fake_server));
    let (mut secrets, mut journal) = (FakeSecrets::new(), FakeJournal::new());
    let wall = FakeWallClock::new(1);
    let (mut entropy, mut facts) = (FakeEntropy::new(), FakeFacts::default());
    let mut pacer = clock.clone();
    body(&mut Ports {
        connector: &mut connector,
        http: &mut http,
        secrets: &mut secrets,
        journal: &mut journal,
        clock,
        pacer: &mut pacer,
        wall: &wall,
        entropy: &mut entropy,
        facts: &mut facts,
        link: None,
    })
}

/// HP-P6: a request for more random bytes than the limit is refused, not
/// allocated. The defect forgets the limit.
#[test]
fn hp_p6_random_requests_are_bounded() {
    fn prop(len: &usize) -> bool {
        let result = with_ports(&SimClock::new(), |ports| {
            ports.perform(PortRequest {
                call: PortCall::Random { len: *len },
                deadline: Ticks(u64::MAX),
            })
        });
        let given = matches!(result, PortResult::Random(Ok(_)));
        given == (*len <= effect::MAX_RANDOM)
    }
    holds_and_kills(
        |rng| rng.bounded(2 * effect::MAX_RANDOM as u64 + 1) as usize,
        prop,
        on(|f| f.random_unbounded = true),
    );
}

/// Asks to append once; remembers what became of it.
struct Once {
    deadline: Ticks,
    saw: Vec<&'static str>,
}

enum In {
    Go,
    Port,
    Lapsed(&'static str),
}

impl From<PortInput> for In {
    fn from(_: PortInput) -> Self {
        In::Port
    }
}

impl effect_machine::Machine for Once {
    type Input = In;
    type Effect = PortRequest;
    type Event = ();
    fn lapsed(lapsed: effect_machine::Lapsed<In>) -> In {
        use effect_machine::Lapsed as L;
        In::Lapsed(match lapsed {
            L::NotStarted { .. } => "not started",
            L::InDoubt { .. } => "in doubt",
            _ => "other",
        })
    }
    fn handle(&mut self, input: In, _: Ticks, out: &mut Outbox<PortRequest, ()>) {
        match input {
            In::Go => {
                out.effect(PortRequest {
                    call: PortCall::JournalAppend { bytes: vec![1] },
                    deadline: self.deadline,
                });
            }
            In::Port => self.saw.push("done"),
            In::Lapsed(how) => self.saw.push(how),
        }
    }
}

/// A journal that takes `takes` to append.
struct Slow<'a>(FakeJournal, &'a SimClock, Duration);

impl JournalStore for Slow<'_> {
    fn load(&mut self) -> Result<Vec<u8>, JournalError> {
        self.0.load()
    }
    fn append(&mut self, bytes: &[u8]) -> Result<(), JournalError> {
        self.1.advance(self.2);
        self.0.append(bytes)
    }
    fn replace(&mut self, bytes: &[u8]) -> Result<(), JournalError> {
        self.0.replace(bytes)
    }
    fn truncate(&mut self, len: usize) -> Result<(), JournalError> {
        self.0.truncate(len)
    }
}

/// HP-P7: a call whose deadline is reached is not made; one that returns late
/// is reported in doubt and not made again. The defect gives requests no
/// deadline.
#[test]
fn hp_p7_a_late_call_is_in_doubt_and_an_expired_one_is_not_made() {
    fn prop(input: &(u64, u64)) -> bool {
        let (deadline, takes) = *input;
        let clock = SimClock::new();
        let mut journal = Slow(FakeJournal::new(), &clock, Duration::from_micros(takes));
        let mut machine = Once {
            deadline: Ticks(deadline),
            saw: Vec::new(),
        };
        with_ports(&clock, |ports| {
            let mut ports = Ports {
                connector: &mut *ports.connector,
                http: &mut *ports.http,
                secrets: &mut *ports.secrets,
                journal: &mut journal,
                clock: ports.clock,
                pacer: &mut *ports.pacer,
                wall: ports.wall,
                entropy: &mut *ports.entropy,
                facts: &mut *ports.facts,
                link: None,
            };
            effect::run_blocking(
                &mut machine,
                &mut ports,
                &mut Outbox::new(),
                &mut Some(In::Go),
                10,
                &mut |()| {},
            );
        });
        let (expected, made) = match () {
            () if deadline == 0 => ("not started", 0),
            () if takes >= deadline => ("in doubt", 1),
            () => ("done", 1),
        };
        machine.saw == [expected] && journal.0.durable().len() == made
    }
    holds_and_kills(
        |rng| (rng.bounded(5), rng.bounded(5)),
        prop,
        on(|f| f.requests_never_expire = true),
    );
}

// ---- HP-P8 to HP-P10: what is shown and kept ---------------------------------

fn word(rng: &mut SplitMix64) -> String {
    (0..6 + rng.bounded(8))
        .map(|_| char::from(b'G' + rng.bounded(20) as u8))
        .collect()
}

/// HP-P8: `Debug` of a request shows no user name, password, query or
/// fragment. The defect keeps the user information.
#[test]
fn hp_p8_a_url_is_shown_without_its_secrets() {
    #[allow(clippy::ptr_arg)]
    fn prop(input: &(String, String)) -> bool {
        let (secret, host) = input;
        let request = HttpRequest {
            method: Method::Get,
            url: format!("https://u:{secret}@{host}.test/p?{secret}#{secret}"),
            headers: Vec::new(),
            body: Vec::new(),
            max_response: 0,
        };
        let shown = format!("{request:?}");
        // The two words are independent; skip the rare overlap.
        host.contains(secret.as_str()) || !shown.contains(secret.as_str())
    }
    holds_and_kills(
        |rng| (word(rng), word(rng)),
        prop,
        on(|f| f.url_userinfo_shown = true),
    );
}

/// HP-P9: a name offered for showing never repeats the serial the device ID
/// declares. The defect does not look.
#[test]
fn hp_p9_a_shown_name_withholds_the_declared_serial() {
    #[allow(clippy::ptr_arg)]
    fn prop(serial: &String) -> bool {
        let usb = UsbFacts {
            device_id: Some(DeviceIdBytes::new(format!("SN:{serial};").into_bytes())),
            manufacturer: Some(BoundedText::cut(&format!("Maker {serial}"))),
            name: Some(BoundedText::cut(&format!("{serial} box"))),
            ..UsbFacts::default()
        };
        [usb.shown_manufacturer(), usb.shown_name()]
            .iter()
            .all(|shown| shown.is_some_and(|text| !text.contains(serial.as_str())))
    }
    holds_and_kills(word, prop, on(|f| f.names_not_scrubbed = true));
}

/// HP-P10: the bytes kept from a device are bounded. The defect keeps all.
#[test]
fn hp_p10_device_bytes_are_bounded() {
    fn prop(len: &usize) -> bool {
        let bytes = vec![7; *len];
        let status = StatusBytes::new(bytes.clone());
        let id = DeviceIdBytes::new(bytes);
        status.expose_with_serial().len() == (*len).min(MAX_STATUS_BYTES)
            && id.expose_with_serial().len() == (*len).min(MAX_DEVICE_ID_ANSWER)
    }
    holds_and_kills(
        |rng| rng.bounded(2 * MAX_STATUS_BYTES as u64) as usize,
        prop,
        on(|f| f.device_bytes_unbounded = true),
    );
}
