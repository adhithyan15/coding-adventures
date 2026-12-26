//! BF08 §1 as code: a reference interpreter that shares nothing with the
//! engines, not even the parser.
//!
//! It has two jobs.  It checks that the corpus's expectations are right, and,
//! with one [`Fault`] switched on, it is the sabotaged engine of the negative
//! controls (§6).  The fault is a constructor argument: nothing is patched.

use super::observe::{Ending, Exit, Observed};

/// A deliberate defect, chosen by the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    /// Cells stick at 0 and 255 instead of wrapping.
    Saturate,
    /// The tape has no ends: off-tape cells can be read and written.
    NoBoundsTrap,
    /// A newline is appended to the output.
    ExtraNewline,
    /// Input is decoded as UTF-8 and each `,` yields one decoded character.
    Utf8Input,
}

const TAPE: i64 = 30_000;
/// Deeper nesting than this is refused (§1.1).
pub const NESTING_LIMIT: usize = 83;
/// A corpus program is small; this only stops a broken case from hanging.
const FUEL: u64 = 20_000_000;

fn refused(reason: &str, at: Option<(u32, u32)>) -> Observed {
    Observed::failed(Ending::Refused { reason: reason.to_string(), at })
}

/// Match brackets, or say where and why not.
fn parse(source: &str) -> Result<(Vec<u8>, Vec<usize>), Observed> {
    let (mut line, mut col) = (1u32, 1u32);
    let mut code = Vec::new();
    let mut jumps = Vec::new();
    let mut open = Vec::new();
    for ch in source.chars() {
        match ch {
            '[' => {
                open.push(code.len());
                if open.len() > NESTING_LIMIT {
                    return Err(refused("nesting-limit", None));
                }
                code.push(b'[');
                jumps.push(0);
            }
            ']' => {
                let Some(start) = open.pop() else {
                    return Err(refused("unmatched-bracket", Some((line, col))));
                };
                jumps[start] = code.len();
                code.push(b']');
                jumps.push(start);
            }
            '>' | '<' | '+' | '-' | '.' | ',' => {
                code.push(ch as u8);
                jumps.push(0);
            }
            _ => {}
        }
        if ch == '\n' {
            (line, col) = (line + 1, 1);
        } else {
            col += 1;
        }
    }
    if !open.is_empty() {
        return Err(refused("unmatched-bracket", Some((line, col))));
    }
    Ok((code, jumps))
}

pub fn run(source: &str, stdin: &[u8], fault: Fault) -> Observed {
    let (code, jumps) = match parse(source) {
        Ok(p) => p,
        Err(o) => return o,
    };
    let mut input: std::collections::VecDeque<u8> = if fault == Fault::Utf8Input {
        // Invalid sequences become U+FFFD; a `,` keeps the low byte.
        String::from_utf8_lossy(stdin).chars().map(|c| c as u32 as u8).collect()
    } else {
        stdin.iter().copied().collect()
    };
    let mut tape = std::collections::HashMap::<i64, u8>::new();
    let (mut p, mut pc, mut fuel) = (0i64, 0usize, FUEL);
    let mut out = Vec::new();
    let mut ending = Ending::Returned;
    while pc < code.len() {
        fuel = fuel.checked_sub(1).expect("corpus program does not terminate");
        let op = code[pc];
        match op {
            b'>' => p += 1,
            b'<' => p -= 1,
            _ => {
                if !(0..TAPE).contains(&p) && fault != Fault::NoBoundsTrap {
                    ending = Ending::Trapped("Trap.Bounds".to_string());
                    break;
                }
                let v = tape.get(&p).copied().unwrap_or(0);
                match op {
                    b'+' if fault == Fault::Saturate => drop(tape.insert(p, v.saturating_add(1))),
                    b'-' if fault == Fault::Saturate => drop(tape.insert(p, v.saturating_sub(1))),
                    b'+' => drop(tape.insert(p, v.wrapping_add(1))),
                    b'-' => drop(tape.insert(p, v.wrapping_sub(1))),
                    b'.' => out.push(v),
                    b',' => drop(tape.insert(p, input.pop_front().unwrap_or(0))),
                    b'[' if v == 0 => pc = jumps[pc],
                    b']' if v != 0 => pc = jumps[pc],
                    _ => {}
                }
            }
        }
        pc += 1;
    }
    if fault == Fault::ExtraNewline {
        out.push(b'\n');
    }
    let exit = if ending == Ending::Returned { Exit::Code(0) } else { Exit::Code(1) };
    Observed { ending, stdout: out, exit, jit_compiled: None }
}
