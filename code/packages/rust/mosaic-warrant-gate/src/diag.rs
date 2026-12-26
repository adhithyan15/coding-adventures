//! Diagnostics: one stable code per kind of failure, a position, and where a
//! name was probably meant, the name it was probably meant to be.
//!
//! ```text
//!   src/Button.warrant:141:44: MOS-C101 unknown name: `#buton` is in the
//!   contract but the component does not declare it; did you mean `#button`?
//! ```

use std::collections::BTreeMap;
use std::fmt;

/// The UI95 section 4.4 codes. `C100` is this tool's addition for an input it
/// could not read or understand: an unreadable file must never look like a
/// component that conforms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Code {
    /// A file is missing, unreadable, too large, not UTF-8 or does not parse.
    C100,
    /// Unknown name: in the contract, not in the component.
    C101,
    /// Uncovered name: in the component, not in the contract.
    C102,
    /// Uncovered roster: the component declares a whole kind the contract lacks.
    C103,
    /// A slot's type or order differs.
    C104,
    /// A v1 stand-in differs from its `--| [VER04aa]` line (interim).
    C105,
    /// A text twin differs from its bytes (interim).
    C106,
    /// The prelude differs from the kernel's copy.
    C107,
    /// The stories differ from the `.stories.json`.
    C108,
    /// A checklist row of UI95 section 3 is missing.
    C109,
    /// An export has no contract and is not listed in `missing`.
    C110,
    /// `missing` grew, or lists a component that has a contract.
    C111,
}

impl Code {
    /// Every code, for the registry test.
    pub const ALL: [Code; 12] = [
        Code::C100,
        Code::C101,
        Code::C102,
        Code::C103,
        Code::C104,
        Code::C105,
        Code::C106,
        Code::C107,
        Code::C108,
        Code::C109,
        Code::C110,
        Code::C111,
    ];

    /// The printed form, `MOS-C101`.
    pub fn name(self) -> &'static str {
        match self {
            Code::C100 => "MOS-C100",
            Code::C101 => "MOS-C101",
            Code::C102 => "MOS-C102",
            Code::C103 => "MOS-C103",
            Code::C104 => "MOS-C104",
            Code::C105 => "MOS-C105",
            Code::C106 => "MOS-C106",
            Code::C107 => "MOS-C107",
            Code::C108 => "MOS-C108",
            Code::C109 => "MOS-C109",
            Code::C110 => "MOS-C110",
            Code::C111 => "MOS-C111",
        }
    }
}

/// One finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: Code,
    /// Path as the caller named it.
    pub file: String,
    /// 1-based; 0 when the finding is about the whole file.
    pub line: usize,
    pub column: usize,
    pub message: String,
}

/// Longest message or path kept, in bytes: diagnostics quote what an author
/// wrote, and that can be any size.
const MAX_MESSAGE_BYTES: usize = 600;

/// Only printable ASCII is passed through. Everything else is escaped, so that
/// hostile text (a newline, an escape sequence, a right-to-left override, a
/// line separator, a zero-width space) can neither drive a terminal nor forge
/// a line of output such as a CI workflow command.
fn printable(raw: &str) -> String {
    let mut text = String::new();
    for c in raw.chars() {
        if (' '..='~').contains(&c) {
            text.push(c);
        } else {
            text.extend(c.escape_default());
        }
        if text.len() > MAX_MESSAGE_BYTES {
            text.push_str("...");
            break;
        }
    }
    text
}

impl Diagnostic {
    pub fn new(code: Code, file: &str, line: usize, column: usize, message: &str) -> Self {
        Self {
            code,
            file: printable(file),
            line,
            column,
            message: printable(message),
        }
    }

    /// A finding about a file as a whole.
    pub fn file(code: Code, file: &str, message: &str) -> Self {
        Self::new(code, file, 0, 0, message)
    }
}

/// Most findings reported for one file.
pub const MAX_PER_FILE: usize = 50;

/// Keep the first [`MAX_PER_FILE`] findings of each file, then one line saying
/// how many more there were. Applied once, where a result leaves the library.
pub fn cap(diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut kept = Vec::new();
    let mut dropped: Vec<(String, Code)> = Vec::new();
    for d in diagnostics {
        let count = seen.entry(d.file.clone()).or_default();
        *count += 1;
        if *count <= MAX_PER_FILE {
            kept.push(d);
        } else if *count == MAX_PER_FILE + 1 {
            dropped.push((d.file, d.code));
        }
    }
    for (file, code) in dropped {
        let more = seen[&file] - MAX_PER_FILE;
        kept.push(Diagnostic {
            code,
            message: format!("and {more} more findings in this file"),
            file,
            line: 0,
            column: 0,
        });
    }
    kept
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}: {} {}",
            self.file,
            self.line,
            self.column,
            self.code.name(),
            self.message
        )
    }
}

/// Longest name a suggestion is sought for. A cap keeps the edit-distance
/// table small however long the hostile input is.
const MAX_SUGGESTED_FROM: usize = 64;

/// Most candidates a suggestion is sought among. Beyond this the work is
/// quadratic in what an author wrote, so no suggestion is made.
const MAX_CANDIDATES: usize = 200;

/// "; did you mean `x`?" for the candidate within `max(1, len / 3)` edits of
/// `word`, or nothing. A swap of two neighbours counts as one edit.
pub fn suggest<S: AsRef<str>>(word: &str, candidates: &[S]) -> String {
    let written: Vec<char> = word.chars().take(MAX_SUGGESTED_FROM + 1).collect();
    if written.len() > MAX_SUGGESTED_FROM || candidates.len() > MAX_CANDIDATES {
        return String::new();
    }
    let allowed = (written.len() / 3).max(1);
    candidates
        .iter()
        .map(|c| (distance(&written, c.as_ref()), c.as_ref()))
        .filter(|(edits, c)| *edits <= allowed && *c != word)
        .min_by_key(|(edits, _)| *edits)
        .map(|(_, c)| format!("; did you mean `{c}`?"))
        .unwrap_or_default()
}

/// Optimal string alignment distance, three rows of the usual table.
fn distance(a: &[char], b: &str) -> usize {
    let b: Vec<char> = b.chars().take(MAX_SUGGESTED_FROM * 2).collect();
    let mut before_last = vec![0; b.len() + 1];
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let substitute = last[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            row[j] = substitute.min(last[j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(before_last[j - 2] + 1);
            }
        }
        before_last = std::mem::replace(&mut last, row);
    }
    last[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_its_own_name_and_the_registry_is_exhaustive() {
        let names: std::collections::BTreeSet<_> = Code::ALL.iter().map(|c| c.name()).collect();
        assert_eq!(names.len(), Code::ALL.len());
        for (i, code) in Code::ALL.iter().enumerate() {
            // Exhaustive on purpose: a new variant does not compile until listed.
            let index = match code {
                Code::C100 => 0,
                Code::C101 => 1,
                Code::C102 => 2,
                Code::C103 => 3,
                Code::C104 => 4,
                Code::C105 => 5,
                Code::C106 => 6,
                Code::C107 => 7,
                Code::C108 => 8,
                Code::C109 => 9,
                Code::C110 => 10,
                Code::C111 => 11,
            };
            assert_eq!(index, i);
            assert_eq!(code.name(), format!("MOS-C1{i:02}"));
        }
    }

    #[test]
    fn a_diagnostic_prints_one_bounded_line_with_controls_escaped() {
        let d = Diagnostic::new(Code::C101, "a.warrant", 3, 4, "bad\n\u{1b}[31m");
        assert_eq!(d.to_string(), "a.warrant:3:4: MOS-C101 bad\\n\\u{1b}[31m");
        let long = Diagnostic::file(Code::C100, "f", &"x".repeat(10_000));
        assert!(long.message.len() < 700);
    }

    #[test]
    fn suggestions_are_close_names_only() {
        let pool = ["#button", "#accordion"];
        assert_eq!(suggest("#buton", &pool), "; did you mean `#button`?");
        assert_eq!(suggest("#zzzzzz", &pool), "");
        assert_eq!(suggest(&"b".repeat(1000), &pool), "");
        assert_eq!(suggest("#button", &pool), "");
    }
}
