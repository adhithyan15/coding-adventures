//! # Reading the two inputs: a DIMACS formula and an LRAT proof
//!
//! This reader is written for `lrat-check` alone. It shares no code with the
//! solver's DIMACS reader or with `drat-check`'s reader (VER11 section 8.3):
//! if two checkers used one reader, a reader bug could make them agree on a
//! formula nobody wrote. The input is **bytes**, not `&str`, so a file that is
//! not UTF-8 is an ordinary syntax error here, not a decision made by the
//! caller's conversion.
//!
//! ## Tokens
//!
//! Text is cut into lines at `\n`, and lines into tokens at ASCII white
//! space. A token that is an integer must match `-?(0|[1-9][0-9]*)` and
//! nothing else: no `+`, no `-0`, no leading zeros, no non-ASCII digits. (Why
//! so strict? `-0` read as `0` would end a clause for one reader and be an
//! error for another, which is exactly the differential a second checker is
//! meant to avoid.) A number that overflows 64 bits is not an integer.
//!
//! ## The formula: DIMACS CNF
//!
//! ```text
//!   c a comment
//!   p cnf 2 4        2 variables, 4 clauses
//!   1 2 0            clause 1 (clauses are numbered 1..=4 in file order)
//!   1 -2 0
//!   -1 2 0
//!   -1 -2 0
//! ```
//!
//! One header before any clause, literals inside the declared range, every
//! clause ended by `0`, exactly the declared number of clauses, and a line
//! holding only `%` ends the input.
//!
//! ## The proof: LRAT text
//!
//! ```text
//!   5 1 0 1 2 0      add clause 5 = (x1); hints 1, 2
//!   6 0 5 3 4 0      add clause 6 = the empty clause; hints 5, 3, 4
//!   6 d 1 2 0        after clause 6: delete clauses 1 and 2
//! ```
//!
//! A step is `id lits 0 hints 0` (add) or `id d ids 0` (delete). Steps may
//! span lines; ending inside one is **truncated**. Lines starting with `c`
//! are comments. A **negative hint** is the RAT extension: it is refused with
//! its own error rather than misread.

use crate::{Limits, Rejection};

/// One proof step, with the line it ends on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// `id lits 0 hints 0`
    Add {
        id: u64,
        lits: Vec<i32>,
        hints: Vec<u64>,
        line: usize,
    },
    /// `id d ids 0`
    Delete { id: u64, ids: Vec<u64>, line: usize },
}

/// A parsed formula: the declared variable count and the clauses in file
/// order (clause `i` has id `i + 1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Formula {
    pub num_vars: usize,
    pub clauses: Vec<Vec<i32>>,
}

/// An integer token as `(negative, magnitude)`, or `None` if it is not in
/// the strict grammar above.
pub(crate) fn parse_num(token: &[u8]) -> Option<(bool, u64)> {
    let (neg, digits) = match token.split_first() {
        Some((b'-', rest)) => (true, rest),
        _ => (false, token),
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if digits[0] == b'0' && (digits.len() > 1 || neg) {
        return None; // leading zero, or `-0`
    }
    let mut mag: u64 = 0;
    for &d in digits {
        mag = mag.checked_mul(10)?.checked_add(u64::from(d - b'0'))?;
    }
    Some((neg, mag))
}

/// The content lines of `text`: `(1-based line number, trimmed bytes)`,
/// skipping blank lines and `c` comment lines, and stopping at a lone `%`
/// when `percent_ends`.
fn content_lines(text: &[u8], percent_ends: bool) -> impl Iterator<Item = (usize, &[u8])> {
    text.split(|&b| b == b'\n')
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim_ascii()))
        .take_while(move |(_, l)| !(percent_ends && *l == b"%"))
        .filter(|(_, l)| !l.is_empty() && l[0] != b'c')
}

fn tokens(line: &[u8]) -> impl Iterator<Item = &[u8]> {
    line.split(u8::is_ascii_whitespace)
        .filter(|t| !t.is_empty())
}

/// Show a token in an error message without trusting it to be text.
fn show(token: &[u8]) -> String {
    let shown: String = token
        .iter()
        .take(24)
        .flat_map(|&b| std::ascii::escape_default(b))
        .map(char::from)
        .collect();
    if token.len() > 24 {
        format!("{shown}...")
    } else {
        shown
    }
}

/// Read a DIMACS CNF formula with at most `limits.max_vars` variables and
/// `limits.max_clauses` clauses.
pub(crate) fn parse_formula(text: &[u8], limits: &Limits) -> Result<Formula, Rejection> {
    let fail = |line: usize, message: String| Err(Rejection::Formula { line, message });
    let mut header: Option<(usize, u64)> = None;
    let mut clauses: Vec<Vec<i32>> = Vec::new();
    let mut current: Vec<i32> = Vec::new();
    let mut last = 1;
    for (line, content) in content_lines(text, true) {
        last = line;
        if content[0] == b'p' {
            if header.is_some() {
                return fail(line, "second `p` header".into());
            }
            let t: Vec<&[u8]> = tokens(content).collect();
            let counts = match t.as_slice() {
                [b"p", b"cnf", v, c] => match (parse_num(v), parse_num(c)) {
                    (Some((false, v)), Some((false, c))) => Some((v, c)),
                    _ => None,
                },
                _ => None,
            };
            match counts {
                Some((v, _)) if v > limits.max_vars as u64 => {
                    return fail(
                        line,
                        format!("{v} variables exceeds the limit {}", limits.max_vars),
                    );
                }
                Some((v, c)) => header = Some((v as usize, c)),
                None => return fail(line, format!("malformed header `{}`", show(content))),
            }
            continue;
        }
        let Some((num_vars, _)) = header else {
            return fail(line, "clause before the `p cnf` header".into());
        };
        for token in tokens(content) {
            let Some((neg, mag)) = parse_num(token) else {
                return fail(line, format!("`{}` is not an integer", show(token)));
            };
            if mag == 0 {
                if clauses.len() >= limits.max_clauses {
                    return fail(line, format!("more than {} clauses", limits.max_clauses));
                }
                clauses.push(std::mem::take(&mut current));
            } else if mag > num_vars as u64 {
                return fail(
                    line,
                    format!("literal {} is outside {num_vars} variables", show(token)),
                );
            } else {
                let v = mag as i32; // mag <= max_vars <= 2^30
                current.push(if neg { -v } else { v });
            }
        }
    }
    let Some((num_vars, declared)) = header else {
        return fail(last, "no `p cnf` header".into());
    };
    if !current.is_empty() {
        return fail(last, "last clause has no terminating 0".into());
    }
    if clauses.len() as u64 != declared {
        return fail(
            last,
            format!(
                "header declares {declared} clauses, found {}",
                clauses.len()
            ),
        );
    }
    Ok(Formula { num_vars, clauses })
}

/// Where the proof reader is inside a step.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// Before a step's id.
    Id,
    /// After the id: `d`, or the first literal, or `0`.
    Head,
    /// Reading literals of an added clause.
    Lits,
    /// Reading hints.
    Hints,
    /// Reading ids of a deletion.
    Deleted,
}

/// Read an LRAT text proof whose literals stay within `limits.max_vars`
/// variables and which adds at most `limits.max_clauses` clauses.
pub(crate) fn parse_proof(text: &[u8], limits: &Limits) -> Result<Vec<Step>, Rejection> {
    let syntax = |line: usize, message: String| Err(Rejection::Syntax { line, message });
    let mut steps = Vec::new();
    let mut state = State::Id;
    let (mut id, mut lits, mut hints, mut ids) = (0u64, Vec::new(), Vec::new(), Vec::new());
    let mut adds = 0usize;
    let mut last = 1;
    for (line, content) in content_lines(text, false) {
        last = line;
        for token in tokens(content) {
            if state == State::Head && token == b"d" {
                state = State::Deleted;
                continue;
            }
            let Some((neg, mag)) = parse_num(token) else {
                return syntax(line, format!("unexpected token `{}`", show(token)));
            };
            match state {
                State::Id => {
                    if neg || mag == 0 {
                        return syntax(line, format!("`{}` is not a clause id", show(token)));
                    }
                    id = mag;
                    state = State::Head;
                }
                State::Head | State::Lits => {
                    if mag == 0 {
                        state = State::Hints;
                    } else if mag > limits.max_vars as u64 {
                        return Err(Rejection::VarOverLimit {
                            line,
                            literal: show(token),
                            limit: limits.max_vars,
                        });
                    } else {
                        let v = mag as i32;
                        lits.push(if neg { -v } else { v });
                        state = State::Lits;
                    }
                }
                State::Hints => {
                    if neg {
                        return Err(Rejection::RatHint { line });
                    }
                    if mag == 0 {
                        adds += 1;
                        if adds > limits.max_clauses {
                            return syntax(
                                line,
                                format!("more than {} added clauses", limits.max_clauses),
                            );
                        }
                        steps.push(Step::Add {
                            id,
                            lits: std::mem::take(&mut lits),
                            hints: std::mem::take(&mut hints),
                            line,
                        });
                        state = State::Id;
                    } else {
                        hints.push(mag);
                    }
                }
                State::Deleted => {
                    if neg {
                        return syntax(line, format!("`{}` is not a clause id", show(token)));
                    }
                    if mag == 0 {
                        steps.push(Step::Delete {
                            id,
                            ids: std::mem::take(&mut ids),
                            line,
                        });
                        state = State::Id;
                    } else {
                        ids.push(mag);
                    }
                }
            }
        }
    }
    if state != State::Id {
        return Err(Rejection::Truncated { line: last });
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lim() -> Limits {
        Limits::default()
    }

    #[test]
    fn integer_tokens_are_strict() {
        assert_eq!(parse_num(b"0"), Some((false, 0)));
        assert_eq!(parse_num(b"-7"), Some((true, 7)));
        assert_eq!(parse_num(b"18446744073709551615"), Some((false, u64::MAX)));
        for bad in [
            &b""[..],
            b"-",
            b"+1",
            b"-0",
            b"00",
            b"01",
            b"-01",
            b"--1",
            b"1-",
            b"1.0",
            b"0x1",
            b"18446744073709551616",
            b"99999999999999999999999",
            "\u{661}".as_bytes(),
            b"\xff",
        ] {
            assert_eq!(parse_num(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn formula_reads() {
        let f = parse_formula(b"c x\np cnf 3 2\n1 -3 0 2\n3 -1 0\r\n%\njunk\n", &lim()).unwrap();
        assert_eq!(f.num_vars, 3);
        assert_eq!(f.clauses, vec![vec![1, -3], vec![2, 3, -1]]);
    }

    #[test]
    fn formula_errors_say_where() {
        let msg = |t: &[u8]| match parse_formula(t, &lim()).unwrap_err() {
            Rejection::Formula { message, .. } => message,
            other => panic!("{other:?}"),
        };
        assert!(msg(b"p cnf 1 0\np cnf 1 0\n").contains("second"));
        assert!(msg(b"p cnf 1048577 0\n").contains("limit"));
        assert!(msg(b"p cnf x 0\n").contains("malformed"));
        assert!(msg(b"p cnf -1 0\n").contains("malformed"));
        assert!(msg(b"p dnf 1 0\n").contains("malformed"));
        assert!(msg(b"1 0\n").contains("before"));
        assert!(msg(b"p cnf 1 1\nq 0\n").contains("not an integer"));
        assert!(msg(b"p cnf 1 1\n2 0\n").contains("outside"));
        assert!(msg(b"p cnf 1 1\n-9223372036854775808 0\n").contains("outside"));
        assert!(msg(b"p cnf 1 1\n-0 1 0\n").contains("not an integer"));
        assert!(msg(b"").contains("no `p cnf`"));
        assert!(msg(b"p cnf 1 1\n1\n").contains("terminating"));
        assert!(msg(b"p cnf 1 2\n1 0\n").contains("declares 2"));
        assert!(msg(b"p cnf 1 1\n\xff\xfe 0\n").contains("\\xff"));
        let tight = Limits {
            max_clauses: 1,
            ..lim()
        };
        assert!(matches!(
            parse_formula(b"p cnf 1 2\n1 0\n1 0\n", &tight),
            Err(Rejection::Formula { line: 3, .. })
        ));
    }

    #[test]
    fn proof_reads_add_and_delete() {
        let steps = parse_proof(b"c hi\n5 1 -2 0 1\n 2 0\n6 0 5 0\n6 d 1 2 0\n", &lim()).unwrap();
        assert_eq!(steps.len(), 3);
        assert_eq!(
            steps[0],
            Step::Add {
                id: 5,
                lits: vec![1, -2],
                hints: vec![1, 2],
                line: 3
            }
        );
        assert_eq!(
            steps[1],
            Step::Add {
                id: 6,
                lits: vec![],
                hints: vec![5],
                line: 4
            }
        );
        assert_eq!(
            steps[2],
            Step::Delete {
                id: 6,
                ids: vec![1, 2],
                line: 5
            }
        );
        assert_eq!(parse_proof(b"", &lim()).unwrap(), vec![]);
        assert_eq!(
            parse_proof(b"7 d 0\n", &lim()).unwrap(),
            vec![Step::Delete {
                id: 7,
                ids: vec![],
                line: 1
            }]
        );
    }

    #[test]
    fn proof_errors() {
        let syn = |t: &[u8]| match parse_proof(t, &lim()).unwrap_err() {
            Rejection::Syntax { message, .. } => message,
            other => panic!("{other:?}"),
        };
        assert!(syn(b"0 1 0 0\n").contains("clause id"));
        assert!(syn(b"-3 1 0 0\n").contains("clause id"));
        assert!(syn(b"x 1 0 0\n").contains("unexpected token"));
        assert!(syn(b"5 d x 0\n").contains("unexpected token"));
        assert!(syn(b"5 1 d 0 0\n").contains("unexpected token"));
        assert!(syn(b"5 1 0 d 0\n").contains("unexpected token"));
        assert!(syn(b"5 d -1 0\n").contains("clause id"));
        assert!(syn(b"5 d d 0\n").contains("unexpected token"));
        assert!(syn(b"5 \xff\xfe 0 0\n").contains("\\xff"));
        let tight = Limits {
            max_clauses: 1,
            ..lim()
        };
        assert!(matches!(
            parse_proof(b"5 0 0\n6 0 0\n", &tight),
            Err(Rejection::Syntax { line: 2, .. })
        ));
        assert_eq!(
            parse_proof(b"5 1 0 -1 0\n", &lim()),
            Err(Rejection::RatHint { line: 1 })
        );
        assert!(matches!(
            parse_proof(b"5 1048577 0 0\n", &lim()),
            Err(Rejection::VarOverLimit {
                line: 1,
                limit: 1_048_576,
                ..
            })
        ));
        for cut in [
            &b"5"[..],
            b"5 1",
            b"5 1 0",
            b"5 1 0 1",
            b"5 d",
            b"5 d 1",
            b"1 0 0\n6 d 1 2",
        ] {
            assert!(
                matches!(parse_proof(cut, &lim()), Err(Rejection::Truncated { .. })),
                "{cut:?}"
            );
        }
    }
}
