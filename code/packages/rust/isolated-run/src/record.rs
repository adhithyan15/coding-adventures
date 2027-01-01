//! # The record: how a child tells its parent what happened
//!
//! Everything in this module is **pure**: no process, clock or file. It holds
//! the one line a child writes, the bounded parser the parent reads it with,
//! and the table that turns "how the child ended" plus "what it said" into an
//! [`Outcome`].
//!
//! The child's output is **untrusted**. A case may print anything at all to
//! the same pipe, including something that looks like a record, so the parser
//! accepts exactly one complete line that carries this run's nonce and treats
//! everything else as noise.
//!
//! **What this does not defend against.** The case runs in the process that
//! holds the request, nonce included, so hostile code in the child can write a
//! well-formed `ok` record itself and exit 0, and it will be believed. Code in
//! the child is trusted not to forge. The nonce only defeats stale or echoed
//! records, such as output a case copies from an earlier run.
//!
//! ```text
//!   ISOLATED-RUN/1 <nonce> <kind> <hex payload>\n
//!   kind = ok | err | panic | launch | toobig
//! ```

use crate::{Abort, AbortReason, Outcome, Termination};

/// First field of a record line; also its protocol version.
pub(crate) const MARK: &str = "ISOLATED-RUN/1";
/// Largest decoded payload a record may carry.
pub(crate) const MAX_PAYLOAD: usize = 64 * 1024;
/// Panic messages longer than this are cut and marked.
pub(crate) const MAX_PANIC_MESSAGE: usize = 4 * 1024;

/// The closed set of things a child can report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Ok,
    Err,
    Panic,
    Launch,
    TooBig,
}

impl Kind {
    pub(crate) const ALL: [Kind; 5] =
        [Kind::Ok, Kind::Err, Kind::Panic, Kind::Launch, Kind::TooBig];

    fn word(self) -> &'static str {
        match self {
            Kind::Ok => "ok",
            Kind::Err => "err",
            Kind::Panic => "panic",
            Kind::Launch => "launch",
            Kind::TooBig => "toobig",
        }
    }
}

/// What the parser found in the child's output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Scan {
    /// No record line with this nonce.
    Absent,
    /// A line claimed to be a record and was not a well-formed, single one.
    Invalid,
    Record(Kind, String),
}

/// Lowercase hexadecimal.
pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(DIGITS[usize::from(b >> 4)]));
        out.push(char::from(DIGITS[usize::from(b & 15)]));
    }
    out
}

/// Strict inverse of [`hex`]: even length, lowercase digits only, and no more
/// than `max` decoded bytes.
pub(crate) fn unhex(text: &[u8], max: usize) -> Option<Vec<u8>> {
    fn digit(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        }
    }
    if !text.len().is_multiple_of(2) || text.len() / 2 > max {
        return None;
    }
    // `as_chunks::<2>` splits the text into whole `[u8; 2]` pairs plus a
    // remainder. The length was just checked to be even, so the remainder
    // is always empty and every digit is in a pair:
    //
    //   b"0aff"  ->  pairs [b'0', b'a'], [b'f', b'f'];  remainder b""
    //
    // Fixed-size pairs also let the compiler drop the index bounds checks.
    let (pairs, rest) = text.as_chunks::<2>();
    debug_assert!(rest.is_empty());
    pairs
        .iter()
        .map(|&[high, low]| Some(digit(high)? << 4 | digit(low)?))
        .collect()
}

/// Build the record line (without surrounding newlines).
///
/// A case result that does not fit becomes `toobig` with an empty payload:
/// cutting a result short would hand the test a value the case never returned.
/// Panic and launch messages are diagnostics, so those are cut and marked.
pub(crate) fn encode(run_marker: &str, kind: Kind, payload: &str) -> String {
    let (kind, payload) = match kind {
        Kind::Panic | Kind::Launch => (kind, cut(payload, MAX_PANIC_MESSAGE)),
        _ if payload.len() > MAX_PAYLOAD => (Kind::TooBig, String::new()),
        _ => (kind, payload.to_string()),
    };
    format!("{MARK} {run_marker} {} {}", kind.word(), hex(payload.as_bytes()))
}

fn cut(text: &str, max: usize) -> String {
    const MARKER: &str = "...[cut]";
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max - MARKER.len();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{MARKER}", &text[..end])
}

/// Find the one record carrying `run_marker` in `output`.
///
/// Total on every input: no panic, and memory proportional to `output`, which
/// the supervisor has already capped. A final line without `\n` is a truncated
/// write and is never accepted.
pub(crate) fn scan(run_marker: &str, output: &[u8]) -> Scan {
    let prefix = format!("{MARK} {run_marker} ");
    let prefix = prefix.as_bytes();
    let mut found = None;
    for line in output.split_inclusive(|&b| b == b'\n') {
        let Some(rest) = line.strip_prefix(prefix) else {
            continue;
        };
        let parsed = rest.strip_suffix(b"\n").and_then(parse_body);
        match (parsed, &found) {
            (Some(record), None) => found = Some(record),
            _ => return Scan::Invalid,
        }
    }
    match found {
        Some((kind, payload)) => Scan::Record(kind, payload),
        None => Scan::Absent,
    }
}

fn parse_body(body: &[u8]) -> Option<(Kind, String)> {
    let space = body.iter().position(|&b| b == b' ')?;
    let kind = Kind::ALL
        .into_iter()
        .find(|k| k.word().as_bytes() == &body[..space])?;
    let payload = unhex(&body[space + 1..], MAX_PAYLOAD)?;
    Some((kind, String::from_utf8(payload).ok()?))
}

/// Everything the supervisor observed about one child.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Observed {
    pub(crate) end: Termination,
    pub(crate) timed_out: bool,
    pub(crate) flooded: bool,
    pub(crate) read_failed: bool,
    pub(crate) scan: Scan,
}

/// The classification table (TF02 section 3). Order matters:
///
/// | timed out | flooded | ended      | record          | outcome        |
/// |-----------|---------|------------|-----------------|----------------|
/// | yes       | any     | any        | any             | `TimedOut`     |
/// | no        | yes     | any        | any             | `Aborted`      |
/// | no        | no      | not exit 0 | any, even `ok`  | `Aborted`      |
/// | no        | no      | exit 0     | unreadable pipe | `Aborted`      |
/// | no        | no      | exit 0     | absent, invalid | `Aborted`      |
/// | no        | no      | exit 0     | `toobig`        | `Aborted`      |
/// | no        | no      | exit 0     | `ok`            | `Ok`           |
/// | no        | no      | exit 0     | `err`           | `TypedErr`     |
/// | no        | no      | exit 0     | `panic`         | `Panicked`     |
/// | no        | no      | exit 0     | `launch`        | `LaunchFailed` |
pub(crate) fn classify(seen: Observed) -> Outcome {
    let aborted = |reason| {
        Outcome::Aborted(Abort {
            end: seen.end,
            reason,
        })
    };
    if seen.timed_out {
        return Outcome::TimedOut;
    }
    if seen.flooded {
        return aborted(AbortReason::OutputFlood);
    }
    if seen.end != Termination::Code(0) {
        return aborted(AbortReason::Died);
    }
    if seen.read_failed {
        return aborted(AbortReason::ReadFailed);
    }
    match seen.scan {
        Scan::Absent => aborted(AbortReason::NoRecord),
        Scan::Invalid => aborted(AbortReason::BadRecord),
        Scan::Record(Kind::TooBig, _) => aborted(AbortReason::ResultTooBig),
        Scan::Record(Kind::Ok, out) => Outcome::Ok(out),
        Scan::Record(Kind::Err, out) => Outcome::TypedErr(out),
        Scan::Record(Kind::Panic, message) => Outcome::Panicked(message),
        Scan::Record(Kind::Launch, reason) => Outcome::LaunchFailed(reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONCE: &str = "n1";

    fn line(kind: Kind, payload: &str) -> String {
        format!("{}\n", encode(NONCE, kind, payload))
    }

    #[test]
    fn every_kind_round_trips_among_noise() {
        for kind in Kind::ALL {
            let text = format!("running 1 test\n{}trailing", line(kind, "héllo\n"));
            assert_eq!(
                scan(NONCE, text.as_bytes()),
                Scan::Record(kind, "héllo\n".into())
            );
        }
    }

    #[test]
    fn absent_truncated_doubled_and_foreign_records_are_not_accepted() {
        let good = line(Kind::Ok, "x");
        assert_eq!(scan(NONCE, b""), Scan::Absent);
        assert_eq!(scan("other", good.as_bytes()), Scan::Absent);
        // Not at the start of a line.
        assert_eq!(scan(NONCE, format!("x{good}").as_bytes()), Scan::Absent);
        assert_eq!(scan(NONCE, good.trim_end().as_bytes()), Scan::Invalid);
        assert_eq!(scan(NONCE, good.repeat(2).as_bytes()), Scan::Invalid);
        for body in [
            "", "ok", "OK 78", "nope 78", "ok 7", "ok 7G", "ok 7A", "ok ff", "ok 78 78", "ok 78\r",
        ] {
            let bad = format!("{MARK} {NONCE} {body}\n");
            assert_eq!(scan(NONCE, bad.as_bytes()), Scan::Invalid, "{body:?}");
            // A good record beside a bad one does not rescue the run.
            let both = format!("{good}{bad}");
            assert_eq!(scan(NONCE, both.as_bytes()), Scan::Invalid, "{body:?}");
        }
    }

    #[test]
    fn oversized_results_are_refused_and_diagnostics_are_cut() {
        let limit = "a".repeat(MAX_PAYLOAD);
        assert_eq!(
            scan(NONCE, line(Kind::Ok, &limit).as_bytes()),
            Scan::Record(Kind::Ok, limit.clone())
        );
        let over = limit + "a";
        for kind in [Kind::Ok, Kind::Err] {
            assert_eq!(
                scan(NONCE, line(kind, &over).as_bytes()),
                Scan::Record(Kind::TooBig, String::new())
            );
        }
        // A forged over-long payload is invalid, not buffered and accepted.
        let forged = format!("{MARK} {NONCE} ok {}\n", "61".repeat(MAX_PAYLOAD + 1));
        assert_eq!(scan(NONCE, forged.as_bytes()), Scan::Invalid);
        // Multi-byte characters are never split.
        let long = "é".repeat(MAX_PANIC_MESSAGE);
        let Scan::Record(Kind::Panic, message) = scan(NONCE, line(Kind::Panic, &long).as_bytes())
        else {
            panic!("no panic record");
        };
        assert!(message.len() <= MAX_PANIC_MESSAGE);
        assert!(message.starts_with('é') && message.ends_with("...[cut]"));
    }

    /// The table of [`classify`], checked over its whole finite domain: every
    /// ending, both booleans for each flag, and every record state.
    #[test]
    fn classification_is_exhaustive() {
        let ends = [
            Termination::Code(0),
            Termination::Code(1),
            Termination::Code(101),
            Termination::Signal(6),
            Termination::Signal(9),
            Termination::Unknown,
        ];
        let mut scans = vec![Scan::Absent, Scan::Invalid];
        scans.extend(Kind::ALL.map(|k| Scan::Record(k, "p".into())));
        let mut rows = 0;
        for end in ends {
            for timed_out in [false, true] {
                for flooded in [false, true] {
                    for read_failed in [false, true] {
                        for scan in &scans {
                            let got = classify(Observed {
                                end,
                                timed_out,
                                flooded,
                                read_failed,
                                scan: scan.clone(),
                            });
                            let abort = |reason| Outcome::Aborted(Abort { end, reason });
                            let clean = !timed_out
                                && !flooded
                                && !read_failed
                                && end == Termination::Code(0);
                            let want = if timed_out {
                                Outcome::TimedOut
                            } else if flooded {
                                abort(AbortReason::OutputFlood)
                            } else if end != Termination::Code(0) {
                                abort(AbortReason::Died)
                            } else if read_failed {
                                abort(AbortReason::ReadFailed)
                            } else {
                                match scan {
                                    Scan::Absent => abort(AbortReason::NoRecord),
                                    Scan::Invalid => abort(AbortReason::BadRecord),
                                    Scan::Record(Kind::Ok, p) => Outcome::Ok(p.clone()),
                                    Scan::Record(Kind::Err, p) => Outcome::TypedErr(p.clone()),
                                    Scan::Record(Kind::Panic, p) => Outcome::Panicked(p.clone()),
                                    Scan::Record(Kind::Launch, p) => {
                                        Outcome::LaunchFailed(p.clone())
                                    }
                                    Scan::Record(Kind::TooBig, _) => {
                                        abort(AbortReason::ResultTooBig)
                                    }
                                }
                            };
                            // The headline guarantee, stated on its own.
                            if matches!(got, Outcome::Ok(_) | Outcome::TypedErr(_)) {
                                assert!(clean, "a verdict from an unclean run");
                            }
                            assert_eq!(got, want);
                            rows += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(rows, 6 * 2 * 2 * 2 * 7);
    }
}
