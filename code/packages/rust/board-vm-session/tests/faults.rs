//! Every transport fault: inject it, check the `err` line, check recovery.

mod common;

use common::{converse, faulty, Fault};

const UPLOAD: &str = "upload 1 asm halt";

/// Faults on the PING that follows HELLO, with the kind each must report.
const FAULTS: &[(Fault, &str)] = &[
    (Fault::Io, "transport"),
    (Fault::TooLarge, "transport"),
    (Fault::Corrupt, "protocol"),
    (Fault::Truncated, "protocol"),
    (Fault::Stale, "protocol"),
    (Fault::Overlong, "protocol"),
];

#[test]
fn each_fault_reports_reconnects_and_recovers() {
    for (fault, kind) in FAULTS {
        let (connect, connects) = faulty(vec![Fault::None, *fault], 0);
        let (status, lines) = converse(connect, b"ping\nping\nping\n");
        assert_eq!(status, 0);
        assert!(
            lines[1].starts_with(&format!("err ping kind={kind} message=")),
            "{fault:?}: {}",
            lines[1]
        );
        assert_eq!(lines[2..], ["ok ping", "ok ping"], "{fault:?}");
        assert_eq!(connects.get(), 2, "{fault:?}: one reconnection");
    }
}

#[test]
fn a_fault_in_every_request_kind_is_recovered_from() {
    for request in ["hello", "caps", UPLOAD, "run 1 5", "stop", "reset", "ping"] {
        let verb = request.split(' ').next().unwrap();
        let (connect, _) = faulty(vec![Fault::None, Fault::Io], 0);
        let (_, lines) = converse(connect, format!("{request}\nping\n").as_bytes());
        assert!(
            lines[1].starts_with(&format!("err {verb} kind=transport ")),
            "{}",
            lines[1]
        );
        assert_eq!(lines[2], "ok ping", "{request}");
    }
    // A failure part way through an upload's three exchanges.
    for step in 0..3 {
        let mut script = vec![Fault::None; 1 + step];
        script.push(Fault::Corrupt);
        let (connect, _) = faulty(script, 0);
        let input = format!("{UPLOAD}\n{UPLOAD}\nrun 1 5\n");
        let (_, lines) = converse(connect, input.as_bytes());
        assert!(lines[1].starts_with("err upload kind=protocol "), "{step}");
        assert!(lines[2].starts_with("ok upload "), "{step}: {}", lines[2]);
        assert!(lines[3].contains(" status=halted "), "{step}");
    }
}

#[test]
fn a_failed_reconnection_or_rehandshake_is_reported_and_retried() {
    let (connect, connects) = faulty(vec![Fault::None, Fault::Io], 2);
    let (_, lines) = converse(connect, b"ping\nping\nping\nping\n");
    assert!(lines[1].starts_with("err ping kind=transport "));
    let refused = "err ping kind=connect message=cable%20unplugged";
    assert_eq!(lines[2..4], [refused, refused]);
    assert_eq!(lines[4], "ok ping");
    assert_eq!(connects.get(), 4);

    // The new connection opens but its HELLO fails.
    let (connect, connects) = faulty(vec![Fault::None, Fault::Io, Fault::Io], 0);
    let (_, lines) = converse(connect, b"ping\nping\nping\n");
    assert!(
        lines[2].starts_with("err ping kind=transport "),
        "{}",
        lines[2]
    );
    assert_eq!(lines[3], "ok ping");
    assert_eq!(connects.get(), 3);

    // `hello` is its own handshake, so a reconnection sends only one.
    let (connect, _) = faulty(vec![Fault::None, Fault::Io, Fault::None, Fault::Io], 0);
    let (_, lines) = converse(connect, b"ping\nhello\nping\n");
    assert!(lines[2].starts_with("ok hello "), "{}", lines[2]);
    assert!(lines[3].starts_with("err ping kind=transport "));
}

#[test]
fn a_new_connection_says_hello_before_it_carries_the_request() {
    use board_vm_protocol::MessageType as M;
    let sent = common::Sent::default();
    let script = vec![Fault::None, Fault::Io];
    let (connect, _) = common::faulty_recording(script, 0, std::rc::Rc::clone(&sent));
    converse(connect, b"ping\nping\n");
    assert_eq!(*sent.borrow(), [M::HELLO, M::PING, M::HELLO, M::PING]);
}

#[test]
fn a_session_that_cannot_start_says_so_and_fails() {
    let (status, lines) = converse(faulty(vec![Fault::Io], 0).0, b"ping\n");
    assert_eq!(status, 1);
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].starts_with("err session kind=transport "),
        "{lines:?}"
    );

    let connect: board_vm_session::transport::Connector<common::Faulty> =
        Box::new(|| Err("no such port".to_owned()));
    let (status, lines) = converse(connect, b"ping\n");
    assert_eq!(status, 1);
    assert_eq!(lines, ["err session kind=connect message=no%20such%20port"]);
}
