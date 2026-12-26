//! Inputs chosen to break things: absurd sizes, limits and times, and URLs
//! built to slip a password past `Debug`.

use std::time::Duration;

use coding_adventures_test_bootstrap::counting_alloc::measure;
use device_link::fake::MemoryConnector;
use host_ports::effect::{
    PortCall, PortRequest, PortResult, Ports, RandomBytes, MAX_RANDOM, MAX_READ,
};
use host_ports::fake::*;
use host_ports::*;
use mono_clock::{SimClock, Ticks};

coding_adventures_test_bootstrap::install_counting_allocator!();

fn props() -> LinkProperties {
    LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Full,
        delivery: device_link::Delivery::Acked,
        epoch: 0,
    }
}

/// The driver sizes its buffers itself, so a machine cannot make it allocate
/// without bound.
#[test]
fn absurd_read_and_random_sizes_are_bounded() {
    let clock = SimClock::new();
    let c = clock.clone();
    let mut connector = MemoryConnector::new(clock.clone(), Default::default(), move |_| {
        let mut link = MemoryLink::new(c.clone(), props(), Default::default());
        link.push_incoming(b"abc");
        link
    });
    let (mut secrets, mut journal) = (FakeSecrets::new(), FakeJournal::new());
    let mut http = FakeHttp::new(clock.clone(), Box::new(conformance::fake_server));
    let wall = FakeWallClock::new(0);
    let (mut entropy, mut facts) = (FakeEntropy::new(), FakeFacts::default());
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
    let mut perform = |call| {
        ports.perform(PortRequest {
            call,
            deadline: Ticks(u64::MAX),
        })
    };
    assert!(matches!(
        perform(PortCall::Connect),
        PortResult::Connected(Ok(_))
    ));
    let (read, stats) = measure(|| perform(PortCall::Read { max: usize::MAX }));
    assert_eq!(read, PortResult::Read(Ok(b"abc".to_vec())));
    assert!(stats.expect("counting").bytes_allocated <= 2 * MAX_READ as u64);
    let (random, stats) = measure(|| perform(PortCall::Random { len: usize::MAX }));
    assert_eq!(random, PortResult::Random(Err(EntropyError::Unavailable)));
    assert_eq!(stats.expect("counting").allocations, 0);
    assert!(matches!(
        perform(PortCall::Random { len: MAX_RANDOM }),
        PortResult::Random(Ok(bytes)) if bytes.0.len() == MAX_RANDOM
    ));
    assert_eq!(
        perform(PortCall::JournalTruncate { len: usize::MAX }),
        PortResult::JournalTruncated(Ok(()))
    );
}

#[test]
fn urls_made_to_leak_or_crash_debug() {
    let mut r = HttpRequest {
        method: Method::Get,
        url: String::new(),
        headers: Vec::new(),
        body: Vec::new(),
        max_response: 0,
    };
    for url in [
        "",
        "@",
        "//",
        "//@",
        "https://",
        "https://@@@/",
        "hunter2@",
        "https://é:hunter2@hôte/é?hunter2",
        "#hunter2",
        "?hunter2",
    ] {
        r.url = url.into();
        assert!(!format!("{r:?}").contains("hunter2"), "{url}");
    }
    r.url = format!("https://{}@h/", "a@".repeat(100_000));
    assert!(format!("{r:?}").contains("url: \"https://h\""));
}

#[test]
fn extreme_times_and_lengths_in_the_link() {
    let clock = SimClock::new();
    let mut link = FakeLink::new(clock.clone(), props(), Default::default());
    link.next_reply(ReplyEffect::Late(Duration::MAX));
    link.reply(b"never");
    link.next_reply(ReplyEffect::Truncated { keep: usize::MAX });
    link.reply(b"all");
    let mut buf = [0; 16];
    assert_eq!(link.read(&mut buf, Wait::NoWait), Ok(3));
    assert_eq!(link.read(&mut buf, Wait::NoWait), Ok(0));
    // An empty endless reply must not spin for ever.
    link.next_reply(ReplyEffect::Endless);
    link.reply(b"");
    assert_eq!(link.read(&mut buf, Wait::NoWait), Ok(0));
}

/// Facts from a hostile device: empty, huge and non-text fields travel intact
/// and print without their contents.
#[test]
fn hostile_usb_facts() {
    for bytes in [Vec::new(), vec![0xff; 1 << 20], b"SN:;;;:::".to_vec()] {
        let id = DeviceIdBytes::new(bytes.clone());
        assert_eq!(
            id.expose_with_serial(),
            &bytes[..bytes.len().min(MAX_DEVICE_ID_ANSWER)]
        );
        assert_eq!(format!("{id:?}"), "DeviceIdBytes(***)");
        let usb = UsbFacts {
            interfaces: vec![Interface::default(); 10_000],
            device_id: Some(id),
            ..UsbFacts::default()
        };
        let mut facts = FakeFacts::new(DeviceFacts::default(), vec![usb.clone()]);
        assert_eq!(facts.usb(), Ok(vec![usb]));
    }
}

/// Every call and result prints its name, and none prints the bytes it moved.
#[test]
fn every_call_and_result_prints_its_name_and_no_bytes() {
    let secret = || Secret::new("tok-7777");
    let bytes = || b"raw-7777".to_vec();
    let slot = Slot::LanClient;
    let request = HttpRequest {
        method: Method::Get,
        url: "https://x.test/p".into(),
        headers: vec![("a".into(), "raw-7777".into())],
        body: bytes(),
        max_response: 1,
    };
    let calls = [
        (PortCall::Connect, "Connect"),
        (PortCall::Write { bytes: bytes() }, "Write(8 bytes)"),
        (PortCall::Read { max: 3 }, "Read(3)"),
        (PortCall::CloseLink, "CloseLink"),
        (PortCall::Http { request }, "Http("),
        (PortCall::SecretLoad { slot }, "SecretLoad("),
        (
            PortCall::SecretSave {
                slot,
                value: secret(),
            },
            "SecretSave(",
        ),
        (PortCall::SecretDelete { slot }, "SecretDelete("),
        (PortCall::JournalLoad, "JournalLoad"),
        (
            PortCall::JournalAppend { bytes: bytes() },
            "JournalAppend(8",
        ),
        (
            PortCall::JournalReplace { bytes: bytes() },
            "JournalReplace(8",
        ),
        (PortCall::JournalTruncate { len: 2 }, "JournalTruncate(2)"),
        (PortCall::WallTime, "WallTime"),
        (PortCall::Random { len: 4 }, "Random(4)"),
        (PortCall::DeviceFacts, "DeviceFacts"),
        (PortCall::UsbFacts, "UsbFacts"),
    ];
    for (call, starts) in calls {
        let shown = format!("{call:?}");
        assert!(shown.starts_with(starts), "{shown}");
        assert!(
            !shown.contains("7777") && !shown.contains("114, 97"),
            "{shown}"
        );
    }
    let reply = HttpResponse {
        status: 200,
        retry_after_s: None,
        body: bytes(),
    };
    use PortResult as R;
    let results = [
        (R::Connected(Err(ConnectError::Busy)), "Connected("),
        (R::Wrote(Ok(())), "Wrote("),
        (R::Read(Ok(bytes())), "Read(8 bytes)"),
        (R::Read(Err(LinkError::Busy)), "Read(Err"),
        (R::LinkClosed(Ok(())), "LinkClosed("),
        (R::Http(Ok(reply)), "Http("),
        (R::SecretLoaded(Ok(Some(secret()))), "SecretLoaded("),
        (R::SecretSaved(Ok(())), "SecretSaved("),
        (R::SecretDeleted(Ok(())), "SecretDeleted("),
        (R::JournalLoaded(Ok(bytes())), "JournalLoaded(8 bytes)"),
        (
            R::JournalLoaded(Err(JournalError::Full)),
            "JournalLoaded(Err",
        ),
        (R::JournalAppended(Ok(())), "JournalAppended("),
        (R::JournalReplaced(Ok(())), "JournalReplaced("),
        (R::JournalTruncated(Ok(())), "JournalTruncated("),
        (R::WallTime(None), "WallTime("),
        (R::Random(Ok(RandomBytes(bytes()))), "Random("),
        (R::DeviceFacts(Err(FactsError::Unavailable)), "DeviceFacts("),
        (R::UsbFacts(Ok(Vec::new())), "UsbFacts("),
    ];
    for (result, starts) in results {
        let shown = format!("{result:?}");
        assert!(shown.starts_with(starts), "{shown}");
        assert!(
            !shown.contains("7777") && !shown.contains("114, 97"),
            "{shown}"
        );
    }
}

/// HP-P9's known cases: every way a review found to get the serial into a shown
/// name.
#[test]
fn a_shown_name_withholds_the_serial_however_the_id_spells_it() {
    const SERIAL: &str = "ZQXJ48213977";
    let shown = |id: &[u8], name: &str| {
        let usb = UsbFacts {
            device_id: (!id.is_empty()).then(|| DeviceIdBytes::new(id)),
            manufacturer: Some(BoundedText::cut(name)),
            name: Some(BoundedText::cut(name)),
            ..UsbFacts::default()
        };
        assert_eq!(usb.shown_name(), usb.shown_manufacturer());
        usb.shown_name().map(String::from)
    };
    let utf16 = |little: bool| -> Vec<u8> {
        format!("SN:{SERIAL};")
            .encode_utf16()
            .flat_map(|u| match little {
                true => u.to_le_bytes(),
                false => u.to_be_bytes(),
            })
            .collect()
    };
    let plain = format!("SN:{SERIAL};").into_bytes();
    let framed = |length: u16| [&length.to_be_bytes()[..], &plain].concat();
    let box_serial = format!("Box {SERIAL}");
    let cases: [(&[u8], &str); 17] = [
        (&plain, &box_serial),
        (b"", "Box SN ZQXJ48213977"),
        (&plain, "Box 3977"),
        ("ＳＮ:ZQXJ48213977;".as_bytes(), &box_serial),
        ("SN:ＺＱＸＪ４８２１３９７７;".as_bytes(), &box_serial),
        (&plain, "Box ＺＱＸＪ４８２１３９７７"),
        (b"SNO:ZQXJKWVM;", "Box ZQXJKWVM"),
        (&utf16(true), &box_serial),
        (&utf16(false), &box_serial),
        // Two length bytes: exact, both letters, and one letter.
        (&framed(18), "Box ZQXJ"),
        (&framed(0x4142), "Box ZQXJ"),
        (&framed(0x0041), "Box ZQXJ"),
        (&framed(0x4142), "Box 3977"),
        // Cut to fewer than four characters of the serial.
        (b"SN:ZQ", "Box ZQ"),
        (b"\x00\x28MDL:Box;SN:ZQ", "Box ZQ"),
        (b"MDL:Box;SN:", "Box"),
        (b"", "a\u{206a}\u{34f}\u{3164}ZQXJ48213977"),
    ];
    for (id, name) in cases {
        assert_eq!(shown(id, name), None, "{id:?} {name}");
    }
    // Alone: given as both names, its digits would add up across the two.
    let usb = UsbFacts {
        device_id: Some(DeviceIdBytes::new(plain.clone())),
        name: Some(BoundedText::cut("Box LP-800")),
        ..UsbFacts::default()
    };
    assert_eq!(usb.shown_name(), Some("Box LP-800"));
}

/// HP-P8's known cases: nothing after the authority, and nothing at all of a
/// URL that is not plainly `scheme://host`.
#[test]
fn a_url_that_could_hide_a_secret_is_not_shown() {
    for url in [
        "u:SECRET@h.test//x",
        "u:SECRET@h.test",
        "https:/u:SECRET@h.test//x",
        "https://u:SE/CRET@h.test/",
        "https://u:SE?CRET@h.test/",
        "https://u:SE#CRET@h.test/",
        "https://h.test/token/SECRET",
        "//u:SECRET@h.test",
        "https://h.test:SECRET/",
        "https://SECRET h.test/",
        "u:SECRET@h.test/x://h.test",
        "https://[SECRET/",
        "https://[::1]SECRET/",
    ] {
        let request = HttpRequest {
            method: Method::Get,
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
            max_response: 0,
        };
        let shown = format!("{request:?}");
        for part in ["SECRET", "CRET", "SE\"", "token"] {
            assert!(!shown.contains(part), "{url}: {shown}");
        }
    }
    for (url, want) in [
        ("https://u:pw@h.test/p?q", "\"https://h.test\""),
        ("http://h.test:8080/p", "\"http://h.test:8080\""),
        ("https://[::1]:443#f", "\"https://[::1]:443\""),
    ] {
        let request = HttpRequest {
            method: Method::Get,
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
            max_response: 0,
        };
        assert!(format!("{request:?}").contains(want), "{url}: {request:?}");
    }
}
