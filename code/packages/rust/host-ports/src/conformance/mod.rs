//! One suite per port, run against every real adapter and against the fake.
//!
//! Each returns the first [`Violation`] found. A violation is a short token
//! naming the broken rule, so a failing adapter says which one.
//!
//! These check what can be checked from outside without provoking faults.
//! Faults only one OS can produce are the adapter's own tests (PRN32 section
//! 9). The secret and journal suites **overwrite what is stored**: run them
//! against a scratch store only.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use device_link::{ByteLink, Connector, Direction, LinkError};
use mono_clock::{Ticks, Wait};

use crate::{
    Clock, Entropy, HardwareFacts, HttpError, HttpRequest, HttpResponse, HttpTransport,
    JournalStore, Method, Pacer, Secret, SecretStore, Slot, WallClock,
};

/// Every rule, as `suite: rule`. The negative-control test breaks an adapter
/// once per entry and fails if any entry has no control, and `rule` refuses a
/// name that is not listed, so the list cannot fall behind the suites.
pub const RULES: &[&str] = &[
    "byte_link: write_past_deadline_must_time_out_and_send_nothing",
    "byte_link: an_expired_write_must_not_reach_the_device",
    "byte_link: read_past_deadline_must_time_out",
    "byte_link: empty_buffer_reads_nothing",
    "byte_link: a_write_must_succeed",
    "byte_link: written_bytes_must_arrive_unchanged_in_order",
    "byte_link: read_must_return_what_the_device_said",
    "byte_link: a_quiet_read_must_not_invent_bytes",
    "byte_link: reading_a_write_only_link_is_unsupported",
    "byte_link: epoch_must_not_change_on_a_link",
    "byte_link: close_must_succeed",
    "byte_link: close_must_be_idempotent",
    "byte_link: read_after_close_must_say_closed",
    "byte_link: write_after_close_must_say_closed",
    "connector: connect_past_deadline_must_fail",
    "connector: connect_must_succeed",
    "connector: each_connection_needs_a_larger_epoch",
    "connector: close_must_succeed",
    "http: request_past_deadline_must_time_out",
    "http: body_must_arrive_unchanged",
    "http: headers_must_arrive",
    "http: any_status_is_a_response_with_retry_after",
    "http: redirects_must_not_be_followed",
    "http: a_reply_over_the_limit_must_be_too_large",
    "http: cookie_path_must_answer",
    "http: cookies_must_not_be_kept",
    "secret_store: delete_of_anything_must_succeed",
    "secret_store: an_empty_slot_loads_as_none",
    "secret_store: save_must_succeed",
    "secret_store: a_saved_secret_loads_back",
    "secret_store: overwrite_must_succeed",
    "secret_store: an_overwrite_must_survive_reopening",
    "secret_store: slots_are_independent",
    "secret_store: a_deleted_secret_is_gone",
    "journal_store: replace_must_succeed",
    "journal_store: an_emptied_log_is_empty",
    "journal_store: append_must_succeed",
    "journal_store: appends_must_survive_reopening_in_order",
    "journal_store: truncate_must_succeed",
    "journal_store: truncate_keeps_the_first_bytes",
    "journal_store: truncate_past_the_end_must_succeed",
    "journal_store: truncate_must_never_pad",
    "journal_store: append_after_truncate_joins_on",
    "journal_store: a_replace_must_survive_reopening",
    "clock: a_clock_must_never_go_back",
    "clock: a_pause_must_move_the_clock_at_least_that_far",
    "wall_clock: an_unset_clock_must_say_none",
    "entropy: fill_must_succeed",
    "entropy: fills_must_differ",
    "entropy: an_empty_fill_succeeds",
    "hardware_facts: device_facts_must_be_readable",
    "hardware_facts: usb_facts_must_be_readable",
    "hardware_facts: unchanged_hardware_gives_the_same_facts",
    "hardware_facts: unchanged_usb_gives_the_same_facts",
];

/// Which rule an adapter broke.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Violation(pub &'static str);

/// `Ok` if `holds`, else the named violation.
fn rule(holds: bool, name: &'static str) -> Result<(), Violation> {
    debug_assert!(RULES.contains(&name), "rule missing from RULES: {name}");
    if holds {
        Ok(())
    } else {
        Err(Violation(name))
    }
}

/// The far end of the link under test: the device, as the test harness sees
/// it. For a real adapter this is the other side of a pseudo-terminal or a
/// loopback socket, and `link` is ignored; a fake keeps both ends in the link.
pub trait Peer<L> {
    /// The device says `bytes`.
    fn say(&mut self, link: &mut L, bytes: &[u8]);
    /// Everything the device has been sent since the link was made. A real
    /// harness waits (with its own bound) for bytes still in flight.
    fn heard(&mut self, link: &mut L) -> Vec<u8>;
}

/// The most reads spent collecting the device's few bytes.
const MAX_POLLS: usize = 1000;

/// A connected link with nothing pending in either direction. Closes it.
///
/// It moves real bytes both ways: a link that loses or changes them fails.
pub fn byte_link<L: ByteLink>(
    link: &mut L,
    peer: &mut dyn Peer<L>,
    clock: &dyn Clock,
) -> Result<(), Violation> {
    let epoch = link.properties().epoch;
    let mut buf = [0u8; 16];
    let expired = Wait::Until(clock.now());
    rule(
        link.write(&[1, 2, 3], expired)
            .is_err_and(|e| e.error == LinkError::Timeout && e.progress.at_least() == 0),
        "byte_link: write_past_deadline_must_time_out_and_send_nothing",
    )?;
    rule(
        peer.heard(link).is_empty(),
        "byte_link: an_expired_write_must_not_reach_the_device",
    )?;
    let soon = || Wait::after(clock, Duration::from_secs(1));
    rule(
        link.write(b"abc", soon()).is_ok() && link.write(b"de", soon()).is_ok(),
        "byte_link: a_write_must_succeed",
    )?;
    rule(
        peer.heard(link) == b"abcde",
        "byte_link: written_bytes_must_arrive_unchanged_in_order",
    )?;
    if link.properties().direction == Direction::WriteOnly {
        rule(
            link.read(&mut buf, soon()) == Err(LinkError::Unsupported),
            "byte_link: reading_a_write_only_link_is_unsupported",
        )?;
    } else {
        rule(
            link.read(&mut buf, expired) == Err(LinkError::Timeout),
            "byte_link: read_past_deadline_must_time_out",
        )?;
        rule(
            link.read(&mut [], Wait::NoWait) == Ok(0),
            "byte_link: empty_buffer_reads_nothing",
        )?;
        peer.say(link, b"ready");
        let mut got = Vec::new();
        for _ in 0..MAX_POLLS {
            match link.read(&mut buf, soon()) {
                Ok(n) => got.extend_from_slice(&buf[..n.min(buf.len())]),
                Err(_) => break,
            }
            if got.len() >= 5 {
                break;
            }
        }
        rule(
            got == b"ready",
            "byte_link: read_must_return_what_the_device_said",
        )?;
        rule(
            matches!(
                link.read(&mut buf, Wait::NoWait),
                Ok(0) | Err(LinkError::Timeout)
            ),
            "byte_link: a_quiet_read_must_not_invent_bytes",
        )?;
    }
    rule(
        link.properties().epoch == epoch,
        "byte_link: epoch_must_not_change_on_a_link",
    )?;
    rule(link.close().is_ok(), "byte_link: close_must_succeed")?;
    rule(link.close().is_ok(), "byte_link: close_must_be_idempotent")?;
    rule(
        link.read(&mut buf, soon()) == Err(LinkError::Closed),
        "byte_link: read_after_close_must_say_closed",
    )?;
    rule(
        link.write(&[1], soon())
            .is_err_and(|e| e.error == LinkError::Closed),
        "byte_link: write_after_close_must_say_closed",
    )
}

/// A connector whose device is present.
pub fn connector<K>(connector: &mut K, clock: &dyn Clock) -> Result<(), Violation>
where
    K: Connector,
    K::Link: ByteLink,
{
    rule(
        connector.connect(Wait::Until(clock.now())).is_err(),
        "connector: connect_past_deadline_must_fail",
    )?;
    let mut last = None;
    for _ in 0..3 {
        let wait = Wait::after(clock, Duration::from_secs(10));
        let mut link = connector
            .connect(wait)
            .map_err(|_| Violation("connector: connect_must_succeed"))?;
        let epoch = link.properties().epoch;
        rule(
            last.is_none_or(|l| epoch > l),
            "connector: each_connection_needs_a_larger_epoch",
        )?;
        last = Some(epoch);
        rule(link.close().is_ok(), "connector: close_must_succeed")?;
    }
    Ok(())
}

/// The HTTP suite needs a server. It serves these paths under `base`:
///
/// | path        | does |
/// |-------------|------|
/// | `/echo`     | `200`, the request body back |
/// | `/header`   | `200` with the value of the `x-probe` header |
/// | `/status`   | `429` with `Retry-After: 7` |
/// | `/redirect` | `302` to `/echo` |
/// | `/large`    | `200` with 1024 bytes |
/// | `/cookie`   | sets a cookie; `200` with the `Cookie` header it was sent, or an empty body |
///
/// `fake_server` in this module is that server for the fake.
pub fn http(
    transport: &mut dyn HttpTransport,
    base: &str,
    clock: &dyn Clock,
) -> Result<(), Violation> {
    let request = |path: &str, body: &[u8]| HttpRequest {
        method: Method::Post,
        url: String::from(base) + path,
        headers: Vec::new(),
        body: body.to_vec(),
        max_response: 512,
    };
    rule(
        transport.send(&request("/echo", b"x"), Wait::Until(clock.now()))
            == Err(HttpError::Timeout),
        "http: request_past_deadline_must_time_out",
    )?;
    rule(
        transport
            .send(
                &request("/echo", b"hello"),
                Wait::after(clock, Duration::from_secs(10)),
            )
            .is_ok_and(|r| r.status == 200 && r.body == b"hello"),
        "http: body_must_arrive_unchanged",
    )?;
    let mut with_header = request("/header", b"");
    with_header
        .headers
        .push((String::from("x-probe"), String::from("seen")));
    rule(
        transport
            .send(&with_header, Wait::after(clock, Duration::from_secs(10)))
            .is_ok_and(|r| r.body == b"seen"),
        "http: headers_must_arrive",
    )?;
    let mut send = |path: &str, body: &[u8]| {
        let wait = Wait::after(clock, Duration::from_secs(10));
        transport.send(&request(path, body), wait)
    };
    rule(
        send("/status", b"").is_ok_and(|r| r.status == 429 && r.retry_after_s == Some(7)),
        "http: any_status_is_a_response_with_retry_after",
    )?;
    rule(
        send("/redirect", b"").is_ok_and(|r| r.status == 302),
        "http: redirects_must_not_be_followed",
    )?;
    rule(
        send("/large", b"") == Err(HttpError::TooLarge),
        "http: a_reply_over_the_limit_must_be_too_large",
    )?;
    rule(
        send("/cookie", b"").is_ok(),
        "http: cookie_path_must_answer",
    )?;
    rule(
        send("/cookie", b"").is_ok_and(|r| r.body.is_empty()),
        "http: cookies_must_not_be_kept",
    )
}

/// The server [`http`] expects, for a transport that takes one in memory.
pub fn fake_server(request: &HttpRequest) -> HttpResponse {
    let reply = |status, body: Vec<u8>| HttpResponse {
        status,
        retry_after_s: None,
        body,
    };
    let path = request.url.rsplit('/').next().unwrap_or("");
    match path {
        "echo" => reply(200, request.body.clone()),
        "header" => reply(
            200,
            request
                .headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-probe"))
                .flat_map(|(_, value)| value.bytes())
                .collect(),
        ),
        "status" => HttpResponse {
            status: 429,
            retry_after_s: Some(7),
            body: Vec::new(),
        },
        "redirect" => reply(302, Vec::new()),
        "large" => reply(200, vec![b'a'; 1024]),
        "cookie" => reply(
            200,
            request
                .headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("cookie"))
                .flat_map(|(_, value)| value.bytes())
                .collect(),
        ),
        _ => reply(404, Vec::new()),
    }
}

/// `open` gives a handle on the same scratch store each time, as a restarted
/// program would get. Overwrites all slots and leaves them empty.
pub fn secret_store<S: SecretStore>(mut open: impl FnMut() -> S) -> Result<(), Violation> {
    let mut store = open();
    let (a, b, c) = (Secret::new("a"), Secret::new("b"), Secret::new("c"));
    let d = Secret::new("d");
    for slot in [Slot::PairedServer, Slot::DeviceKey, Slot::LanClient] {
        rule(
            store.delete(slot).is_ok(),
            "secret_store: delete_of_anything_must_succeed",
        )?;
        rule(
            store.load(slot) == Ok(None),
            "secret_store: an_empty_slot_loads_as_none",
        )?;
    }
    rule(
        store.save(Slot::PairedServer, &a).is_ok()
            && store.save(Slot::DeviceKey, &b).is_ok()
            && store.save(Slot::LanClient, &d).is_ok(),
        "secret_store: save_must_succeed",
    )?;
    rule(
        store.load(Slot::PairedServer) == Ok(Some(a)),
        "secret_store: a_saved_secret_loads_back",
    )?;
    rule(
        store.save(Slot::PairedServer, &c).is_ok(),
        "secret_store: overwrite_must_succeed",
    )?;
    drop(store);
    let mut store = open();
    rule(
        store.load(Slot::PairedServer) == Ok(Some(c)),
        "secret_store: an_overwrite_must_survive_reopening",
    )?;
    rule(
        store.load(Slot::DeviceKey) == Ok(Some(b)),
        "secret_store: slots_are_independent",
    )?;
    rule(
        store.load(Slot::LanClient) == Ok(Some(d)),
        "secret_store: slots_are_independent",
    )?;
    for slot in [Slot::PairedServer, Slot::DeviceKey, Slot::LanClient] {
        rule(
            store.delete(slot).is_ok(),
            "secret_store: delete_of_anything_must_succeed",
        )?;
        rule(
            store.load(slot) == Ok(None),
            "secret_store: a_deleted_secret_is_gone",
        )?;
    }
    Ok(())
}

/// `open` as for [`secret_store`]. Replaces the scratch log.
pub fn journal_store<J: JournalStore>(mut open: impl FnMut() -> J) -> Result<(), Violation> {
    let mut log = open();
    let holds = |log: &mut J, want: &[u8]| log.load().is_ok_and(|got| got == want);
    rule(
        log.replace(b"").is_ok(),
        "journal_store: replace_must_succeed",
    )?;
    rule(
        holds(&mut log, b""),
        "journal_store: an_emptied_log_is_empty",
    )?;
    rule(
        log.append(b"one\n").is_ok() && log.append(b"two\n").is_ok(),
        "journal_store: append_must_succeed",
    )?;
    drop(log);
    let mut log = open();
    rule(
        holds(&mut log, b"one\ntwo\n"),
        "journal_store: appends_must_survive_reopening_in_order",
    )?;
    rule(
        log.truncate(4).is_ok(),
        "journal_store: truncate_must_succeed",
    )?;
    rule(
        holds(&mut log, b"one\n"),
        "journal_store: truncate_keeps_the_first_bytes",
    )?;
    rule(
        log.truncate(100).is_ok(),
        "journal_store: truncate_past_the_end_must_succeed",
    )?;
    rule(
        holds(&mut log, b"one\n"),
        "journal_store: truncate_must_never_pad",
    )?;
    rule(
        log.append(b"3\n").is_ok(),
        "journal_store: append_must_succeed",
    )?;
    rule(
        holds(&mut log, b"one\n3\n"),
        "journal_store: append_after_truncate_joins_on",
    )?;
    rule(
        log.replace(b"new\n").is_ok(),
        "journal_store: replace_must_succeed",
    )?;
    drop(log);
    let mut log = open();
    rule(
        holds(&mut log, b"new\n"),
        "journal_store: a_replace_must_survive_reopening",
    )
}

/// A monotonic clock and the pacer that goes with it.
pub fn clock(clock: &dyn Clock, pacer: &mut dyn Pacer) -> Result<(), Violation> {
    let mut last: Ticks = clock.now();
    for _ in 0..1000 {
        let now = clock.now();
        rule(now >= last, "clock: a_clock_must_never_go_back")?;
        last = now;
    }
    let pause = Duration::from_millis(5);
    let before = clock.now();
    pacer.pause(pause);
    rule(
        clock.now().saturating_since(before) >= pause,
        "clock: a_pause_must_move_the_clock_at_least_that_far",
    )
}

/// A wall clock on a host whose date is set. `None` is allowed: the rule is
/// that it must not guess.
pub fn wall_clock(wall: &dyn WallClock) -> Result<(), Violation> {
    // 2020-09-13. An unset board clock sits near 1970.
    rule(
        wall.unix_seconds().is_none_or(|t| t >= 1_600_000_000),
        "wall_clock: an_unset_clock_must_say_none",
    )
}

/// A working source of randomness. (This catches a stuck source, not a weak
/// one: no test from outside can do that.)
pub fn entropy(source: &mut dyn Entropy) -> Result<(), Violation> {
    let (mut a, mut b) = ([0u8; 32], [0u8; 32]);
    rule(
        source.fill(&mut a).is_ok() && source.fill(&mut b).is_ok(),
        "entropy: fill_must_succeed",
    )?;
    rule(a != [0; 32] && a != b, "entropy: fills_must_differ")?;
    rule(
        source.fill(&mut []).is_ok(),
        "entropy: an_empty_fill_succeeds",
    )
}

/// Hardware that is not changing while the suite runs, and that the program is
/// allowed to read: an adapter that only ever fails does not pass.
pub fn hardware_facts(facts: &mut dyn HardwareFacts) -> Result<(), Violation> {
    let device = facts.device();
    let usb = facts.usb();
    rule(
        device.is_ok(),
        "hardware_facts: device_facts_must_be_readable",
    )?;
    rule(usb.is_ok(), "hardware_facts: usb_facts_must_be_readable")?;
    rule(
        facts.device() == device,
        "hardware_facts: unchanged_hardware_gives_the_same_facts",
    )?;
    rule(
        facts.usb() == usb,
        "hardware_facts: unchanged_usb_gives_the_same_facts",
    )
}
