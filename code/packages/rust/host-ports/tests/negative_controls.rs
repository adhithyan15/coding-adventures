//! A check that cannot fail proves nothing. For every rule of every suite there
//! is one adapter here that breaks it: an honest fake with one bug switched on.
//! The suite must answer with exactly that rule, and the list of bugs must be
//! the list of rules (`conformance::RULES`), so a new rule without a control
//! fails this test.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use host_ports::conformance::{self, Peer, Violation, RULES};
use host_ports::fake::*;
use host_ports::*;
use mono_clock::{MonoClock, SimClock};

fn props() -> LinkProperties {
    LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Full,
        delivery: device_link::Delivery::Acked,
        epoch: 7,
    }
}

// ---- port 1: the link --------------------------------------------------------

/// A memory link with at most one bug, named after the rule it breaks.
struct BadLink {
    inner: MemoryLink,
    bug: &'static str,
    closes: u32,
    /// Bytes a buggy link claims the device said.
    invented: bool,
}

impl ByteLink for BadLink {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        let past = WriteError::nothing_sent(LinkError::Timeout);
        match self.bug {
            "write_past_deadline_must_time_out_and_send_nothing" => Ok(()),
            // The second half of the same rule: the wrong error.
            "write_past_deadline#error" if data == [1, 2, 3] => {
                Err(WriteError::nothing_sent(LinkError::Busy))
            }
            // Sends first, then notices the time.
            "an_expired_write_must_not_reach_the_device" => {
                let late = self.inner.write(data, Wait::NoWait);
                match wait {
                    Wait::Until(_) if data == [1, 2, 3] => Err(past),
                    _ => late,
                }
            }
            "a_write_must_succeed" => Err(past),
            "written_bytes_must_arrive_unchanged_in_order" => {
                // Accepts everything and delivers nothing.
                self.inner.write(data, wait)?;
                Ok(())
            }
            "write_after_close_must_say_closed" if self.closes > 0 => Ok(()),
            _ => self.inner.write(data, wait),
        }
    }

    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        match self.bug {
            "read_past_deadline_must_time_out" => Ok(0),
            "reading_a_write_only_link_is_unsupported" => Ok(0),
            "empty_buffer_reads_nothing" if buf.is_empty() => Ok(1),
            "read_must_return_what_the_device_said" => {
                let n = self.inner.read(buf, wait)?;
                buf[..n].reverse();
                Ok(n)
            }
            "a_quiet_read_must_not_invent_bytes"
                if wait == Wait::NoWait && !buf.is_empty() && self.invented =>
            {
                buf[0] = 0;
                Ok(1)
            }
            "read_after_close_must_say_closed" if self.closes > 0 => Ok(0),
            _ => {
                let got = self.inner.read(buf, wait);
                self.invented |= matches!(got, Ok(n) if n > 0);
                got
            }
        }
    }

    fn properties(&self) -> LinkProperties {
        let mut p = self.inner.properties();
        if self.bug == "epoch_must_not_change_on_a_link" && self.inner.written() == b"abcde" {
            p.epoch += 1;
        }
        if self.bug == "reading_a_write_only_link_is_unsupported" {
            p.direction = Direction::WriteOnly;
        }
        p
    }

    fn close(&mut self) -> Result<(), LinkError> {
        self.closes += 1;
        match (self.bug, self.closes) {
            ("close_must_succeed", 1) => Err(LinkError::Os(1)),
            ("close_must_be_idempotent", 2) => Err(LinkError::Closed),
            _ => self.inner.close(),
        }
    }
}

struct Far;

impl Peer<BadLink> for Far {
    fn say(&mut self, link: &mut BadLink, bytes: &[u8]) {
        link.inner.push_incoming(bytes);
    }
    fn heard(&mut self, link: &mut BadLink) -> Vec<u8> {
        if link.bug == "written_bytes_must_arrive_unchanged_in_order" {
            return Vec::new();
        }
        link.inner.written().to_vec()
    }
}

fn byte_link(bug: &'static str) -> Result<(), Violation> {
    let clock = SimClock::new();
    let mut link = BadLink {
        inner: MemoryLink::new(clock.clone(), props(), Default::default()),
        bug,
        closes: 0,
        invented: false,
    };
    conformance::byte_link(&mut link, &mut Far, &clock)
}

// ---- port 1: the connector ---------------------------------------------------

struct BadConnector {
    clock: SimClock,
    bug: &'static str,
    epoch: u32,
}

impl Connector for BadConnector {
    type Link = BadLink;
    fn connect(&mut self, wait: Wait) -> Result<BadLink, ConnectError> {
        let expired = wait.is_expired(self.clock.now());
        if expired && self.bug != "connect_past_deadline_must_fail" {
            return Err(ConnectError::Timeout);
        }
        if self.bug == "connect_must_succeed" {
            return Err(ConnectError::NotFound);
        }
        if self.bug != "each_connection_needs_a_larger_epoch" {
            self.epoch += 1;
        }
        let mut p = props();
        p.epoch = self.epoch;
        Ok(BadLink {
            inner: MemoryLink::new(self.clock.clone(), p, Default::default()),
            bug: if self.bug == "close_must_succeed" {
                self.bug
            } else {
                ""
            },
            closes: 0,
            invented: false,
        })
    }
}

fn connector(bug: &'static str) -> Result<(), Violation> {
    let clock = SimClock::new();
    let mut c = BadConnector {
        clock: clock.clone(),
        bug,
        epoch: 0,
    };
    conformance::connector(&mut c, &clock)
}

// ---- port 2: HTTP ------------------------------------------------------------

struct BadHttp {
    clock: SimClock,
    bug: &'static str,
    jar: bool,
}

impl HttpTransport for BadHttp {
    fn send(&mut self, r: &HttpRequest, wait: Wait) -> Result<HttpResponse, HttpError> {
        let expired = wait.is_expired(self.clock.now());
        if expired && self.bug != "request_past_deadline_must_time_out" {
            return Err(HttpError::Timeout);
        }
        let mut r = r.clone();
        match self.bug {
            "body_must_arrive_unchanged" => r.body.truncate(1),
            "headers_must_arrive" => r.headers.clear(),
            _ => {}
        }
        if self.bug == "cookies_must_not_be_kept" && self.jar {
            r.headers.push(("cookie".into(), "kept".into()));
        }
        let mut reply = conformance::fake_server(&r);
        let path = r.url.rsplit('/').next().unwrap_or("");
        if (self.bug == "body#status" && path == "echo")
            || (self.bug == "retry#status" && path == "status")
        {
            reply.status = 500;
        }
        self.jar |= path == "cookie";
        match self.bug {
            "any_status_is_a_response_with_retry_after" => reply.retry_after_s = None,
            "redirects_must_not_be_followed" if reply.status == 302 => reply.status = 200,
            "cookie_path_must_answer" if path == "cookie" => return Err(HttpError::Refused),
            "a_reply_over_the_limit_must_be_too_large" => {
                reply.body.truncate(r.max_response);
                return Ok(reply);
            }
            _ => {}
        }
        if reply.body.len() > r.max_response {
            return Err(HttpError::TooLarge);
        }
        Ok(reply)
    }
}

fn http(bug: &'static str) -> Result<(), Violation> {
    let clock = SimClock::new();
    let mut transport = BadHttp {
        clock: clock.clone(),
        bug,
        jar: false,
    };
    conformance::http(&mut transport, "https://x.test", &clock)
}

// ---- port 3: secrets ---------------------------------------------------------

/// What "the disk" holds, shared between reopenings.
type Disk = Rc<RefCell<[Option<Secret>; 3]>>;

struct BadSecrets {
    disk: Disk,
    bug: &'static str,
    /// Writes this handle has not put on the disk.
    memory: [Option<Secret>; 3],
}

fn index(slot: Slot) -> usize {
    match slot {
        Slot::PairedServer => 0,
        Slot::DeviceKey => 1,
        // A store that files the LAN credential with the server token.
        Slot::LanClient => 2,
    }
}

impl SecretStore for BadSecrets {
    fn load(&mut self, slot: Slot) -> Result<Option<Secret>, SecretError> {
        let at = index(slot);
        if let Some(cached) = &self.memory[at] {
            return Ok(Some(cached.clone()));
        }
        let held = self.disk.borrow()[at].clone();
        Ok(match self.bug {
            "an_empty_slot_loads_as_none" => Some(held.unwrap_or_else(|| Secret::new(""))),
            "a_saved_secret_loads_back" => held.map(|_| Secret::new("wrong")),
            _ => held,
        })
    }

    fn save(&mut self, slot: Slot, value: &Secret) -> Result<(), SecretError> {
        let at = index(slot);
        let overwrite = self.disk.borrow()[at].is_some();
        match self.bug {
            "save#second_slot" if slot == Slot::DeviceKey => return Err(SecretError::Full),
            "save_must_succeed" => return Err(SecretError::Full),
            "overwrite_must_succeed" if overwrite => return Err(SecretError::Full),
            "an_overwrite_must_survive_reopening" if overwrite => {
                self.memory[at] = Some(value.clone());
                return Ok(());
            }
            // Saving one slot damages the other, but only an overwrite.
            "slots_are_independent" if overwrite => {
                self.disk.borrow_mut()[1 - at] = None;
            }
            _ => {}
        }
        self.disk.borrow_mut()[at] = Some(value.clone());
        Ok(())
    }

    fn delete(&mut self, slot: Slot) -> Result<(), SecretError> {
        match self.bug {
            "delete_of_anything_must_succeed" => return Err(SecretError::Denied),
            "a_deleted_secret_is_gone" => return Ok(()),
            _ => {}
        }
        self.memory[index(slot)] = None;
        self.disk.borrow_mut()[index(slot)] = None;
        Ok(())
    }
}

fn secret_store(bug: &'static str) -> Result<(), Violation> {
    let disk = Disk::default();
    conformance::secret_store(|| BadSecrets {
        disk: disk.clone(),
        bug,
        memory: [None, None, None],
    })
}

// ---- port 4: journal ---------------------------------------------------------

struct BadJournal {
    disk: Rc<RefCell<Vec<u8>>>,
    bug: &'static str,
    /// Appends or a replacement still only in memory.
    cache: Option<Vec<u8>>,
    truncated: Rc<Cell<bool>>,
}

impl JournalStore for BadJournal {
    fn load(&mut self) -> Result<Vec<u8>, JournalError> {
        if let Some(cache) = &self.cache {
            return Ok(cache.clone());
        }
        let mut held = self.disk.borrow().clone();
        if self.bug == "an_emptied_log_is_empty" && held.is_empty() {
            held.push(0);
        }
        Ok(held)
    }

    fn append(&mut self, bytes: &[u8]) -> Result<(), JournalError> {
        match self.bug {
            "append_must_succeed" => return Err(JournalError::Full),
            "appends_must_survive_reopening_in_order" => {
                let mut all = self.load()?;
                all.extend_from_slice(bytes);
                self.cache = Some(all);
                return Ok(());
            }
            // After a truncate, writes at the wrong place.
            "append_after_truncate_joins_on" if self.truncated.get() => {
                self.disk.borrow_mut().extend_from_slice(b"\0");
            }
            _ => {}
        }
        self.disk.borrow_mut().extend_from_slice(bytes);
        Ok(())
    }

    fn replace(&mut self, bytes: &[u8]) -> Result<(), JournalError> {
        match self.bug {
            "replace_must_succeed" => return Err(JournalError::Denied),
            "a_replace_must_survive_reopening" if bytes == b"new\n" => {
                self.cache = Some(bytes.to_vec());
                return Ok(());
            }
            _ => {}
        }
        self.cache = None;
        *self.disk.borrow_mut() = bytes.to_vec();
        Ok(())
    }

    fn truncate(&mut self, len: usize) -> Result<(), JournalError> {
        let past = len > self.disk.borrow().len();
        match self.bug {
            "truncate_must_succeed" => return Err(JournalError::Denied),
            "truncate_keeps_the_first_bytes" => return Ok(()),
            "truncate_past_the_end_must_succeed" if past => return Err(JournalError::Corrupt),
            "truncate_must_never_pad" => {
                self.disk.borrow_mut().resize(len, 0);
                return Ok(());
            }
            _ => {}
        }
        self.truncated.set(true);
        self.disk.borrow_mut().truncate(len);
        Ok(())
    }
}

fn journal_store(bug: &'static str) -> Result<(), Violation> {
    let disk = Rc::new(RefCell::new(Vec::new()));
    let truncated = Rc::new(Cell::new(false));
    conformance::journal_store(|| BadJournal {
        disk: disk.clone(),
        bug,
        cache: None,
        truncated: truncated.clone(),
    })
}

// ---- port 5: time and randomness ---------------------------------------------

struct BadClock {
    bug: &'static str,
    ticks: Cell<u64>,
}

impl MonoClock for BadClock {
    fn now(&self) -> Ticks {
        let t = self.ticks.get();
        if self.bug == "a_clock_must_never_go_back" {
            // Runs backwards from a second after boot.
            self.ticks.set(t + 1);
            return Ticks(1_000_000 - t.min(1_000_000));
        }
        Ticks(t)
    }
}

/// Never moves the clock, which is right only for the other bug.
struct NoPause;

impl Pacer for NoPause {
    fn pause(&mut self, _: Duration) {}
}

fn clock(bug: &'static str) -> Result<(), Violation> {
    let clock = BadClock {
        bug,
        ticks: Cell::new(0),
    };
    conformance::clock(&clock, &mut NoPause)
}

/// A board with a dead battery that reports 1970 as though it knew.
struct Guesses;

impl WallClock for Guesses {
    fn unix_seconds(&self) -> Option<u64> {
        Some(12)
    }
}

/// An honest counting source with one bug.
struct Entropic {
    inner: FakeEntropy,
    bug: &'static str,
}

impl Entropy for Entropic {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
        match self.bug {
            "fill_must_succeed" => Err(EntropyError::Unavailable),
            "an_empty_fill_succeeds" if buf.is_empty() => Err(EntropyError::Unavailable),
            "fills#zero" => {
                buf.fill(0);
                Ok(())
            }
            "fills_must_differ" => {
                buf.fill(4);
                Ok(())
            }
            _ => self.inner.fill(buf),
        }
    }
}

// ---- port 6: hardware facts --------------------------------------------------

struct BadFacts {
    bug: &'static str,
    device_calls: u32,
    usb_calls: u32,
}

impl HardwareFacts for BadFacts {
    fn device(&mut self) -> Result<DeviceFacts, FactsError> {
        self.device_calls += 1;
        match self.bug {
            "device_facts_must_be_readable" => Err(FactsError::Os(1)),
            "unchanged_hardware_gives_the_same_facts" if self.device_calls > 1 => {
                Err(FactsError::Unavailable)
            }
            _ => Ok(DeviceFacts::default()),
        }
    }
    fn usb(&mut self) -> Result<Vec<UsbFacts>, FactsError> {
        self.usb_calls += 1;
        match self.bug {
            "usb_facts_must_be_readable" => Err(FactsError::Os(1)),
            "unchanged_usb_gives_the_same_facts" if self.usb_calls > 1 => {
                Ok(vec![UsbFacts::default()])
            }
            _ => Ok(Vec::new()),
        }
    }
}

// ---- the whole list ----------------------------------------------------------

fn run(suite: &str, bug: &'static str) -> Result<(), Violation> {
    match suite {
        "byte_link" => byte_link(bug),
        "connector" => connector(bug),
        "http" => http(bug),
        "secret_store" => secret_store(bug),
        "journal_store" => journal_store(bug),
        "clock" => clock(bug),
        "wall_clock" => conformance::wall_clock(&Guesses),
        "entropy" => conformance::entropy(&mut Entropic {
            inner: FakeEntropy::new(),
            bug,
        }),
        "hardware_facts" => conformance::hardware_facts(&mut BadFacts {
            bug,
            device_calls: 0,
            usb_calls: 0,
        }),
        other => panic!("no broken adapter for suite {other}"),
    }
}

#[test]
fn every_rule_rejects_an_adapter_that_breaks_it() {
    assert!(!RULES.is_empty());
    let distinct: BTreeSet<_> = RULES.iter().collect();
    assert_eq!(distinct.len(), RULES.len(), "a rule is listed twice");
    for &full in RULES {
        let (suite, bug) = full.split_once(": ").expect("suite: rule");
        assert_eq!(run(suite, bug), Err(Violation(full)), "{full}");
    }
}

/// The broken adapters are honest when no bug is switched on, so each failure
/// above is the bug's doing and not a mistake in the double.
#[test]
fn the_doubles_pass_with_no_bug() {
    for suite in [
        "byte_link",
        "connector",
        "http",
        "secret_store",
        "journal_store",
        "entropy",
        "hardware_facts",
    ] {
        assert_eq!(run(suite, ""), Ok(()), "{suite}");
    }
}

/// Rules with two conditions: each half is enough to break them.
#[test]
fn the_other_half_of_a_two_part_rule_is_checked_too() {
    for (suite, bug, rule) in [
        (
            "byte_link",
            "write_past_deadline#error",
            "byte_link: write_past_deadline_must_time_out_and_send_nothing",
        ),
        ("http", "body#status", "http: body_must_arrive_unchanged"),
        (
            "http",
            "retry#status",
            "http: any_status_is_a_response_with_retry_after",
        ),
        (
            "secret_store",
            "save#second_slot",
            "secret_store: save_must_succeed",
        ),
        ("entropy", "fills#zero", "entropy: fills_must_differ"),
    ] {
        assert_eq!(run(suite, bug), Err(Violation(rule)), "{bug}");
    }
}
