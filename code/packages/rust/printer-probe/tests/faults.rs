//! Every fault the fake printer can inject: inject it, check what the probe
//! says, then check that the next probe recovers.

use brother_ql_raster::{encode_status, idle_status, ErrorSet, USB_PRODUCT_PRINTER, USB_VENDOR};
use printer_probe::testing::{Answer, Asked, FakeStatusPort};
use printer_probe::*;

fn printer() -> UsbFacts {
    UsbFacts {
        vendor: USB_VENDOR,
        product: USB_PRODUCT_PRINTER,
        interfaces: vec![Interface {
            class: CLASS_PRINTER,
            subclass: 1,
            protocol: 2,
        }],
        ..UsbFacts::default()
    }
}

fn ready() -> Answer {
    Answer::Reply(encode_status(&idle_status(62)).to_vec())
}

fn problem(report: &Report) -> Option<Problem> {
    match &report.kind {
        Kind::NeedsAttention { problems, .. } => problems.first().copied(),
        _ => None,
    }
}

/// Injects `fault`, expects `want`, then expects a clean answer.
fn inject(fault: Answer, want: Problem) {
    let mut port = FakeStatusPort::answering([fault.clone(), ready()]);
    let bad = probe_asking(&[printer()], &mut port);
    assert_eq!(problem(&bad), Some(want), "{fault:?}");
    assert!(!bad.can_print, "{fault:?}");
    // One request: a failure is not retried.
    assert_eq!(port.asked.len(), 1);
    let good = probe_asking(&[printer()], &mut port);
    assert!(matches!(good.kind, Kind::Supported { ready: true, .. }));
    assert_eq!(port.asked.len(), 2);
}

#[test]
fn every_way_a_request_fails() {
    for error in [
        QueryError::Timeout,
        QueryError::Disconnected,
        QueryError::Busy,
        QueryError::Denied,
        QueryError::Os(-7),
    ] {
        inject(Answer::Fail(error), Problem::NoReply);
    }
}

#[test]
fn every_way_a_reply_is_wrong() {
    let whole = encode_status(&idle_status(62)).to_vec();
    // Cut at every length, doubled, and junk.
    for cut in 0..whole.len() {
        inject(Answer::Reply(whole[..cut].to_vec()), Problem::NoReply);
    }
    for reply in [
        [whole.clone(), whole.clone()].concat(),
        vec![0; 32],
        vec![0xFF; 4096],
    ] {
        inject(Answer::Reply(reply), Problem::NoReply);
    }
    let mut open = idle_status(62);
    open.errors = ErrorSet(1 << 12);
    inject(
        Answer::Reply(encode_status(&open).to_vec()),
        Problem::CoverOpen,
    );
}

#[test]
fn a_silent_printer_times_out() {
    let mut port = FakeStatusPort::default();
    let report = probe_asking(&[printer()], &mut port);
    assert_eq!(problem(&report), Some(Problem::NoReply));
}

#[test]
fn the_one_request_is_the_status_request() {
    let mut port = FakeStatusPort::answering([ready()]);
    let report = probe_asking(&[printer()], &mut port);
    assert!(report.can_print);
    assert_eq!(
        port.asked,
        [Asked {
            device: 0,
            written: vec![0x1B, 0x69, 0x53],
        }]
    );
}

#[test]
fn nothing_is_asked_of_anything_else() {
    let not_ours = UsbFacts {
        vendor: 1,
        ..printer()
    };
    let disk = UsbFacts {
        product: 0x209E,
        interfaces: vec![Interface {
            class: CLASS_MASS_STORAGE,
            subclass: 6,
            protocol: 0x50,
        }],
        ..printer()
    };
    let by_name_only = UsbFacts {
        product: 0x209C,
        ..printer()
    };
    let no_face = UsbFacts {
        interfaces: Vec::new(),
        ..printer()
    };
    let answered = UsbFacts {
        status: Some(StatusBytes::new(encode_status(&idle_status(62)).to_vec())),
        ..printer()
    };
    for devices in [
        vec![],
        vec![not_ours, disk, by_name_only, no_face],
        vec![printer(), printer()],
        vec![answered],
    ] {
        let mut port = FakeStatusPort::answering([ready()]);
        let report = probe_asking(&devices, &mut port);
        assert!(port.asked.is_empty(), "{devices:?}");
        assert_eq!(report, probe(&devices));
    }
}

#[test]
fn the_printer_is_asked_among_other_devices() {
    let keyboard = UsbFacts {
        vendor: 1,
        ..UsbFacts::default()
    };
    let mut port = FakeStatusPort::answering([ready()]);
    let report = probe_asking(&[keyboard, printer()], &mut port);
    assert_eq!(report.device, Some(1));
    assert_eq!(port.asked[0].device, 1);
}

fn cover_open() -> Vec<u8> {
    let mut status = idle_status(62);
    status.errors = ErrorSet(1 << 12);
    encode_status(&status).to_vec()
}

fn clean() -> Vec<u8> {
    encode_status(&idle_status(62)).to_vec()
}

#[test]
fn a_stale_reply_is_drained_before_the_request() {
    let mut port = FakeStatusPort::answering([Answer::Reply(cover_open())]);
    port.stale.push_back(clean());
    let report = probe_asking(&[printer()], &mut port);
    assert_eq!(problem(&report), Some(Problem::CoverOpen));
    assert!(port.stale.is_empty());
    assert_eq!(port.asked.len(), 1);
}

/// Injects a drain fault: nothing is written, and the next probe recovers.
fn drain_fault(mut port: FakeStatusPort) {
    let report = probe_asking(&[printer()], &mut port);
    assert_eq!(problem(&report), Some(Problem::NoReply));
    assert!(port.asked.is_empty());
    port.chatter = None;
    port.stale.clear();
    port.script.push_back(ready());
    assert!(probe_asking(&[printer()], &mut port).can_print);
}

#[test]
fn input_that_never_goes_quiet_is_refused() {
    drain_fault(FakeStatusPort {
        chatter: Some(clean()),
        ..FakeStatusPort::default()
    });
    // More waiting than the limit.
    drain_fault(FakeStatusPort {
        stale: std::iter::repeat_with(clean)
            .take(DRAIN_LIMIT.max_bytes / 32 + 1)
            .collect(),
        ..FakeStatusPort::default()
    });
}

#[test]
fn a_drain_that_fails_is_refused() {
    drain_fault(FakeStatusPort {
        drain_error: Some(QueryError::Disconnected),
        ..FakeStatusPort::default()
    });
}

/// A port that says it is quiet but threw away more than it was allowed.
struct Overran(usize);

impl StatusPort for Overran {
    fn drain(&mut self, _: usize, limit: DrainLimit) -> Result<Drained, QueryError> {
        Ok(Drained {
            bytes: limit.max_bytes + 1,
            quiet: true,
        })
    }

    fn ask(&mut self, _: usize, _: StatusQuery) -> Result<StatusBytes, QueryError> {
        self.0 += 1;
        Ok(StatusBytes::new(clean()))
    }
}

#[test]
fn a_drain_past_its_limit_is_refused() {
    let mut port = Overran(0);
    assert!(!probe_asking(&[printer()], &mut port).can_print);
    assert_eq!(port.0, 0);
}
