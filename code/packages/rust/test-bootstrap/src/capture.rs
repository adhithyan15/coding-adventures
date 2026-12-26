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
/// A message can also end with a bracket or quote still open, and why it does
/// decides what happens:
///
/// ```text
///   cut by the engine at 4 KiB   input [200, 200, 20…   ->  input []
///   unbalanced as written        unexpected [ in alpha  ->  unexpected [ in alpha
/// ```
///
/// A cut message is closed, so that it matches the same message uncut and the
/// input can still be minimized. An unbalanced one keeps all its text (only
/// digit runs are replaced): dropping the tail would give different defects
/// one signature.
pub(crate) fn normalize_panic_message(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut depth = 0usize;
    // The closer of the outermost open bracket, the only one ever written.
    let mut outer = ']';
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
                    out.push('"');
                }
            }
            continue;
        }
        let digit = c.is_ascii_digit();
        match c {
            '"' => {
                if depth == 0 {
                    out.push('"');
                }
                quoted = true;
            }
            '[' | '{' => {
                if depth == 0 {
                    out.push(c);
                    outer = if c == '[' { ']' } else { '}' };
                }
                depth += 1;
            }
            ']' | '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    out.push(c);
                }
            }
            _ if depth > 0 => {}
            _ if digit => {
                if !in_digits {
                    out.push('#');
                }
            }
            _ => out.push(c),
        }
        in_digits = digit;
    }
    if quoted || depth > 0 {
        // `panic_message` cuts on a character boundary, so a cut message is at
        // most three bytes short of the limit.
        if message.len() + 3 < MAX_PANIC_MESSAGE {
            return replace_digit_runs(message);
        }
        if depth > 0 {
            out.push(outer);
        } else {
            out.push('"');
        }
    }
    out
}

/// The text with each run of digits replaced by one `#`, and nothing else
/// changed.
fn replace_digit_runs(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut in_digits = false;
    for c in message.chars() {
        let digit = c.is_ascii_digit();
        if !digit {
            out.push(c);
        } else if !in_digits {
            out.push('#');
        }
        in_digits = digit;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
    /// them must finish, leave no digit, and add at most the one closer.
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
            assert!(normal.len() <= message.len() + 1);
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
        // Cut by the engine: closed, as the uncut message would be.
        let fill = "a".repeat(MAX_PANIC_MESSAGE);
        for (head, expected) in [("x [", "x []"), ("x {[", "x {}"), ("x \"", "x \"\"")] {
            let cut = panic_message(Box::new(format!("{head}{fill}")));
            assert_eq!(normalize_panic_message(&cut), expected, "{head}");
        }
    }
}
