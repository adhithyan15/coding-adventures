//! The fault matrix of PRN32 section 9, port by port. Every case does three
//! things: **inject** the fault, check how a caller sees and **handles** it,
//! and check it **recovers**.

use std::time::Duration;

use host_ports::fake::*;
use host_ports::*;
use mono_clock::{MonoClock, SimClock};

fn props() -> LinkProperties {
    LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Full,
        delivery: device_link::Delivery::Acked,
        epoch: 1,
    }
}

fn soon(clock: &SimClock) -> Wait {
    Wait::after(clock, Duration::from_secs(1))
}

fn link() -> (SimClock, FakeLink) {
    let clock = SimClock::new();
    let link = FakeLink::new(clock.clone(), props(), Default::default());
    (clock, link)
}

/// Reads until nothing more is there, never more than `limit` bytes.
fn drain(link: &mut FakeLink, limit: usize) -> Vec<u8> {
    let mut all = Vec::new();
    let mut buf = [0u8; 64];
    while all.len() < limit {
        match link.read(&mut buf, Wait::NoWait) {
            Ok(0) | Err(_) => break,
            Ok(n) => all.extend_from_slice(&buf[..n]),
        }
    }
    all.truncate(limit);
    all
}

// ---- port 1: bytes -----------------------------------------------------------

#[test]
fn every_passing_link_error_surfaces_and_the_next_call_works() {
    use LinkError::*;
    for error in [
        Timeout,
        Busy,
        AccessDenied,
        Protocol,
        TooLarge,
        Unsupported,
        Os(5),
    ] {
        let (clock, mut link) = link();
        link.fail_next(error);
        let e = link.write(b"ab", soon(&clock)).unwrap_err();
        assert_eq!((e.error, e.progress), (error, Progress::Exact(0)));
        assert!(link.written().is_empty());
        link.fail_next(error);
        assert_eq!(link.read(&mut [0; 4], soon(&clock)), Err(error));
        link.write(b"ab", soon(&clock)).unwrap();
        assert_eq!(link.written(), b"ab", "{error:?}");
    }
}

/// DIO00 part B rule 1: after `Disconnected` (or a close) the link is dead,
/// whatever the script says next. Only a connector brings a new one.
#[test]
fn a_disconnected_or_closed_link_stays_dead() {
    for error in [LinkError::Disconnected, LinkError::Closed] {
        let (clock, mut link) = link();
        link.reply(b"waiting");
        link.fail_next(error);
        assert_eq!(link.write(b"ab", soon(&clock)).unwrap_err().error, error);
        for _ in 0..3 {
            assert_eq!(link.write(b"ab", soon(&clock)).unwrap_err().error, error);
            assert_eq!(link.read(&mut [0; 8], soon(&clock)), Err(error));
        }
        // A later forced error cannot revive it or change its answer.
        link.fail_next(LinkError::Busy);
        assert_eq!(link.read(&mut [0; 8], soon(&clock)), Err(error));
        link.reply(b"more");
        assert_eq!(link.read(&mut [0; 8], soon(&clock)), Err(error));
        assert!(link.written().is_empty());
        let mut connector = FakeConnector::new(clock.clone(), props());
        let mut fresh = connector.connect(soon(&clock)).unwrap();
        assert_eq!(fresh.write(b"ok", soon(&clock)), Ok(()), "recovered");
    }
}

#[test]
fn a_short_write_says_how_far_it_got_and_a_new_link_recovers() {
    let cases = [
        (LinkEffect::Partial { accept: 2 }, Progress::Exact(2)),
        (LinkEffect::Disconnect { after: 2 }, Progress::AtLeast(2)),
    ];
    for (effect, progress) in cases {
        let (clock, mut link) = link();
        link.inner_mut().faults_mut().queue(LinkOp::Write, effect);
        let e = link.write(b"label", soon(&clock)).unwrap_err();
        assert_eq!(e.progress, progress);
        assert_eq!(link.written(), b"la");
        // Handling: nothing is re-sent on this link. Recovery: a fresh one.
        let mut connector = FakeConnector::new(clock.clone(), props());
        let mut fresh = connector.connect(soon(&clock)).unwrap();
        fresh.write(b"label", soon(&clock)).unwrap();
        assert_eq!(fresh.written(), b"label");
    }
}

#[test]
fn unplugged_before_at_and_after_any_byte() {
    for after in 0..=5 {
        let (clock, mut link) = link();
        link.inner_mut()
            .faults_mut()
            .queue(LinkOp::Write, LinkEffect::Disconnect { after });
        let e = link.write(b"label", soon(&clock)).unwrap_err();
        assert_eq!(e.error, LinkError::Disconnected);
        assert_eq!(e.progress, Progress::AtLeast(after));
        let again = link.write(b"label", soon(&clock)).unwrap_err();
        assert_eq!(again.error, LinkError::Disconnected, "dead for good");
        assert_eq!(link.written().len(), after);
        let mut fresh = FakeConnector::new(clock.clone(), props())
            .connect(soon(&clock))
            .unwrap();
        assert_eq!(fresh.write(b"ok", soon(&clock)), Ok(()));
    }
}

#[test]
fn a_read_of_nothing_is_not_the_end() {
    let (clock, mut link) = link();
    link.reply(b"ready");
    link.inner_mut()
        .faults_mut()
        .queue(LinkOp::Read, LinkEffect::ZeroLength);
    assert_eq!(link.read(&mut [0; 16], soon(&clock)), Ok(0));
    assert_eq!(drain(&mut link, 16), b"ready");
}

/// What a caller does with a fixed-shape reply: take it only if exact.
fn ready(bytes: &[u8]) -> bool {
    bytes == b"ready"
}

/// What a spoiled reply should look like.
type Check = fn(&[u8]) -> bool;

#[test]
fn every_reply_fault_is_visible_and_the_next_reply_is_clean() {
    let cases: [(ReplyEffect, Check); 3] = [
        (ReplyEffect::Garbage, |got| got.len() == 5 && !ready(got)),
        (ReplyEffect::Truncated { keep: 2 }, |got| got == b"re"),
        (ReplyEffect::Duplicated, |got| got == b"readyready"),
    ];
    for (effect, expected) in cases {
        let (_, mut link) = link();
        link.next_reply(effect);
        link.reply(b"ready");
        let got = drain(&mut link, 64);
        assert!(expected(&got) && !ready(&got), "{effect:?}");
        link.reply(b"ready");
        assert!(ready(&drain(&mut link, 64)), "{effect:?}");
    }
}

#[test]
fn a_reordered_reply_arrives_after_the_one_said_later() {
    let (_, mut link) = link();
    link.next_reply(ReplyEffect::Reordered);
    link.reply(b"first");
    assert!(drain(&mut link, 64).is_empty());
    link.reply(b"second");
    assert_eq!(drain(&mut link, 64), b"secondfirst");
    link.reply(b"ready");
    assert!(ready(&drain(&mut link, 64)));
}

#[test]
fn a_late_reply_times_out_first_and_arrives_on_a_later_read() {
    let (clock, mut link) = link();
    link.next_reply(ReplyEffect::Late(Duration::from_secs(3)));
    link.reply(b"ready");
    let mut buf = [0; 16];
    assert_eq!(link.read(&mut buf, soon(&clock)), Err(LinkError::Timeout));
    clock.advance(Duration::from_secs(3));
    assert_eq!(drain(&mut link, 16), b"ready");
}

#[test]
fn an_endless_reply_is_bounded_by_the_reader_and_a_new_link_recovers() {
    let (clock, mut link) = link();
    link.next_reply(ReplyEffect::Endless);
    link.reply(b"ready");
    let got = drain(&mut link, 3 * ENDLESS_CHUNK);
    assert_eq!(got.len(), 3 * ENDLESS_CHUNK);
    link.close().unwrap();
    let mut fresh = FakeConnector::new(clock.clone(), props())
        .connect(soon(&clock))
        .unwrap();
    assert_eq!(drain(&mut fresh, 64), [1]);
}

#[test]
fn every_connect_error_surfaces_and_the_next_attempt_connects() {
    use ConnectError::*;
    for error in [Timeout, NotFound, Busy, AccessDenied, Unsupported, Os(2)] {
        let clock = SimClock::new();
        let mut connector = FakeConnector::new(clock.clone(), props());
        connector.inject(IdentityEffect::Fail(error));
        assert_eq!(connector.connect(soon(&clock)).err(), Some(error));
        assert!(connector.connect(soon(&clock)).is_ok());
    }
}

#[test]
fn a_re_enumerated_or_swapped_device_is_seen() {
    let clock = SimClock::new();
    let mut connector = FakeConnector::new(clock.clone(), props());
    let meet = |c: &mut FakeConnector| {
        let mut link = c.connect(soon(&clock)).unwrap();
        (link.properties().epoch, drain(&mut link, 1)[0])
    };
    let (first_epoch, mine) = meet(&mut connector);
    let (epoch, device) = meet(&mut connector);
    assert!(epoch > first_epoch, "a re-enumeration is a new epoch");
    assert_eq!(device, mine);
    connector.inject(IdentityEffect::Swapped(9));
    assert_ne!(meet(&mut connector).1, mine, "handled: not my printer");
    connector.inject(IdentityEffect::Swapped(mine));
    assert_eq!(meet(&mut connector).1, mine, "recovered");
}

// ---- port 2: HTTP ------------------------------------------------------------

fn request(max_response: usize) -> HttpRequest {
    HttpRequest {
        method: Method::Post,
        url: "https://host.test/api?t=hunter2".into(),
        headers: vec![("authorization".into(), "Bearer hunter2".into())],
        body: b"hunter2".to_vec(),
        max_response,
    }
}

fn server() -> (SimClock, FakeHttp) {
    let clock = SimClock::new();
    let http = FakeHttp::new(
        clock.clone(),
        Box::new(|_| HttpResponse {
            status: 200,
            retry_after_s: None,
            body: b"{\"ok\":true}".to_vec(),
        }),
    );
    (clock, http)
}

/// After any fault, the next request is answered properly.
fn recovers(clock: &SimClock, http: &mut FakeHttp) {
    let reply = http.send(&request(64), soon(clock)).unwrap();
    assert_eq!((reply.status, reply.body.len()), (200, 11));
}

#[test]
fn every_http_error_with_and_without_the_server_acting() {
    use HttpError::*;
    for error in [
        Offline,
        Dns,
        Refused,
        Tls,
        Timeout,
        TooLarge,
        Cancelled,
        Os(7),
    ] {
        for (effect, acted) in [
            (HttpEffect::Fail(error), 0),
            (HttpEffect::ReplyLost(error), 1),
        ] {
            let (clock, mut http) = server();
            http.inject(effect);
            assert_eq!(http.send(&request(64), soon(&clock)), Err(error));
            assert_eq!(http.received().len(), acted);
            recovers(&clock, &mut http);
        }
    }
}

#[test]
fn any_status_is_a_response() {
    for status in [204, 301, 401, 403, 404, 409, 429, 500, 503] {
        let (clock, mut http) = server();
        http.inject(HttpEffect::Status {
            status,
            retry_after_s: Some(3),
        });
        let reply = http.send(&request(64), soon(&clock)).unwrap();
        assert_eq!((reply.status, reply.retry_after_s), (status, Some(3)));
        recovers(&clock, &mut http);
    }
}

#[test]
fn truncated_oversized_and_non_json_bodies() {
    let cases: [(HttpEffect, Result<&[u8], HttpError>); 3] = [
        (HttpEffect::Truncate { keep: 4 }, Ok(b"{\"ok")),
        (HttpEffect::Oversized, Err(HttpError::TooLarge)),
        (HttpEffect::NotJson, Ok(b"<html>")),
    ];
    for (effect, want) in cases {
        let (clock, mut http) = server();
        http.inject(effect);
        let got = http.send(&request(64), soon(&clock)).map(|r| r.body);
        assert_eq!(got, want.map(<[u8]>::to_vec), "{effect:?}");
        recovers(&clock, &mut http);
    }
    let (clock, mut http) = server();
    let small = http.send(&request(3), soon(&clock));
    assert_eq!(small, Err(HttpError::TooLarge), "the caller's limit holds");
    recovers(&clock, &mut http);
}

#[test]
fn duplicate_delivery_and_slowness() {
    let (clock, mut http) = server();
    http.inject(HttpEffect::Duplicate);
    assert!(http.send(&request(64), soon(&clock)).is_ok());
    assert_eq!(http.received().len(), 2, "the server saw it twice");
    recovers(&clock, &mut http);

    http.inject(HttpEffect::Slow(Duration::from_millis(10)));
    assert!(http.send(&request(64), soon(&clock)).is_ok());
    http.inject(HttpEffect::Slow(Duration::from_secs(2)));
    let late = http.send(&request(64), soon(&clock));
    assert_eq!(late, Err(HttpError::Timeout));
    recovers(&clock, &mut http);
}

#[test]
fn nothing_secret_is_shown_by_debug() {
    let (clock, mut http) = server();
    let reply = http.send(&request(64), soon(&clock)).unwrap();
    let shown = format!(
        "{:?} {reply:?} {:?} {:?}",
        request(64),
        Secret::new("hunter2"),
        host_ports::effect::RandomBytes(vec![222])
    );
    assert!(!shown.contains("hunter2"), "{shown}");
    assert!(!shown.contains("ok") && !shown.contains("222"), "{shown}");
}

/// A device ID answer carries the serial number. Neither the facts nor the
/// effect types that carry them may print it.
#[test]
fn a_serial_number_is_not_shown_by_debug() {
    let usb = UsbFacts {
        vendor: 1,
        device_id: Some(DeviceIdBytes::new(*b"MFG:x;SN:ZZFAKE123;")),
        ..UsbFacts::default()
    };
    let result = host_ports::effect::PortResult::UsbFacts(Ok(vec![usb.clone()]));
    let input = host_ports::effect::PortInput::Done(
        effect_machine::Outbox::<(), ()>::new().effect(()),
        result.clone(),
    );
    let shown = format!("{usb:?} {usb:#?} {result:?} {input:?}");
    // As text, and as the list of numbers a derived `Debug` would print.
    assert!(!shown.contains("ZZFAKE123"), "{shown}");
    assert!(!shown.contains("90, 90, 70"), "{shown}");
    assert!(shown.contains("DeviceIdBytes(***)"));
    // The driver that needs the bytes can still read them.
    let id = usb.device_id.unwrap();
    assert_eq!(id.expose_with_serial(), b"MFG:x;SN:ZZFAKE123;");
}

#[test]
fn a_password_in_a_url_is_not_shown_by_debug() {
    let mut r = request(1);
    for (url, shown) in [
        ("https://u:hunter2@host.test/a", "https://host.test/a"),
        ("https://hunter2@host.test", "https://host.test"),
        ("https://a@hunter2@host.test/b@c", "https://host.test/b@c"),
        ("u:hunter2@host.test/a", "host.test/a"),
        ("https://host.test/a?x=1#y", "https://host.test/a"),
    ] {
        r.url = url.into();
        let debug = format!("{r:?}");
        assert!(debug.contains(&format!("url: {shown:?}")), "{debug}");
    }
}

// ---- port 3: secrets ---------------------------------------------------------

#[test]
fn every_secret_error_on_every_operation() {
    use SecretError::*;
    for error in [Locked, Denied, Corrupt, Full, Os(3)] {
        for op in [SecretOp::Load, SecretOp::Save, SecretOp::Delete] {
            let mut store = FakeSecrets::new();
            let old = Secret::new("old");
            store.save(Slot::PairedServer, &old).unwrap();
            store.inject(op, SecretEffect::Fail(error));
            let got = match op {
                SecretOp::Load => store.load(Slot::PairedServer).map(|_| ()),
                SecretOp::Save => store.save(Slot::PairedServer, &Secret::new("new")),
                SecretOp::Delete => store.delete(Slot::PairedServer),
            };
            assert_eq!(got, Err(error));
            assert_eq!(store.load(Slot::PairedServer), Ok(Some(old)), "unchanged");
        }
    }
}

#[test]
fn a_reinstall_forgets_and_pairing_again_recovers() {
    let mut store = FakeSecrets::new();
    let token = Secret::new("t");
    store.save(Slot::PairedServer, &token).unwrap();
    store.inject(SecretOp::Load, SecretEffect::Lost);
    assert_eq!(store.load(Slot::PairedServer), Ok(None));
    store.save(Slot::PairedServer, &token).unwrap();
    assert_eq!(store.load(Slot::PairedServer), Ok(Some(token)));
}

#[test]
fn a_save_acknowledged_but_not_kept_is_caught_by_reading_back() {
    let mut store = FakeSecrets::new();
    let token = Secret::new("t");
    store.inject(SecretOp::Save, SecretEffect::NotKept);
    assert_eq!(store.save(Slot::DeviceKey, &token), Ok(()));
    assert_eq!(store.load(Slot::DeviceKey), Ok(None), "read back and see");
    store.save(Slot::DeviceKey, &token).unwrap();
    assert_eq!(store.load(Slot::DeviceKey), Ok(Some(token)));
}

// ---- port 4: journal ---------------------------------------------------------

/// A tiny reader of the kind the engine will be: a version line, then whole
/// lines. It keeps complete lines and cuts a torn tail.
#[derive(Debug, PartialEq)]
enum Replay {
    Records(Vec<String>),
    Newer,
}

fn replay(store: &mut FakeJournal) -> Result<Replay, JournalError> {
    let bytes = store.load()?;
    let whole = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    let mut lines = std::str::from_utf8(&bytes[..whole]).unwrap().lines();
    if lines.next().is_some_and(|v| v != "v1") {
        return Ok(Replay::Newer);
    }
    let records = lines.map(String::from).collect();
    store.truncate(whole)?;
    Ok(Replay::Records(records))
}

fn records(names: &[&str]) -> Replay {
    Replay::Records(names.iter().map(|s| s.to_string()).collect())
}

#[test]
fn every_journal_error_on_every_operation() {
    use JournalError::*;
    for error in [Full, Denied, Corrupt, Os(28)] {
        for op in [
            JournalOp::Load,
            JournalOp::Append,
            JournalOp::Replace,
            JournalOp::Truncate,
        ] {
            let mut log = FakeJournal::holding(b"v1\na\n".to_vec());
            log.inject(op, JournalEffect::Fail(error));
            let got = match op {
                JournalOp::Load => log.load().map(|_| ()),
                JournalOp::Append => log.append(b"b\n"),
                JournalOp::Replace => log.replace(b"v1\n"),
                JournalOp::Truncate => log.truncate(0),
            };
            assert_eq!(got, Err(error));
            assert_eq!(log.durable(), b"v1\na\n", "handled: nothing changed");
            assert_eq!(replay(&mut log), Ok(records(&["a"])));
        }
    }
}

#[test]
fn a_torn_tail_is_cut_and_the_log_goes_on() {
    for keep in 0..3 {
        let mut log = FakeJournal::holding(b"v1\na\n".to_vec());
        log.inject(JournalOp::Append, JournalEffect::Torn { keep });
        assert!(log.append(b"bb\n").is_err());
        assert!(log.load().is_err(), "dead until restarted");
        log.reboot();
        assert_eq!(replay(&mut log), Ok(records(&["a"])), "keep {keep}");
        log.append(b"c\n").unwrap();
        assert_eq!(replay(&mut log), Ok(records(&["a", "c"])));
    }
}

#[test]
fn a_crash_between_any_two_records() {
    let all = ["a", "b", "c"];
    for cut in 0..all.len() {
        for (effect, kept) in [
            (JournalEffect::Crash, cut),
            (JournalEffect::DoneThenCrash, cut + 1),
        ] {
            let mut log = FakeJournal::holding(b"v1\n".to_vec());
            log.inject_after(JournalOp::Append, cut as u32, effect);
            let acked = all
                .iter()
                .take_while(|r| log.append(format!("{r}\n").as_bytes()).is_ok())
                .count();
            assert_eq!(acked, cut);
            log.reboot();
            assert_eq!(replay(&mut log), Ok(records(&all[..kept])));
            log.append(b"z\n").unwrap();
        }
    }
}

#[test]
fn a_replace_that_fails_half_way_leaves_old_or_new() {
    for (effect, want) in [
        (JournalEffect::Torn { keep: 2 }, "old"),
        (JournalEffect::DoneThenCrash, "new"),
    ] {
        let mut log = FakeJournal::holding(b"v1\nold\n".to_vec());
        log.inject(JournalOp::Replace, effect);
        assert!(log.replace(b"v1\nnew\n").is_err());
        log.reboot();
        assert_eq!(replay(&mut log), Ok(records(&[want])));
        log.replace(b"v1\nnext\n").unwrap();
        assert_eq!(replay(&mut log), Ok(records(&["next"])));
    }
}

#[test]
fn a_log_from_a_newer_version_is_left_alone() {
    let mut log = FakeJournal::holding(b"v1\na\n".to_vec());
    log.inject(
        JournalOp::Load,
        JournalEffect::Rewritten(b"v9\nx\n".to_vec()),
    );
    assert_eq!(replay(&mut log), Ok(Replay::Newer));
    assert_eq!(log.durable(), b"v9\nx\n", "handled: not overwritten");
    log.inject(
        JournalOp::Load,
        JournalEffect::Rewritten(b"v1\nx\n".to_vec()),
    );
    assert_eq!(replay(&mut log), Ok(records(&["x"])), "after an upgrade");
}

// ---- port 5: time and randomness ---------------------------------------------

#[test]
fn a_stalled_clock_stands_still_and_resumes() {
    let mut clock = FakeClock::new(SimClock::new());
    clock.stall();
    clock.pause(Duration::from_secs(1));
    assert_eq!(clock.now(), Ticks(0), "handled by a bounded caller");
    clock.resume();
    clock.pause(Duration::from_secs(1));
    assert_eq!(clock.now(), Ticks(1_000_000));
}

#[test]
fn a_wall_clock_unset_wrong_and_stepping_back() {
    let wall = FakeWallClock::new(1_000);
    assert_eq!(wall.unix_seconds(), Some(1_000));
    for (effect, want) in [
        (WallEffect::Unset, None),
        (WallEffect::Wrong(5), Some(5)),
        (WallEffect::Right, Some(1_000)),
        (WallEffect::StepBack(100), Some(900)),
    ] {
        wall.inject(effect);
        assert_eq!(wall.unix_seconds(), want, "{effect:?}");
        assert_eq!(wall.unix_seconds(), want, "it stays wrong");
    }
    wall.inject(WallEffect::Right);
    assert_eq!(wall.unix_seconds(), Some(1_000));
}

#[test]
fn entropy_unavailable_then_back() {
    for error in [EntropyError::Unavailable, EntropyError::Os(11)] {
        let mut entropy = FakeEntropy::new();
        entropy.inject(EntropyEffect::Fail(error));
        let mut buf = [0; 8];
        assert_eq!(entropy.fill(&mut buf), Err(error));
        assert_eq!(buf, [0; 8], "no weaker fallback");
        assert_eq!(entropy.fill(&mut buf), Ok(()));
        assert_ne!(buf, [0; 8]);
    }
}

// ---- port 6: hardware facts --------------------------------------------------

#[test]
fn every_facts_error_including_permission_and_bad_descriptors() {
    use FactsError::*;
    for error in [PermissionNeeded, Unavailable, Malformed, Os(13)] {
        for op in [FactsOp::Device, FactsOp::Usb] {
            let mut facts = FakeFacts::new(DeviceFacts::default(), vec![UsbFacts::default()]);
            facts.inject(op, FactsEffect::Fail(error));
            let got = match op {
                FactsOp::Device => facts.device().map(|_| ()),
                FactsOp::Usb => facts.usb().map(|_| ()),
            };
            assert_eq!(got, Err(error));
            assert_eq!(facts.device(), Ok(DeviceFacts::default()));
            assert_eq!(facts.usb().unwrap().len(), 1);
        }
    }
}

#[test]
fn a_device_vanishing_between_two_reads() {
    let mut facts = FakeFacts::new(DeviceFacts::default(), vec![UsbFacts::default()]);
    assert_eq!(facts.usb().unwrap().len(), 1);
    facts.inject(FactsOp::Usb, FactsEffect::Vanish);
    assert_eq!(facts.usb(), Ok(Vec::new()), "handled: none, not stale");
    facts.usb.push(UsbFacts::default());
    assert_eq!(facts.usb().unwrap().len(), 1, "plugged back in");
}

// ---- the fakes' own limits ----------------------------------------------------

fn echo_request() -> HttpRequest {
    HttpRequest {
        method: Method::Post,
        url: "https://x.test/echo".into(),
        headers: Vec::new(),
        body: Vec::new(),
        max_response: 8,
    }
}

/// The fake server remembers a bounded number of requests.
#[test]
fn the_fake_server_remembers_a_bounded_number_of_requests() {
    let clock = SimClock::new();
    let mut http = FakeHttp::new(
        clock.clone(),
        Box::new(host_ports::conformance::fake_server),
    );
    for _ in 0..4097 {
        let wait = Wait::after(&clock, Duration::from_secs(1));
        http.send(&echo_request(), wait).unwrap();
    }
    assert_eq!(http.received().len(), 4096);
    // A slow reply to a caller that would not wait at all is a timeout.
    http.inject(HttpEffect::Slow(Duration::ZERO));
    assert_eq!(
        http.send(&echo_request(), Wait::NoWait),
        Err(HttpError::Timeout)
    );
}

/// A full journal says so and keeps what it had.
#[test]
fn a_journal_at_capacity_refuses_and_keeps_its_log() {
    let mut log = FakeJournal::new();
    log.append(b"kept").unwrap();
    let huge = vec![0; 32 * 1024 * 1024 + 1];
    assert_eq!(log.append(&huge), Err(JournalError::Full));
    assert_eq!(log.replace(&huge), Err(JournalError::Full));
    assert_eq!(log.durable(), b"kept");
    assert_eq!(log.append(b"!"), Ok(()));
}

/// A link holds a bounded number of late replies; the rest are dropped.
#[test]
fn late_replies_are_bounded() {
    let clock = SimClock::new();
    let properties = LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Full,
        delivery: device_link::Delivery::Acked,
        epoch: 1,
    };
    let mut link = FakeLink::new(clock.clone(), properties, Default::default());
    for _ in 0..1100 {
        link.next_reply(ReplyEffect::Late(Duration::from_secs(1)));
        link.reply(b"x");
    }
    clock.advance(Duration::from_secs(2));
    let mut got = 0;
    let mut buf = [0; 4096];
    while let Ok(n @ 1..) = link.read(&mut buf, Wait::NoWait) {
        got += n;
    }
    assert_eq!(got, 1024);
}
