//! # Reading the two inputs: a DIMACS formula and an LRAT proof
//!
//! The **formula** reader is written for `lrat-check` alone, as a single pass
//! over the bytes with its own tokenizer and grammar: a different design from
//! `drat-check`'s, and deliberately *stricter* than it in places (below). The
//! **LRAT proof** reader keeps a line-oriented filter (blank and `c` lines
//! dropped, then white-space tokens), the same shape as `drat-check`'s proof
//! reader, so only the formula reader is a different design. Two readers of
//! different design are what let a differential test of the formula text mean
//! something (VER11 section 8.3).
//!
//! **Remaining limit.** Independent readers do not make the *text* independent:
//! in `hw-proof` both checkers are handed the same formula text, produced by
//! `cdcl_sat::write_dimacs`, an untrusted serializer. If that serializer wrote
//! a different formula than the one the row meant, both checkers would agree
//! about the wrong formula. That input is common to both.
//!
//! The input is **bytes**, not `&str`, so a file that is not UTF-8 is an
//! ordinary syntax error here, not a decision made by the caller's conversion.
//!
//! ## Tokens
//!
//! A token is a maximal run of bytes that are not white space. **White space
//! is exactly four bytes: space, tab, CR, LF.** Vertical tab and form feed are
//! *not* white space here: they stay inside a token, which then is not an
//! integer and is rejected. (A reader with a wider white-space set accepts
//! `1<FF>2 0` as two literals; this one refuses to guess.) An integer token
//! must match `-?(0|[1-9][0-9]*)` and nothing else: no `+`, no `-0`, no
//! leading zeros, no non-ASCII digits. A number that overflows 64 bits is not
//! an integer.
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
//! * The `p cnf V C` header is the **first non-comment content** and sits on
//!   one line with nothing after it on that line.
//! * A comment is a line whose first token starts with `c`. Comments are
//!   allowed **only before the header and between complete clauses**. One
//!   inside an unterminated clause is a syntax error.
//! * Literals stay within `1..=V`; every clause ends in `0`; there are
//!   **exactly** `C` clauses.
//! * There is **no `%` convention**: SATLIB's `%` / `0` trailer is rejected
//!   (as any other non-integer token).
//!
//! ## The proof: LRAT text
//!
//! ```text
//!   5 1 0 1 2 0      add clause 5 = (x1); hints 1, 2
//!   6 0 5 3 4 0      add clause 6 = the empty clause; hints 5, 3, 4
//! ```
//!
//! Deletion is `id d ids 0`, for example `6 d 1 2 0`. A step is
//! `id lits 0 hints 0` (add) or `id d ids 0` (delete). Steps may
//! span lines; ending inside one is **truncated**. Lines starting with `c`
//! are comments. A **negative hint** is the RAT extension: it is refused with
//! its own error rather than misread. The number of deletion entries is
//! capped (a hostile file cannot carry unbounded no-op `d 0` lines).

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

/// The four bytes that separate tokens. Notably *not* `\x0b` or `\x0c`.
fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

/// The non-blank lines of `text` (the proof): `(1-based line number, trimmed
/// bytes)`. `c` comment lines are kept here; `parse_proof` skips one between
/// steps and rejects one inside a step (as the formula reader does).
fn content_lines(text: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    text.split(|&b| b == b'\n')
        .enumerate()
        .map(|(i, l)| {
            let start = l.iter().position(|&b| !is_ws(b)).unwrap_or(l.len());
            let end = l.iter().rposition(|&b| !is_ws(b)).map_or(start, |e| e + 1);
            (i + 1, &l[start..end])
        })
        .filter(|(_, l)| !l.is_empty())
}

fn tokens(line: &[u8]) -> impl Iterator<Item = &[u8]> {
    line.split(|&b| is_ws(b)).filter(|t| !t.is_empty())
}

/// One token of the formula text, with where it sits.
struct Tok<'a> {
    bytes: &'a [u8],
    line: usize,
    /// No other token precedes it on its line.
    first_on_line: bool,
}

impl Tok<'_> {
    /// A token that begins a line and begins with `c` opens a comment line.
    fn opens_comment(&self) -> bool {
        self.first_on_line && self.bytes[0] == b'c'
    }
}

/// A single-pass tokenizer over the formula bytes.
struct Lexer<'a> {
    text: &'a [u8],
    pos: usize,
    line: usize,
    line_has_token: bool,
}

impl<'a> Lexer<'a> {
    fn new(text: &'a [u8]) -> Self {
        Lexer {
            text,
            pos: 0,
            line: 1,
            line_has_token: false,
        }
    }

    /// The next token, or `None` at the end of the input.
    fn next_token(&mut self) -> Option<Tok<'a>> {
        while let Some(&b) = self.text.get(self.pos) {
            if !is_ws(b) {
                break;
            }
            if b == b'\n' {
                self.line += 1;
                self.line_has_token = false;
            }
            self.pos += 1;
        }
        let start = self.pos;
        if start >= self.text.len() {
            return None;
        }
        while self.text.get(self.pos).is_some_and(|&b| !is_ws(b)) {
            self.pos += 1;
        }
        let first_on_line = !self.line_has_token;
        self.line_has_token = true;
        Some(Tok {
            bytes: &self.text[start..self.pos],
            line: self.line,
            first_on_line,
        })
    }

    /// Discard the rest of the current line (the newline itself is left to
    /// the next call, which counts it).
    fn skip_line(&mut self) {
        while self.text.get(self.pos).is_some_and(|&b| b != b'\n') {
            self.pos += 1;
        }
    }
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
/// `limits.max_clauses` clauses, in one pass.
pub(crate) fn parse_formula(text: &[u8], limits: &Limits) -> Result<Formula, Rejection> {
    let bad = |line: usize, message: String| Rejection::Formula { line, message };
    let mut lx = Lexer::new(text);

    // The header: the first thing that is not a comment line.
    let p = loop {
        match lx.next_token() {
            None => return Err(bad(lx.line, "no `p cnf V C` header".into())),
            Some(t) if t.opens_comment() => lx.skip_line(),
            Some(t) => break t,
        }
    };
    if p.bytes != b"p" {
        return Err(bad(
            p.line,
            format!(
                "the `p cnf V C` header must come first, found `{}`",
                show(p.bytes)
            ),
        ));
    }
    let header_line = p.line;
    let mut field = |what: &str| match lx.next_token() {
        Some(t) if t.line == header_line => Ok(t.bytes),
        _ => Err(bad(header_line, format!("header lacks {what}"))),
    };
    if field("`cnf`")? != b"cnf" {
        return Err(bad(header_line, "header is not `p cnf V C`".into()));
    }
    let (vars_tok, count_tok) = (field("a variable count")?, field("a clause count")?);
    let (Some((false, vars)), Some((false, declared))) =
        (parse_num(vars_tok), parse_num(count_tok))
    else {
        return Err(bad(header_line, "header counts are not naturals".into()));
    };
    if vars > limits.max_vars as u64 {
        return Err(bad(
            header_line,
            format!("{vars} variables exceeds the limit {}", limits.max_vars),
        ));
    }
    if declared > limits.max_clauses as u64 {
        return Err(bad(
            header_line,
            format!(
                "{declared} clauses exceeds the limit {}",
                limits.max_clauses
            ),
        ));
    }

    // The body: integers, `0` closes a clause.
    let mut clauses: Vec<Vec<i32>> = Vec::with_capacity((declared as usize).min(1 << 16));
    let mut open: Vec<i32> = Vec::new();
    while let Some(t) = lx.next_token() {
        if t.line == header_line {
            return Err(bad(t.line, "extra content after the header".into()));
        }
        if t.opens_comment() {
            if !open.is_empty() {
                return Err(bad(
                    t.line,
                    "a comment inside an unterminated clause".into(),
                ));
            }
            lx.skip_line();
            continue;
        }
        let Some((neg, mag)) = parse_num(t.bytes) else {
            let why = match t.bytes[0] {
                b'%' => "the `%` end marker is not accepted",
                b'p' => "a second header",
                _ => "not an integer",
            };
            return Err(bad(t.line, format!("`{}`: {why}", show(t.bytes))));
        };
        if mag == 0 {
            if clauses.len() as u64 >= declared {
                return Err(bad(
                    t.line,
                    format!("more than the declared {declared} clauses"),
                ));
            }
            clauses.push(std::mem::take(&mut open));
        } else if mag > vars {
            return Err(bad(
                t.line,
                format!("literal {} is outside 1..={vars}", show(t.bytes)),
            ));
        } else {
            let v = mag as i32; // mag <= max_vars <= 2^30
            open.push(if neg { -v } else { v });
        }
    }
    if !open.is_empty() {
        return Err(bad(lx.line, "the last clause has no terminating 0".into()));
    }
    if clauses.len() as u64 != declared {
        return Err(bad(
            lx.line,
            format!(
                "header declares {declared} clauses, the text has {}",
                clauses.len()
            ),
        ));
    }
    Ok(Formula {
        num_vars: vars as usize,
        clauses,
    })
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
    // Entries of deletion lines: every id on a `d` line, plus one `0`
    // terminator per `d` line. A valid proof deletes each clause once, so the
    // ids alone number at most formula + added clauses; with one deletion per
    // line each costs two entries (id and terminator), so a proof of that
    // shape gets only `max_clauses` deletions. That is the real bound: it
    // is what the cap allows, it stops hostile `d 0` spam, and the in-repo
    // producer batches its deletions.
    let mut deletion_entries = 0usize;
    let max_deletion_entries = limits.max_clauses.saturating_mul(2);
    let mut last = 1;
    for (line, content) in content_lines(text) {
        if content[0] == b'c' {
            // A comment is only allowed between steps. Inside one it could
            // hide the middle of a clause from one reader and not another.
            // (`cdcl-sat`'s LRAT writer never emits a comment at all.)
            if state != State::Id {
                return syntax(line, "comment inside a proof step".to_string());
            }
            continue;
        }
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
                    deletion_entries += 1;
                    if deletion_entries > max_deletion_entries {
                        return syntax(
                            line,
                            format!("more than {max_deletion_entries} deletion entries"),
                        );
                    }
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
        let f = parse_formula(b"c x\np cnf 3 2\n1 -3 0 2\n3 -1 0\r\nc tail\n", &lim()).unwrap();
        assert_eq!(f.num_vars, 3);
        assert_eq!(f.clauses, vec![vec![1, -3], vec![2, 3, -1]]);
        // a comment between complete clauses, even on the line of a closed one
        let g = parse_formula(b"p cnf 2 2\n1 0\nc mid\n2 0\n", &lim()).unwrap();
        assert_eq!(g.clauses, vec![vec![1], vec![2]]);
        // an empty clause and zero variables are fine
        assert_eq!(
            parse_formula(b"p cnf 0 1\n0\n", &lim()).unwrap().clauses,
            vec![vec![]]
        );
    }

    #[test]
    fn formula_is_stricter_than_the_usual_dimacs_conventions() {
        let msg = |t: &[u8]| match parse_formula(t, &lim()).unwrap_err() {
            Rejection::Formula { message, .. } => message,
            other => panic!("{other:?}"),
        };
        // no `%` trailer
        assert!(msg(b"p cnf 1 1\n1 0\n%\n0\n").contains("`%`"));
        // a comment inside an unterminated clause
        assert!(msg(b"p cnf 2 1\n1\nc oops\n2 0\n").contains("unterminated"));
        // the header is the first non-comment content
        assert!(msg(b"1 0\np cnf 1 1\n").contains("must come first"));
        // ...alone on its line
        assert!(msg(b"p cnf 1 1 1 0\n").contains("extra content"));
        assert!(msg(b"p cnf 1 1 c x\n1 0\n").contains("extra content"));
        // form feed and vertical tab are not white space
        assert!(msg(b"p cnf 2 1\n1\x0c2 0\n").contains("not an integer"));
        assert!(msg(b"p cnf 2 1\n1\x0b2 0\n").contains("not an integer"));
        // a `c` that does not start a line is not a comment
        assert!(msg(b"p cnf 1 1\n1 c 0\n").contains("not an integer"));
    }

    #[test]
    fn formula_errors_say_where() {
        let msg = |t: &[u8]| match parse_formula(t, &lim()).unwrap_err() {
            Rejection::Formula { message, .. } => message,
            other => panic!("{other:?}"),
        };
        assert!(msg(b"p cnf 1 0\np cnf 1 0\n").contains("second header"));
        assert!(msg(b"p cnf 1048577 0\n").contains("limit"));
        assert!(msg(b"p cnf 1 16777217\n").contains("limit"));
        assert!(msg(b"p cnf x 0\n").contains("naturals"));
        assert!(msg(b"p cnf -1 0\n").contains("naturals"));
        assert!(msg(b"p dnf 1 0\n").contains("not `p cnf"));
        assert!(msg(b"p cnf 1\n0\n").contains("lacks a clause count"));
        assert!(msg(b"p\n").contains("lacks"));
        assert!(msg(b"1 0\n").contains("must come first"));
        assert!(msg(b"p cnf 1 1\nq 0\n").contains("not an integer"));
        assert!(msg(b"p cnf 1 1\n2 0\n").contains("outside"));
        assert!(msg(b"p cnf 1 1\n-9223372036854775808 0\n").contains("outside"));
        assert!(msg(b"p cnf 1 1\n-0 1 0\n").contains("not an integer"));
        assert!(msg(b"").contains("no `p cnf"));
        assert!(msg(b"c only a comment\n").contains("no `p cnf"));
        assert!(msg(b"p cnf 1 1\n1\n").contains("terminating"));
        assert!(msg(b"p cnf 1 2\n1 0\n").contains("declares 2"));
        assert!(msg(b"p cnf 1 1\n1 0\n1 0\n").contains("more than the declared 1"));
        assert!(msg(b"p cnf 1 1\n\xff\xfe 0\n").contains("\\xff"));
        let tight = Limits {
            max_clauses: 1,
            ..lim()
        };
        assert!(matches!(
            parse_formula(b"p cnf 1 2\n1 0\n1 0\n", &tight),
            Err(Rejection::Formula { line: 1, .. })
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
        // deletion entries are capped at twice max_clauses
        let two = Limits {
            max_clauses: 1,
            ..lim()
        };
        assert!(parse_proof(b"5 d 0\n", &two).is_ok());
        assert!(matches!(
            parse_proof(b"5 d 1 0\n5 d 0\n", &two),
            Err(Rejection::Syntax { line: 2, .. })
        ));
        // a comment between steps is skipped; inside a step it is refused,
        // wherever in the step it falls (after id, literals, hints, `d` ids)
        assert!(parse_proof(b"c hi\n5 1 0 1 0\nc mid\n6 d 5 0\nc end\n", &lim()).is_ok());
        for (text, at) in [
            (&b"5\nc x\n1 0 1 0\n"[..], 2),
            (b"5 1\nc x\n0 1 0\n", 2),
            (b"5 1 0\nc x\n1 0\n", 2),
            (b"5 d 1\nc x\n0\n", 2),
        ] {
            assert_eq!(
                syn(text),
                "comment inside a proof step",
                "{}",
                String::from_utf8_lossy(text)
            );
            assert!(matches!(
                parse_proof(text, &lim()),
                Err(Rejection::Syntax { line, .. }) if line == at
            ));
        }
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
