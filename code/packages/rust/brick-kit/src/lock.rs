//! # `bricks.lock`: what a chip pins (ING05 section 2.5)
//!
//! A chip that uses a validated brick does not copy the brick's proofs; it **cites** them. The
//! citation is a committed text file, `bricks.lock`, with one line per brick instance the chip
//! instantiates in module form:
//!
//! ```text
//! brick regfile v1 params read_ports=1;regs=16;width=4;write_ports=2 module regfile_16x4_r1w2 module-sha hnlf-sha256:2048... claim-sha sha256:9c1e... relies gate/brick/regfile/readports1regs16width4writeports2/miter,...
//! ```
//!
//! Read it as a sentence: "*the chip's module `regfile_16x4_r1w2`, whose netlist digest is
//! `2048...`, is brick `regfile` v1 at these params; the brick's claim has digest `9c1e...`; the
//! chip relies on these obligations.*" The lock pins the **claim digest**, not the brick's whole
//! receipt file, so an unrelated edit to another parameter set of the same brick does not
//! invalidate the chip.
//!
//! The line has the shape of a citation (a key, a module, its digest, the claim digest, what
//! is relied on), so it is read and written by the **same grammar as a `brick-cite` line**,
//! [`hw_proof::brick::CiteLine`] with the verb `brick` instead of `brick-cite`. That is not
//! a convenience: it means a line the lock accepts is a line the receipt readers accept, and the
//! step that turns a lock line into a `brick-cite` row is changing one word.
//!
//! ## The file is untrusted text
//!
//! A lock arrives from a repository: a pull request can contain anything. [`parse_lock`] is
//! therefore strict and total (a verdict, never a panic):
//!
//! * UTF-8, at most [`MAX_LOCK_BYTES`], at most [`MAX_LOCK_LINES`] lines, non-empty;
//! * every line ends in `\n`; no `\r`, no blank line, no comment, no tab, no double space
//!   (each word is printable ASCII, exactly one space between words);
//! * each line is 13 words in the order above, every part passing the grammar of
//!   `hw_proof::brick`, and the module a netlist identifier (`[A-Za-z_][A-Za-z0-9_]*`);
//! * lines are **strictly ascending** by `(name, version, params)`: no key twice, and a
//!   canonical order so two people editing the lock do not reorder each other's lines;
//! * a module name appears on **one** line only (one module cannot be two bricks).
//!
//! ```
//! use brick_kit::lock::parse_lock;
//!
//! let sha = "0".repeat(64);
//! let line = format!(
//!     "brick ripple-adder v1 params width=4 module adder4 module-sha hnlf-sha256:{sha} \
//!      claim-sha sha256:{sha} relies gate/brick/ripple-adder/width4/miter\n"
//! );
//! let lock = parse_lock(line.as_bytes()).unwrap();
//! assert_eq!(lock.lines()[0].module, "adder4");
//! // Writing it back gives the same bytes.
//! assert_eq!(lock.render().unwrap(), line);
//! // A missing newline, a CRLF or a stray space is refused.
//! assert!(parse_lock(line.trim_end().as_bytes()).is_err());
//! assert!(parse_lock(line.replace('\n', "\r\n").as_bytes()).is_err());
//! assert!(parse_lock(line.replace("v1 ", "v1  ").as_bytes()).is_err());
//! ```

use crate::names::module_name_grammar;
use hw_proof::brick::{BrickError, CiteLine};
use std::collections::BTreeSet;
use std::fmt;

/// The verb of a lock line. (A citation in a receipt says `brick-cite`.)
pub const VERB: &str = "brick";

/// The most bytes a lock may hold.
pub const MAX_LOCK_BYTES: usize = 1 << 20;

/// The most lines a lock may hold.
pub const MAX_LOCK_LINES: usize = 256;

/// Why a lock is refused. A line number is 1-based.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockError {
    /// The file as a whole is unacceptable: not UTF-8, empty, too big, no final newline.
    File(&'static str),
    /// A line is not a lock line (the line number, the grammar's refusal).
    Line(usize, BrickError),
    /// Line `n` is not strictly after line `n - 1` by `(name, version, params)`: an out-of-order
    /// line or a key twice.
    Order(usize),
    /// A module name is used on line `n` and on an earlier line.
    DuplicateModule(usize),
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LockError::File(m) => write!(f, "bricks.lock: {m}"),
            LockError::Line(n, e) => write!(f, "bricks.lock line {n}: {e}"),
            LockError::Order(n) => write!(
                f,
                "bricks.lock line {n}: lines are strictly ascending by (name, version, params)"
            ),
            LockError::DuplicateModule(n) => {
                write!(
                    f,
                    "bricks.lock line {n}: the module is cited on an earlier line"
                )
            }
        }
    }
}

impl std::error::Error for LockError {}

/// A validated lock: 1 to [`MAX_LOCK_LINES`] lines in canonical order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    lines: Vec<CiteLine>,
}

impl Lock {
    /// A lock from lines already in memory (a builder writing a new lock). The same rules as
    /// [`parse_lock`]: every line must render (so pass the grammar), in strictly ascending
    /// order, with distinct modules.
    pub fn new(lines: Vec<CiteLine>) -> Result<Lock, LockError> {
        if lines.is_empty() {
            return Err(LockError::File("a lock holds at least one line"));
        }
        if lines.len() > MAX_LOCK_LINES {
            return Err(LockError::File("a lock holds at most 256 lines"));
        }
        let mut modules: BTreeSet<&str> = BTreeSet::new();
        for (i, l) in lines.iter().enumerate() {
            l.render_with_verb(VERB)
                .map_err(|e| LockError::Line(i + 1, e))?;
            module_name_grammar(&l.module).map_err(|e| LockError::Line(i + 1, e))?;
            if i > 0 && key_of(&lines[i - 1]) >= key_of(l) {
                return Err(LockError::Order(i + 1));
            }
            if !modules.insert(&l.module) {
                return Err(LockError::DuplicateModule(i + 1));
            }
        }
        Ok(Lock { lines })
    }

    /// The lines, in file order.
    pub fn lines(&self) -> &[CiteLine] {
        &self.lines
    }

    /// The lock file text: each line rendered under the verb `brick`, each followed by `\n`.
    pub fn render(&self) -> Result<String, BrickError> {
        let mut out = String::new();
        for l in &self.lines {
            out.push_str(&l.render_with_verb(VERB)?);
            out.push('\n');
        }
        Ok(out)
    }

    /// The `brick-cite` lines a chip receipt gets for this lock (step 3 of ING05 2.5): the same
    /// fields under the verb `brick-cite`, ready for `hw_proof::brick::with_lines`.
    pub fn cite_lines(&self) -> Result<Vec<String>, BrickError> {
        self.lines.iter().map(CiteLine::render).collect()
    }
}

fn key_of(c: &CiteLine) -> (&str, u32, &str) {
    (&c.name, c.version, &c.params)
}

/// Read a `bricks.lock`. See the module docs for what is refused.
pub fn parse_lock(bytes: &[u8]) -> Result<Lock, LockError> {
    if bytes.is_empty() {
        return Err(LockError::File("the file is empty"));
    }
    if bytes.len() > MAX_LOCK_BYTES {
        return Err(LockError::File("the file is larger than 1 MiB"));
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Err(LockError::File("the file is not UTF-8"));
    };
    let Some(body) = text.strip_suffix('\n') else {
        return Err(LockError::File("the file ends with a newline"));
    };
    // Count before parsing, so a hostile file of a million lines costs one pass.
    if body.bytes().filter(|&b| b == b'\n').count() >= MAX_LOCK_LINES {
        return Err(LockError::File("a lock holds at most 256 lines"));
    }
    let mut lines = Vec::new();
    for (i, raw) in body.split('\n').enumerate() {
        let parsed = CiteLine::parse_with_verb(raw, VERB).map_err(|e| LockError::Line(i + 1, e))?;
        lines.push(parsed);
    }
    Lock::new(lines)
}
