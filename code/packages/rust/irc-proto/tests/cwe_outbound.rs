//! # CWE suite for the outbound side of `irc-proto` (issue #22884)
//!
//! Each test names the weakness it tries to reproduce and shows that
//! `serialize` does not have it.  Fault injection sits at the end: a fake
//! writer that fails or writes a few bytes at a time.

use irc_proto::{parse, serialize, Field, Message, SerializeError, MAX_LINE_BYTES};
use std::io::{self, Write};

fn msg(prefix: Option<&str>, command: &str, params: &[&str]) -> Message {
    Message {
        prefix: prefix.map(str::to_string),
        command: command.to_string(),
        params: params.iter().map(|p| p.to_string()).collect(),
    }
}

/// Every way of ending a line, plus NUL.
const BREAKS: [&str; 5] = ["\r", "\n", "\r\n", "\0", "\n\r"];

#[test]
fn cwe93_line_breaks_and_nul_are_rejected_in_every_position() {
    for bad in BREAKS {
        for text in [bad.to_string(), format!("hi{bad}ERROR :injected"), format!("x{bad}")] {
            let cases = [
                (msg(Some(&text), "PING", &[]), Field::Prefix),
                (msg(None, &text, &[]), Field::Command),
                (msg(None, "PRIVMSG", &[&text, "b"]), Field::Param(0)),
                (msg(None, "PRIVMSG", &["a", &text, "c"]), Field::Param(1)),
                (msg(None, "PRIVMSG", &["#c", &text]), Field::Param(1)),
                (msg(None, "QUIT", &[&text]), Field::Param(0)),
                (msg(None, "PRIVMSG", &["#c", &format!("two words {text}")]), Field::Param(1)),
            ];
            for (message, field) in cases {
                assert_eq!(
                    serialize(&message),
                    Err(SerializeError::ForbiddenByte(field)),
                    "{message:?}"
                );
            }
        }
    }
}

#[test]
fn cwe93_the_reported_motd_cannot_start_a_second_line() {
    let message = msg(Some("irc.local"), "372", &["alice", "- hi\r\nERROR :injected -"]);
    assert_eq!(serialize(&message), Err(SerializeError::ForbiddenByte(Field::Param(1))));
}

/// U+2028 and U+0085 are not IRC line breaks: allowed, and still one line.
#[test]
fn cwe93_unicode_line_separators_are_allowed_and_do_not_split_the_line() {
    for sep in ["\u{2028}", "\u{0085}"] {
        let text = format!("a{sep}b");
        for message in [
            msg(Some(&text), "PING", &[]),
            msg(None, "PRIVMSG", &[&text, "x"]),
            msg(None, "PRIVMSG", &["#c", &text]),
        ] {
            let wire = serialize(&message).unwrap();
            assert_eq!(wire.iter().filter(|&&b| b == b'\n').count(), 1);
            assert_eq!(wire.iter().filter(|&&b| b == b'\r').count(), 1);
            assert!(wire.ends_with(b"\r\n"));
        }
        // The command is stricter: ASCII letters and digits only.
        assert_eq!(serialize(&msg(None, &text, &[])), Err(SerializeError::InvalidCommand));
    }
}

#[test]
fn cwe20_middle_param_shapes_that_change_the_parse_are_rejected() {
    for bad in ["a b", " ", ":x", ":", ""] {
        assert_eq!(
            serialize(&msg(None, "MODE", &[bad, "x"])),
            Err(SerializeError::InvalidMiddleParam(0)),
            "{bad:?}"
        );
        assert_eq!(
            serialize(&msg(None, "MODE", &["a", bad, "x"])),
            Err(SerializeError::InvalidMiddleParam(1)),
            "{bad:?}"
        );
        // The same text is fine as the trailing param and round-trips.
        let message = msg(None, "MODE", &["a", bad]);
        let wire = String::from_utf8(serialize(&message).unwrap()).unwrap();
        assert_eq!(parse(wire.trim_end_matches("\r\n")).unwrap(), message);
    }
}

#[test]
fn cwe20_commands_prefixes_and_param_counts_are_validated() {
    for command in ["", "PRIV MSG", ":X", "A-B", "\u{e9}"] {
        assert_eq!(serialize(&msg(None, command, &[])), Err(SerializeError::InvalidCommand));
    }
    for prefix in ["", "a b", " "] {
        assert_eq!(
            serialize(&msg(Some(prefix), "PING", &[])),
            Err(SerializeError::InvalidPrefix)
        );
    }
    assert!(serialize(&msg(None, "X", &["a"; 15])).is_ok());
    assert_eq!(
        serialize(&msg(None, "X", &["a"; 16])),
        Err(SerializeError::TooManyParams)
    );
}

#[test]
fn cwe400_the_line_limit_is_exact_and_includes_prefix_colon_and_crlf() {
    // ":p X #c :a b...\r\n" — build each shape to exactly 512, then add a byte.
    for (prefix, trailing_head) in [(None, ""), (Some("p"), ""), (Some("p"), "a b")] {
        let overhead = serialize(&msg(prefix, "X", &["#c", trailing_head])).unwrap().len();
        // An empty trailing param costs a ':' that a non-empty one does not.
        let overhead = if trailing_head.is_empty() { overhead - 1 } else { overhead };
        let fill = "z".repeat(MAX_LINE_BYTES - overhead);
        let exact = format!("{trailing_head}{fill}");
        let wire = serialize(&msg(prefix, "X", &["#c", &exact])).unwrap();
        assert_eq!(wire.len(), MAX_LINE_BYTES);
        assert_eq!(
            serialize(&msg(prefix, "X", &["#c", &format!("{exact}z")])),
            Err(SerializeError::LineTooLong { len: MAX_LINE_BYTES + 1 })
        );
    }
}

#[test]
fn cwe400_a_huge_param_is_refused_before_the_line_is_built() {
    let huge = "x".repeat(8 << 20);
    assert!(matches!(
        serialize(&msg(None, "QUIT", &[&huge])),
        Err(SerializeError::LineTooLong { len }) if len > 8 << 20
    ));
}

#[test]
fn errors_describe_positions_and_never_echo_input() {
    let cases = [
        SerializeError::ForbiddenByte(Field::Param(1)),
        SerializeError::InvalidCommand,
        SerializeError::InvalidPrefix,
        SerializeError::InvalidMiddleParam(0),
        SerializeError::TooManyParams,
        SerializeError::LineTooLong { len: 600 },
    ];
    for error in cases {
        let text: Box<dyn std::error::Error> = Box::new(error);
        assert!(!text.to_string().is_empty());
        assert!(!text.to_string().contains(['\r', '\n', '\0']));
    }
}

// ── Property test ────────────────────────────────────────────────────────────

/// A tiny seeded generator (xorshift64) so failures are reproducible.
struct Rng(u64);

impl Rng {
    fn next(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }

    fn text(&mut self) -> String {
        const ALPHABET: [char; 12] =
            ['a', 'B', '1', ' ', ':', '\r', '\n', '\0', '\u{2028}', '\u{85}', '#', '!'];
        (0..self.next(6)).map(|_| ALPHABET[self.next(12) as usize]).collect()
    }
}

/// For any message: either it is refused, or the wire form is exactly one line
/// within the limit that parses back to the same message.
#[test]
fn cwe93_property_accepted_messages_round_trip_as_one_line() {
    let mut rng = Rng(0x22884);
    let mut accepted = 0;
    for _ in 0..200_000 {
        let prefix = (rng.next(2) == 0).then(|| rng.text());
        let command = ["PING", "372", "X"][rng.next(3) as usize].to_string();
        let params = (0..rng.next(4)).map(|_| rng.text()).collect();
        let message = Message { prefix, command, params };
        if let Ok(wire) = serialize(&message) {
            accepted += 1;
            assert!(wire.len() <= MAX_LINE_BYTES);
            let body = wire.strip_suffix(b"\r\n").unwrap();
            assert!(!body.iter().any(|&b| matches!(b, b'\r' | b'\n' | b'\0')));
            let line = std::str::from_utf8(body).unwrap();
            assert_eq!(parse(line).unwrap(), message, "{line:?}");
        }
    }
    assert!(accepted > 10_000, "the generator must reach the accepting path");
}

// ── Fault injection ──────────────────────────────────────────────────────────

/// A fake peer: takes at most `chunk` bytes per call and breaks after `limit`.
struct FlakyWriter {
    taken: Vec<u8>,
    chunk: usize,
    limit: usize,
}

impl Write for FlakyWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.taken.len() >= self.limit {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let n = data.len().min(self.chunk).min(self.limit - self.taken.len());
        self.taken.extend_from_slice(&data[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn fault_short_writes_still_deliver_the_whole_line() {
    let wire = serialize(&msg(None, "PRIVMSG", &["#c", "hello there"])).unwrap();
    let mut peer = FlakyWriter { taken: Vec::new(), chunk: 3, limit: usize::MAX };
    peer.write_all(&wire).unwrap();
    peer.flush().unwrap();
    assert_eq!(peer.taken, wire);
}

#[test]
fn fault_a_failing_writer_surfaces_and_a_refused_message_writes_nothing() {
    let mut peer = FlakyWriter { taken: Vec::new(), chunk: 4, limit: 5 };
    let wire = serialize(&msg(None, "PING", &["token"])).unwrap();
    assert_eq!(peer.write_all(&wire).unwrap_err().kind(), io::ErrorKind::BrokenPipe);

    // There are no bytes at all to write for a refused message.
    assert!(serialize(&msg(None, "PING", &["a\r\nQUIT"])).is_err());
}
