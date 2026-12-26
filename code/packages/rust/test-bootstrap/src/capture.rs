//! # Panic capture (VER06 §10.1)
//!
//! The fuzz and property engines run code they do not trust. A panic in that
//! code must become a finding, and must not end the harness that was looking
//! for it. Three things make that less simple than one `catch_unwind`:
//!
//! | hazard                                  | answer                       |
//! |-----------------------------------------|------------------------------|
//! | the message is as large as the input    | truncate it                  |
//! | the payload's destructor panics         | drop it inside another guard |
//! | the message differs for every input     | normalize before hashing     |
//!
//! The first and last rows pull apart: the stored copy is cut, but the hash is
//! taken from the whole message. Two messages that share their first 4 KiB
//! stay different, and a message has one signature whether or not it was cut.
//!
//! This module never touches the process panic hook (CI-S16 rule RS1: it is
//! global state the engine does not own). The hook therefore still runs for
//! every captured panic.

use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Longest panic message kept, in bytes. A target may panic with a message the
/// size of its input, or larger; a report must stay bounded.
pub const MAX_PANIC_MESSAGE: usize = 4096;

/// The text of a panic payload, bounded, and the payload disposed of safely.
pub(crate) fn panic_message(payload: Box<dyn Any + Send>) -> String {
    let text = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("<non-string panic payload>");
    let mut end = text.len().min(MAX_PANIC_MESSAGE);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let message = text[..end].to_string();
    drop_contained(payload);
    message
}

/// The signature hash of a panic payload, taken from its whole text in constant
/// extra memory, or `None` when the payload is not a string.
pub(crate) fn panic_digest(payload: &(dyn Any + Send)) -> Option<u32> {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .map(message_digest)
}

/// Low 32 bits of FNV-1a 64 over the normalized message, fed one character at a
/// time so that the normalized text is never built.
fn message_digest(message: &str) -> u32 {
    let mut hash = FNV_OFFSET;
    let open = normalize_structure(message, |c| hash = fnv_push(hash, c));
    if open {
        hash = FNV_OFFSET;
        replace_digit_runs(message, |c| hash = fnv_push(hash, c));
    }
    hash as u32
}

/// The FNV-1a 64 of nothing, the state a streaming hash starts from.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// [`fnv1a64`] continued by one character (a test pins the two together).
fn fnv_push(hash: u64, c: char) -> u64 {
    let mut utf8 = [0u8; 4];
    c.encode_utf8(&mut utf8).bytes().fold(hash, |h, byte| {
        (h ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Drop a value whose destructor is not trusted. `panic_any` accepts any type,
/// including one whose `Drop` panics; dropping such a payload in the open would
/// end the harness that had just caught it.
pub(crate) fn drop_contained<T>(value: T) {
    if let Err(second) = catch_unwind(AssertUnwindSafe(|| drop(value))) {
        // The second payload could be another bomb. Leaking it is the only
        // step that cannot start the cycle again.
        std::mem::forget(second);
    }
}

/// A panic message with its input-dependent parts removed, so one defect has
/// one signature while the input is being shrunk.
///
/// ```text
///   index out of bounds: the len is 3 but the index is 17
///   index out of bounds: the len is # but the index is #
///   bad input [1, 2, 3] in "abc"   ->   bad input [] in ""
/// ```
///
/// A message can also end with a bracket or quote still open, as in
/// `unexpected [ in alpha`. Dropping what follows would give different defects
/// one signature, so such a message keeps all its text and only its digit runs
/// are replaced.
///
/// This walks the structured form, sending each kept character to `emit`, and
/// returns whether something was left open.
fn normalize_structure(message: &str, mut emit: impl FnMut(char)) -> bool {
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    let mut in_digits = false;
    for c in message.chars() {
        if quoted {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
                if depth == 0 {
                    emit('"');
                }
            }
            continue;
        }
        let digit = c.is_ascii_digit();
        match c {
            '"' => {
                if depth == 0 {
                    emit('"');
                }
                quoted = true;
            }
            '[' | '{' => {
                if depth == 0 {
                    emit(c);
                }
                depth += 1;
            }
            ']' | '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    emit(c);
                }
            }
            _ if depth > 0 => {}
            _ if digit => {
                if !in_digits {
                    emit('#');
                }
            }
            _ => emit(c),
        }
        in_digits = digit;
    }
    quoted || depth > 0
}

/// Send the text to `emit` with each run of digits replaced by one `#`, and
/// nothing else changed.
fn replace_digit_runs(message: &str, mut emit: impl FnMut(char)) {
    let mut in_digits = false;
    for c in message.chars() {
        let digit = c.is_ascii_digit();
        if !digit {
            emit(c);
        } else if !in_digits {
            emit('#');
        }
        in_digits = digit;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prng::fnv1a64;

    /// The normalized text as a string, for reading in assertions.
    fn normalize_panic_message(message: &str) -> String {
        let mut out = String::new();
        if normalize_structure(message, |c| out.push(c)) {
            out.clear();
            replace_digit_runs(message, |c| out.push(c));
        }
        out
    }

    #[test]
    fn payloads_of_every_shape_become_bounded_text() {
        assert_eq!(panic_message(Box::new("static")), "static");
        assert_eq!(panic_message(Box::new(String::from("owned"))), "owned");
        assert_eq!(panic_message(Box::new(7u32)), "<non-string panic payload>");
        // Truncation lands on a character boundary, never inside one.
        let long = "é".repeat(MAX_PANIC_MESSAGE);
        let cut = panic_message(Box::new(format!("x{long}")));
        assert_eq!(cut.len(), MAX_PANIC_MESSAGE - 1);
    }

    #[test]
    fn a_payload_whose_destructor_panics_is_contained() {
        struct Bomb(u8);
        impl Drop for Bomb {
            fn drop(&mut self) {
                if self.0 > 0 {
                    std::panic::panic_any(Bomb(self.0 - 1));
                }
            }
        }
        assert_eq!(
            panic_message(Box::new(Bomb(3))),
            "<non-string panic payload>"
        );
    }

    /// Panic messages are untrusted text. Whatever they are, normalizing
    /// them must finish, leave no digit, and never grow.
    #[test]
    fn fuzz_normalization_is_total_and_bounded() {
        use crate::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
        let seeds = [b"a [1] {\"b\\\"} 2".to_vec(), vec![b'['; 8]];
        let options = FuzzOptions {
            max_iterations: 2000,
            seed: 0x4E4F_524D,
            max_input_len: 64,
            base_energy: 4,
        };
        let report = fuzz_target(&seeds, &options, |input, coverage| {
            let message = String::from_utf8_lossy(input);
            let normal = normalize_panic_message(&message);
            coverage.record_edge(normal.len().min(255));
            assert!(!normal.bytes().any(|b| b.is_ascii_digit()));
            assert!(normal.len() <= message.len());
            // Hashing as it streams is hashing the normalized text.
            assert_eq!(message_digest(&message), fnv1a64(normal.as_bytes()) as u32);
            FuzzOutcome::Pass
        });
        assert!(report.is_clean(), "{}", report.crashes.len());
    }

    #[test]
    fn normalization_drops_what_depends_on_the_input() {
        let cases = [
            ("index is 17 of 3", "index is # of #"),
            ("bad [1, [2], 3] end", "bad [] end"),
            ("s = \"a\\\"b]{\" ok", "s = \"\" ok"),
            ("Foo { x: 1 } y", "Foo {} y"),
            ("list [\"]\"] tail", "list [] tail"),
            ("stray ] and } stay", "stray ] and } stay"),
            // Unbalanced as written: only the digit runs go.
            ("at [12 then alpha", "at [# then alpha"),
            ("say \"beta 34", "say \"beta #"),
            ("{ [ x", "{ [ x"),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_panic_message(input), expected, "{input}");
        }
        // However long the message, what is inside the bracket stays out of
        // the signature and what follows it stays in.
        let fill = "a".repeat(2 * MAX_PANIC_MESSAGE);
        let long = format!("x [{fill}] rejected");
        assert_eq!(message_digest(&long), message_digest("x [] rejected"));
        assert_ne!(message_digest(&long), message_digest("x []"));
        // Non-ASCII text hashes as its UTF-8 bytes, and only strings hash.
        assert_eq!(message_digest("é€"), fnv1a64("é€".as_bytes()) as u32);
        assert_eq!(panic_digest(&7u32), None);
        assert_eq!(
            panic_digest(&String::from("é€")),
            Some(message_digest("é€"))
        );
    }
}
