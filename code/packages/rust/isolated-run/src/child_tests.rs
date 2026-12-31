use super::*;
use crate::record::{scan, Scan, MAX_PANIC_MESSAGE};

fn ok(input: &str) -> Result<String, String> {
    Ok(format!("got {input}"))
}
fn err(_: &str) -> Result<String, String> {
    Err("typed".into())
}
fn boom(_: &str) -> Result<String, String> {
    panic!("boom")
}
fn boom_formatted(input: &str) -> Result<String, String> {
    panic!("boom {input}")
}
fn boom_other(_: &str) -> Result<String, String> {
    std::panic::panic_any(7_u8)
}

const CASES: &[Case] = &[
    Case::new("ok", ok),
    Case::new("err", err),
    Case::new("boom", boom),
    Case::new("boom-formatted", boom_formatted),
    Case::new("boom-other", boom_other),
    Case::new("twice", ok),
    Case::new("twice", ok),
];

fn request(case: &str, stack_bytes: usize) -> Request {
    Request {
        nonce: "n1".into(),
        stack_bytes,
        watchdog_ms: 5,
        depth: 1,
        runner: 77,
        case: case.into(),
        input: "π".into(),
        args: "a\0b".into(),
    }
}

fn served(case: &str, stack_bytes: usize) -> Scan {
    let mut out = Vec::new();
    serve(&request(case, stack_bytes), CASES, &mut out).unwrap();
    scan("n1", &out)
}

#[test]
fn each_way_a_case_can_end_is_recorded() {
    let record = |k, p: &str| Scan::Record(k, p.into());
    assert_eq!(served("ok", 1 << 20), record(Kind::Ok, "got π"));
    assert_eq!(served("err", 1 << 20), record(Kind::Err, "typed"));
    assert_eq!(served("boom", 1 << 20), record(Kind::Panic, "boom"));
    assert_eq!(
        served("boom-formatted", 1 << 20),
        record(Kind::Panic, "boom π")
    );
    assert_eq!(
        served("boom-other", 1 << 20),
        record(Kind::Panic, "panic payload was not a string")
    );
}

#[test]
fn a_misspelt_or_doubled_name_is_a_launch_failure() {
    for (case, want) in [("okk", "no case named"), ("twice", "more than one")] {
        let Scan::Record(Kind::Launch, reason) = served(case, 1 << 20) else {
            panic!("{case} was not refused");
        };
        assert!(reason.contains(want), "{reason}");
        assert!(reason.len() <= MAX_PANIC_MESSAGE);
    }
}

#[test]
fn a_nested_run_is_refused_by_the_child_too() {
    let nested = Request {
        depth: MAX_DEPTH + 1,
        ..request("ok", 1 << 20)
    };
    let mut out = Vec::new();
    serve(&nested, CASES, &mut out).unwrap();
    assert!(matches!(scan("n1", &out), Scan::Record(Kind::Launch, _)));
}

#[test]
fn a_thread_that_cannot_start_is_a_launch_failure() {
    // No address space holds a stack this large, so spawn returns an error.
    let Scan::Record(Kind::Launch, reason) = served("ok", usize::MAX / 4) else {
        panic!("an impossible stack was accepted");
    };
    assert!(reason.contains("thread"), "{reason}");
}

#[test]
fn a_record_that_cannot_be_written_is_an_error() {
    struct Closed;
    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    assert!(serve(&request("ok", 1 << 20), CASES, &mut Closed).is_err());
}

#[test]
fn requests_round_trip_and_damage_is_refused() {
    let good = request("ok", 4096);
    assert_eq!(Request::parse(&good.encode()), Some(good.clone()));
    let text = good.encode();
    for bad in [
        String::new(),
        text.replacen('1', "2", 1),
        text.replacen("n1", "", 1),
        text.replacen("n1", "n-1", 1),
        text.replacen("4096", "x", 1),
        text.replacen(" 5 ", " -5 ", 1),
        text.replacen(" 77 ", " x ", 1),
        text.replacen("6f6b", "6f6", 1),
        format!("{text} extra"),
    ] {
        assert_eq!(Request::parse(&bad), None, "{bad:?}");
    }
}
