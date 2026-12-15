//! # Reading the receipts back (VER18 sections 8.2 and 8.8, #20808)
//!
//! A claim manifest is only a *translation* of the receipts a chip client wrote, and a
//! translation can be edited consistently: change a row's domain, its method, its case count
//! and its rung together and every per-row check passes. This module is what closes that gap.
//! It takes the receipt files the **caller pinned** (the ones `check` and `check-cpu` just
//! regenerated; the manifest never chooses a file), requires the manifest to list exactly those,
//! checks their SHA-256, parses every receipt line, and requires the manifest's rows to be every
//! row of those receipts, each **exactly** what its own receipt line says.
//!
//! The parser here is written independently of the chip client's (`ingot4-proofs/src/evidence.rs`)
//! on purpose: two readers of the same text that must agree catch a bug in either. It is strict
//! (every field, in order, a restricted token charset, one spelling of a number) and bounded
//! (line length, row count).
//!
//! ## Bricks (ING05 2.4 and 2.5, K1b)
//!
//! A receipt of chip token `brick` holds the rows of brick claims (each row ends with the brick
//! trailer) and one `brick-claim` line per claim; a chip receipt may hold `brick-cite` lines.
//! [`parse_receipt_full`] reads all three line shapes and [`cross_check`] holds a chip manifest
//! to them: a pinned receipt of another chip is refused **unless** its chip token is `brick` and
//! a `brick-cite` of the manifest's own chip receipts reaches it. A brick receipt contributes to
//! the manifest only the rows its citations rely on, and every citation is re-derived here (the
//! `claim-sha` is recomputed from the receipt text, the required obligations are checked) with
//! code written separately from `hw-proof`'s `brick` module.
//!
//! ```text
//!   manifest row                receipt line it must equal
//!   ------------------------    --------------------------------------------------------
//!   id, receipt                 `claim <id>` in the listed receipt file, once, in order
//!   symbol                      `module`
//!   method                      `method` (and `k` for an induction)
//!   domain, exhaustive.cases    `domain`, `cases`
//!   proof.certificate           `cnf:sha256:` + `cnf`
//!   proof.certificate_kind      `miter` when `collapsed no`, else `trivial-miter`
//!   proof.label                 `bounded(N)` when `bounded N`, else `checked`
//!   kind                        `kind`, or `block` for a row with no trailer
//!   cites                       `cites`, sorted
//! ```

use std::collections::BTreeSet;

use coding_adventures_sha256::sha256_hex;

use crate::catalogue::is_hex64;
use crate::hardware::{pos_int, HwError};
use crate::json::JsonValue;

/// The most receipt rows one receipt may hold, and the longest line read.
pub const MAX_ROWS: usize = 4096;
/// The longest receipt line, in bytes.
pub const MAX_LINE: usize = 8192;

/// The fields of a claim line, in file order, between the id and the optional trailer.
const FIELDS: [&str; 25] = [
    "netlist",
    "module",
    "module-sha",
    "method",
    "k",
    "domain",
    "cases",
    "and",
    "vars",
    "clauses",
    "cnf",
    "spec",
    "abs",
    "iface",
    "inv",
    "reset",
    "env",
    "verdict",
    "collapsed",
    "control",
    "control-index",
    "conj-controls",
    "witness",
    "diff-start",
    "label",
];
/// The optional trailer, present all or none.
const TRAILER: [&str; 3] = ["kind", "bounded", "cites"];
/// The words the trailer's `kind` may be (VER18 8.2; `block` only on a brick row).
const KIND_WORDS: [&str; 8] = [
    "block",
    "reset",
    "reset-second-form",
    "invariant-base",
    "invariant-step",
    "bmc",
    "step-equiv",
    "refine",
];
/// The seven brick words that may follow the trailer (ING05 2.4), all or none.
const BRICK_WORDS: usize = 7;

/// One receipt row, as far as a claim row depends on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptRow {
    /// `gate/<chip>/...`.
    pub id: String,
    /// The module the row is about.
    pub module: String,
    /// `enumerated`, `sat-drat` or `induction`.
    pub method: String,
    /// The induction depth.
    pub k: Option<u32>,
    /// `-`, `full` or `restricted:...`.
    pub domain: String,
    /// The enumerated pattern count.
    pub cases: Option<u64>,
    /// The CNF digest of a SAT row.
    pub cnf: Option<String>,
    /// `no`, a collapse reason, or `-`.
    pub collapsed: String,
    /// The slice 2 kind, if any.
    pub kind: Option<String>,
    /// `bmc`'s N.
    pub bounded: Option<u32>,
    /// The ids the row cites, as printed.
    pub cites: Vec<String>,
    /// The brick trailer, for a row of a brick claim.
    pub brick: Option<BrickTrailer>,
    /// The line as read, for the `claim-sha`.
    pub text: String,
    /// The module digest of the row (`hnlf-sha256:<hex>`).
    pub module_sha: String,
}

/// The key (minus the module digest) and the contract digest of a brick row's trailer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrickTrailer {
    /// Kebab-case name.
    pub name: String,
    /// `N` of `v<N>`.
    pub version: u32,
    /// Canonical params.
    pub params: String,
    /// The contract digest (hex), `None` for `-`.
    pub contract: Option<String>,
}

/// The `brick-claim` line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrickClaimLine {
    /// `<name> v<N> params <p>`, the key without its module digest.
    pub key: (String, u32, String),
    /// `hnlf-sha256:<hex>`.
    pub module_sha: String,
    /// `comb` or `seq`.
    pub kind: String,
    /// The required ids, ascending.
    pub requires: Vec<String>,
    /// 64 hex digits.
    pub claim_sha: String,
}

/// The `brick-cite` line of a chip receipt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrickCiteLine {
    /// `<name> v<N> params <p>`.
    pub key: (String, u32, String),
    /// The chip's module.
    pub module: String,
    /// `hnlf-sha256:<hex>` of that module.
    pub module_sha: String,
    /// 64 hex digits.
    pub claim_sha: String,
    /// The ids relied on, ascending.
    pub relies: Vec<String>,
}

/// A whole receipt: its chip, rows, brick claims and brick citations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    /// The chip token.
    pub chip: String,
    /// The `claim` rows.
    pub rows: Vec<ReceiptRow>,
    /// The `brick-claim` lines.
    pub claims: Vec<BrickClaimLine>,
    /// The `brick-cite` lines.
    pub cites: Vec<BrickCiteLine>,
}

/// A token of a receipt line: printable ASCII, no space, no `"` and no `\`.
fn token_ok(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
}

/// `-` is absent; anything else is the value.
fn opt(s: &str) -> Option<&str> {
    (s != "-").then_some(s)
}

/// A number as a receipt writes it: ASCII digits only, no sign, no leading zero except the
/// number `0` itself. This is the emitter's rule (`num` in `ingot4-proofs/src/evidence.rs`),
/// written again here. `str::parse::<u64>` alone is looser: it takes `+5`, `007` and `01`, so
/// the two readers would disagree about which lines are receipts.
///
/// ```text
///   0, 5, 4096      a number          +5, 007, 01, 5_, "", 1e3     not a number
/// ```
pub fn plain_number(t: &str) -> Option<u64> {
    let digits = !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    if !digits || (t.len() > 1 && t.starts_with('0')) {
        return None;
    }
    t.parse().ok()
}

/// Read one `claim` line, refusing anything but the exact row grammar.
pub fn parse_row(line: &str) -> Result<ReceiptRow, HwError> {
    let bad = |m: String| Err(HwError(m));
    if line.len() > MAX_LINE {
        return bad("a receipt line is too long".to_string());
    }
    let words: Vec<&str> = line.split(' ').collect();
    if words.iter().any(|w| !token_ok(w)) {
        return bad("a receipt line has an empty or unprintable token".to_string());
    }
    if words[0] != "claim" || words.len() < 2 {
        return bad("a receipt row must start with `claim <id>`".to_string());
    }
    let id = words[1];
    let rest = &words[2..];
    let head = FIELDS.len() * 2;
    let trio = TRAILER.len() * 2;
    if rest.len() != head && rest.len() != head + trio && rest.len() != head + trio + BRICK_WORDS {
        return bad(format!("{id}: {} words after the id", rest.len()));
    }
    let names = FIELDS.iter().chain(TRAILER.iter());
    let mut got = std::collections::BTreeMap::new();
    for (pair, name) in rest.chunks(2).zip(names) {
        if pair[0] != *name {
            return bad(format!("{id}: expected field {name}, found {}", pair[0]));
        }
        got.insert(*name, pair[1]);
    }
    let f = |k: &str| got[k];
    let method = f("method");
    let verdict_ok = match method {
        "enumerated" => f("verdict") == "enumerated-equal",
        "sat-drat" | "induction" => f("verdict") == "unsat",
        _ => return bad(format!("{id}: unknown method {method:?}")),
    };
    if !verdict_ok {
        return bad(format!("{id}: the verdict does not fit the method"));
    }
    let cnf = opt(f("cnf"));
    if cnf.is_some_and(|c| !is_hex64(c)) || (method == "enumerated") == cnf.is_some() {
        return bad(format!("{id}: the cnf digest does not fit the method"));
    }
    let domain = f("domain");
    if !(domain == "-" || domain == "full" || domain.starts_with("restricted:")) {
        return bad(format!("{id}: domain {domain:?}"));
    }
    let num = |what: &str, s: &str| -> Result<Option<u64>, HwError> {
        match opt(s) {
            None => Ok(None),
            Some(t) => plain_number(t)
                .map(Some)
                .ok_or_else(|| HwError(format!("{id}: {what} must be a plain number or -"))),
        }
    };
    // `k` and `bounded` are small; a value past `u32` is refused, never read as absent.
    let num32 = |what: &str, s: &str| -> Result<Option<u32>, HwError> {
        match num(what, s)? {
            None => Ok(None),
            Some(n) => u32::try_from(n)
                .map(Some)
                .map_err(|_| HwError(format!("{id}: {what} is too large"))),
        }
    };
    let k = num32("k", f("k"))?;
    let cases = num("cases", f("cases"))?;
    if method == "enumerated" && cases.is_none_or(|n| n == 0) {
        return bad(format!("{id}: an enumeration needs a positive case count"));
    }
    let trailer = rest.len() > head;
    // The kind is one of the slice-2 kinds, or `block` (a brick row of the slice-1 shape).
    if trailer && !KIND_WORDS.contains(&f("kind")) {
        return bad(format!("{id}: unknown kind {:?}", f("kind")));
    }
    let brick = if rest.len() > head + trio {
        Some(brick_trailer(id, &rest[head + trio..])?)
    } else {
        None
    };
    // `block` is the kind a brick row of the slice-1 shape prints so that its trailer is whole;
    // it belongs to a brick row only, and such a row has no bound and no cites.
    if trailer
        && f("kind") == "block"
        && (brick.is_none() || f("bounded") != "-" || f("cites") != "-")
    {
        return bad(format!(
            "{id}: the kind block is for a brick row with no bound and no cites"
        ));
    }
    if let Some(b) = &brick {
        let prefix = brick_prefix(&b.name, &b.params);
        if !id.starts_with(&format!("{prefix}/")) || id.len() == prefix.len() + 1 {
            return bad(format!(
                "{id}: a brick row's id is gate/brick/<name>/<slug>/<obligation>"
            ));
        }
    }
    let bounded = if trailer {
        num32("bounded", f("bounded"))?
    } else {
        None
    };
    let cites: Vec<String> = if trailer && f("cites") != "-" {
        f("cites").split(',').map(str::to_string).collect()
    } else {
        Vec::new()
    };
    if cites.iter().any(|c| c.is_empty()) {
        return bad(format!("{id}: cites holds an empty id"));
    }
    Ok(ReceiptRow {
        id: id.to_string(),
        module: f("module").to_string(),
        method: method.to_string(),
        k,
        domain: domain.to_string(),
        cases,
        cnf: cnf.map(str::to_string),
        collapsed: f("collapsed").to_string(),
        kind: trailer.then(|| f("kind").to_string()),
        bounded,
        cites,
        brick,
        text: line.to_string(),
        module_sha: f("module-sha").to_string(),
    })
}

// ---------------------------------------------------------------------------------------
// The brick words, written separately from `hw-proof`'s `brick` module on purpose
// ---------------------------------------------------------------------------------------

/// A brick name: `[a-z][a-z0-9-]*`, at most 64 bytes, not ending in `-`, no `--`.
fn brick_name_ok(n: &str) -> bool {
    let b = n.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && !n.ends_with('-')
        && !n.contains("--")
        && !has_forbidden_word(n)
}

/// Whether an identifier carries one of the words a receipt never contains (VER18 8.6), as whole
/// tokens: split on `_ . / -`, case-insensitive, so `improved` and `unverified` pass and
/// `proved`, `certified-correct` and `proof_of.correctness` do not.
fn has_forbidden_word(id: &str) -> bool {
    const PHRASES: [&[&str]; 7] = [
        &["proved"],
        &["verified"],
        &["shipped"],
        &["certified", "correct"],
        &["proof", "of", "correctness"],
        &["silicon"],
        &["fabricated"],
    ];
    let lower = id.to_ascii_lowercase();
    let tokens: Vec<&str> = lower
        .split(['_', '.', '/', '-'])
        .filter(|t| !t.is_empty())
        .collect();
    PHRASES
        .iter()
        .any(|p| tokens.windows(p.len()).any(|w| w == *p))
}

/// Canonical params: sorted unique `key=value` pairs joined by `;`, at most 512 bytes. A value
/// is a plain integer, a lowercase token, or `sha256:<64 hex>`.
fn params_ok(p: &str) -> bool {
    if p.is_empty() || p.len() > 512 {
        return false;
    }
    let mut last = "";
    for (k, pair) in p.split(';').enumerate() {
        let Some((key, value)) = pair.split_once('=') else {
            return false;
        };
        let key_ok = key.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && key
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_');
        let value_ok = match value.strip_prefix("sha256:") {
            Some(h) => is_hex64(h),
            None if value.bytes().all(|c| c.is_ascii_digit()) => {
                !value.is_empty() && (value.len() == 1 || !value.starts_with('0'))
            }
            None => {
                value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                    && value
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            }
        };
        if !key_ok || !value_ok || (k > 0 && key <= last) {
            return false;
        }
        last = key;
    }
    true
}

/// The slug of canonical params (ING05 2.3).
fn slug_of(params: &str) -> String {
    let long: String = params
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if long.len() <= 40 {
        long
    } else {
        sha256_hex(params.as_bytes())[..12].to_string()
    }
}

/// `gate/brick/<name>/<slug>`.
fn brick_prefix(name: &str, params: &str) -> String {
    format!("gate/brick/{name}/{}", slug_of(params))
}

/// `v<N>`: a plain number from 1 that fits `u32`.
fn version_of(w: &str) -> Option<u32> {
    let n = plain_number(w.strip_prefix('v')?)?;
    u32::try_from(n).ok().filter(|v| *v >= 1)
}

/// The identifier grammar of an id inside a list or a row id: `[A-Za-z0-9_./-]`, 1 to 256 bytes,
/// not only dashes.
fn id_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b'-'))
        && s.bytes().any(|b| b != b'-')
        && !has_forbidden_word(s)
}

/// The seven words `brick <name> v<N> params <p> contract <sha256:hex|->`.
fn brick_trailer(id: &str, w: &[&str]) -> Result<BrickTrailer, HwError> {
    let bad = |m: &str| Err(HwError(format!("{id}: brick trailer: {m}")));
    if w.len() != BRICK_WORDS || w[0] != "brick" || w[3] != "params" || w[5] != "contract" {
        return bad("the words are brick, name, v<N>, params, <p>, contract, <c>");
    }
    if !brick_name_ok(w[1]) {
        return bad("the name is not lowercase kebab-case");
    }
    let Some(version) = version_of(w[2]) else {
        return bad("the version is v<N> with N a plain number from 1");
    };
    if !params_ok(w[4]) {
        return bad("the params are not canonical");
    }
    let contract = match w[6] {
        "-" => None,
        c => match c.strip_prefix("sha256:") {
            Some(h) if is_hex64(h) => Some(h.to_string()),
            _ => return bad("the contract is sha256:<64 hex> or -"),
        },
    };
    Ok(BrickTrailer {
        name: w[1].to_string(),
        version,
        params: w[4].to_string(),
        contract,
    })
}

/// Split a brick line into printable words (at most [`MAX_LINE`] bytes, no empty word).
fn line_words<'a>(line: &'a str, what: &str) -> Result<Vec<&'a str>, HwError> {
    if line.len() > MAX_LINE {
        return Err(HwError(format!("a {what} line is too long")));
    }
    let w: Vec<&str> = line.split(' ').collect();
    if w.iter().any(|x| !token_ok(x)) {
        return Err(HwError(format!(
            "a {what} line has an empty or unprintable word"
        )));
    }
    Ok(w)
}

/// The `[name, vN, params, p]` key words.
fn key_of(w: &[&str], what: &str) -> Result<(String, u32, String), HwError> {
    let bad = |m: &str| Err(HwError(format!("a {what} line: {m}")));
    if w[2] != "params" {
        return bad("the key is <name> v<N> params <p>");
    }
    if !brick_name_ok(w[0]) {
        return bad("the name is not lowercase kebab-case");
    }
    let Some(v) = version_of(w[1]) else {
        return bad("the version is v<N> from 1");
    };
    if !params_ok(w[3]) {
        return bad("the params are not canonical");
    }
    Ok((w[0].to_string(), v, w[3].to_string()))
}

/// A strictly ascending list of 1 to 64 ids inside `prefix/`.
fn list_of(word: &str, prefix: &str, what: &str) -> Result<Vec<String>, HwError> {
    let ids: Vec<&str> = word.split(',').collect();
    let bad = |m: &str| Err(HwError(format!("a {what} line: {m}")));
    if ids.len() > 64 {
        return bad("more than 64 ids");
    }
    let inside = format!("{prefix}/");
    for (k, id) in ids.iter().enumerate() {
        if !id_ok(id) || !id.starts_with(&inside) || id.len() == inside.len() {
            return bad("a listed id is outside the brick's id family");
        }
        if k > 0 && ids[k - 1] >= *id {
            return bad("ids are strictly ascending");
        }
    }
    Ok(ids.into_iter().map(str::to_string).collect())
}

fn sha_word(w: &str, what: &str) -> Result<String, HwError> {
    match w.strip_prefix("sha256:") {
        Some(h) if is_hex64(h) => Ok(h.to_string()),
        _ => Err(HwError(format!(
            "a {what} line: a digest is sha256:<64 hex>"
        ))),
    }
}

fn module_sha_word(w: &str, what: &str) -> Result<String, HwError> {
    match w.strip_prefix("hnlf-sha256:") {
        Some(h) if is_hex64(h) => Ok(w.to_string()),
        _ => Err(HwError(format!(
            "a {what} line: a module digest is hnlf-sha256:<64 hex>"
        ))),
    }
}

/// Read a `brick-claim` line: thirteen words
/// `brick-claim <name> v<N> params <p> module-sha <h> kind <comb|seq> requires <ids> claim-sha <s>`.
pub fn parse_brick_claim(line: &str) -> Result<BrickClaimLine, HwError> {
    let w = line_words(line, "brick-claim")?;
    if w.len() != 13 || w[0] != "brick-claim" {
        return Err(HwError("a brick-claim line is thirteen words".into()));
    }
    let key = key_of(&w[1..5], "brick-claim")?;
    if w[5] != "module-sha" || w[7] != "kind" || w[9] != "requires" || w[11] != "claim-sha" {
        return Err(HwError(
            "a brick-claim line: the words are out of order".into(),
        ));
    }
    if !matches!(w[8], "comb" | "seq") {
        return Err(HwError("a brick-claim line: kind is comb or seq".into()));
    }
    let prefix = brick_prefix(&key.0, &key.2);
    Ok(BrickClaimLine {
        module_sha: module_sha_word(w[6], "brick-claim")?,
        kind: w[8].to_string(),
        requires: list_of(w[10], &prefix, "brick-claim")?,
        claim_sha: sha_word(w[12], "brick-claim")?,
        key,
    })
}

/// Read a `brick-cite` line: thirteen words
/// `brick-cite <name> v<N> params <p> module <M> module-sha <h> claim-sha <s> relies <ids>`.
pub fn parse_brick_cite(line: &str) -> Result<BrickCiteLine, HwError> {
    let w = line_words(line, "brick-cite")?;
    if w.len() != 13 || w[0] != "brick-cite" {
        return Err(HwError("a brick-cite line is thirteen words".into()));
    }
    let key = key_of(&w[1..5], "brick-cite")?;
    if w[5] != "module" || w[7] != "module-sha" || w[9] != "claim-sha" || w[11] != "relies" {
        return Err(HwError(
            "a brick-cite line: the words are out of order".into(),
        ));
    }
    if !id_ok(w[6]) {
        return Err(HwError(
            "a brick-cite line: the module is not an identifier".into(),
        ));
    }
    let prefix = brick_prefix(&key.0, &key.2);
    Ok(BrickCiteLine {
        module: w[6].to_string(),
        module_sha: module_sha_word(w[8], "brick-cite")?,
        claim_sha: sha_word(w[10], "brick-cite")?,
        relies: list_of(w[12], &prefix, "brick-cite")?,
        key,
    })
}

/// Read a whole receipt: `hw-proof 1`, `chip <c>`, `budget ...`, `enum-bits <n>`, the claim
/// lines, `end`, and nothing after it. Returns the chip and the rows. A receipt that holds a
/// `brick-claim` or `brick-cite` line is refused here: it needs [`parse_receipt_full`], and a
/// caller that does not expect bricks must not silently drop them.
pub fn parse_receipt(text: &str) -> Result<(String, Vec<ReceiptRow>), HwError> {
    let r = parse_receipt_full(text)?;
    if !r.claims.is_empty() || !r.cites.is_empty() {
        return Err(HwError(
            "the receipt holds brick-claim or brick-cite lines; read it with parse_receipt_full"
                .into(),
        ));
    }
    Ok((r.chip, r.rows))
}

/// Read a whole receipt with its brick lines. Order: `claim` rows, then `brick-claim` lines
/// (ascending by key), then `brick-cite` lines. A brick receipt (chip token `brick`) has the
/// brick trailer on every row and no `brick-cite`; any other chip has no brick trailer and no
/// `brick-claim`. Row ids are unique.
pub fn parse_receipt_full(text: &str) -> Result<Receipt, HwError> {
    let bad = |m: &str| Err(HwError(m.to_string()));
    let Some(body) = text.strip_suffix('\n') else {
        return bad("a receipt ends with a newline");
    };
    let lines: Vec<&str> = body.split('\n').collect();
    if lines.len() < 5 || lines[0] != "hw-proof 1" || lines[lines.len() - 1] != "end" {
        return bad("not a hw-proof 1 receipt (header or `end` missing)");
    }
    let Some(chip) = lines[1].strip_prefix("chip ").filter(|c| token_ok(c)) else {
        return bad("the second line must be `chip <name>`");
    };
    if !lines[2].starts_with("budget ") || !lines[3].starts_with("enum-bits ") {
        return bad("the budget and enum-bits lines are missing");
    }
    let body_lines = &lines[4..lines.len() - 1];
    if body_lines.len() > MAX_ROWS {
        return bad("a receipt holds too many rows");
    }
    let mut out = Receipt {
        chip: chip.to_string(),
        rows: Vec::new(),
        claims: Vec::new(),
        cites: Vec::new(),
    };
    let mut section = 0;
    for line in body_lines {
        let at = match line.split(' ').next().unwrap_or("") {
            "claim" => 0,
            "brick-claim" => 1,
            "brick-cite" => 2,
            _ => return bad("a line is not claim, brick-claim or brick-cite"),
        };
        if at < section {
            return bad("lines out of order: claim, then brick-claim, then brick-cite");
        }
        section = at;
        match at {
            0 => out.rows.push(parse_row(line)?),
            1 => {
                let c = parse_brick_claim(line)?;
                if out.claims.last().is_some_and(|l| l.key >= c.key) {
                    return bad("brick-claim lines are strictly ascending by key");
                }
                out.claims.push(c);
            }
            _ => out.cites.push(parse_brick_cite(line)?),
        }
    }
    let ids: BTreeSet<&str> = out.rows.iter().map(|r| r.id.as_str()).collect();
    if ids.len() != out.rows.len() {
        return bad("a row id appears twice");
    }
    if chip == "brick" {
        if out.rows.iter().any(|r| r.brick.is_none()) || !out.cites.is_empty() {
            return bad("a brick receipt has the brick trailer on every row and cites nothing");
        }
    } else if out.rows.iter().any(|r| r.brick.is_some()) || !out.claims.is_empty() {
        return bad("brick rows and brick-claim lines belong to the chip token `brick`");
    }
    Ok(out)
}

/// A receipt file name as the manifest lists it: relative, plain, no `.` or `..` component, no
/// empty one, so it cannot leave the package directory.
pub fn receipt_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name
            .split('/')
            .all(|c| !c.is_empty() && c != "." && c != "..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b'-'))
}

/// The error for a row that differs from its receipt line.
fn differs(id: &str, field: &str, manifest: &str, receipt: &str) -> HwError {
    HwError(format!(
        "{id}: {field} is {manifest:?} in the manifest but {receipt:?} in the receipt"
    ))
}

/// How a citation of a brick was checked (VER18 8.8, amended in K1b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CiteLabel {
    /// The chip's `check` verified the lock and the `claim-sha` against the brick receipt; the
    /// brick's own rows were not re-run for this citation.
    Pinned,
    /// The chip's `check --deep` also re-ran the cited brick claims.
    ReRun,
}

impl CiteLabel {
    /// The spelling in a manifest and in the report.
    pub fn spelling(self) -> &'static str {
        match self {
            CiteLabel::Pinned => "pinned",
            CiteLabel::ReRun => "re-run",
        }
    }
}

/// One entry of the manifest's optional `brick_cites` array.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestCite {
    /// Brick name.
    pub name: String,
    /// `N` of `v<N>`.
    pub version: u32,
    /// Canonical params.
    pub params: String,
    /// `sha256:<64 hex>`.
    pub claim_sha: String,
    /// The ids relied on, ascending.
    pub relies: Vec<String>,
    /// `pinned` or `re-run`.
    pub label: CiteLabel,
}

/// Read the manifest's `brick_cites` (absent means none). Shape only: each entry has exactly
/// the keys `brick`, `version`, `params`, `claim_sha`, `relies`, `label`, and grammar-valid
/// values. Whether they equal the receipts' `brick-cite` lines is [`cross_check`]'s question.
pub fn manifest_brick_cites(doc: &JsonValue) -> Result<Vec<ManifestCite>, HwError> {
    let Some(v) = doc.get("brick_cites") else {
        return Ok(Vec::new());
    };
    let Some(items) = v.as_array() else {
        return Err(HwError("`brick_cites` must be an array".into()));
    };
    let bad = |m: &str| Err(HwError(format!("brick_cites: {m}")));
    if items.len() > MAX_ROWS {
        return bad("too many entries");
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let text = |k: &str| item.get(k).and_then(JsonValue::as_str);
        let version = item
            .get("version")
            .and_then(JsonValue::as_i64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n >= 1);
        let keys_ok = ["brick", "version", "params", "claim_sha", "relies", "label"]
            .iter()
            .all(|k| item.get(k).is_some())
            && crate::hardware::only_keys_ok(
                item,
                &["brick", "version", "params", "claim_sha", "relies", "label"],
            );
        let (Some(name), Some(version), Some(params), Some(sha), true) = (
            text("brick"),
            version,
            text("params"),
            text("claim_sha"),
            keys_ok,
        ) else {
            return bad("an entry needs brick, version, params, claim_sha, relies and label");
        };
        if !brick_name_ok(name) || !params_ok(params) {
            return bad("an entry's name or params are not canonical");
        }
        let claim_sha = format!("sha256:{}", sha_word(sha, "brick_cites")?);
        let prefix = brick_prefix(name, params);
        let relies = item
            .get("relies")
            .and_then(JsonValue::as_array)
            .map(|a| a.iter().filter_map(JsonValue::as_str).collect::<Vec<_>>())
            .unwrap_or_default();
        if relies.is_empty()
            || item
                .get("relies")
                .and_then(JsonValue::as_array)
                .map(<[_]>::len)
                != Some(relies.len())
        {
            return bad("relies is a non-empty array of strings");
        }
        let relies = list_of(&relies.join(","), &prefix, "brick_cites")?;
        let label = match text("label") {
            Some("pinned") => CiteLabel::Pinned,
            Some("re-run") => CiteLabel::ReRun,
            _ => return bad("the label is pinned or re-run"),
        };
        out.push(ManifestCite {
            name: name.to_string(),
            version,
            params: params.to_string(),
            claim_sha,
            relies,
            label,
        });
    }
    Ok(out)
}

/// The kind of a row, `block` when it has none.
fn kind_of<'a>(row: &&'a ReceiptRow) -> &'a str {
    row.kind.as_deref().unwrap_or("block")
}

/// A brick claim whose rows and digest were re-derived from its receipt text.
struct Derived {
    line: BrickClaimLine,
}

/// Re-derive every `brick-claim` of a brick receipt (ING05 2.2), with code of its own: the rows of
/// a key share one module digest and one contract; the claim lists what its kind requires
/// (`comb`: `<P>/miter`, and `<P>/exhaustive` when the receipt has it; `seq`: a reset row, a
/// functional step row, every invariant base with its step, every step row citing a reset and,
/// when there are invariants, a base); it lists only rows of its key; and `claim-sha` is the
/// SHA-256 of the listed rows' lines in id order, each followed by a newline. Every row belongs
/// to some claim.
fn derive_brick_claims(file: &str, r: &Receipt) -> Result<Vec<Derived>, HwError> {
    let bad = |m: String| Err(HwError(format!("{file}: {m}")));
    let mut out = Vec::with_capacity(r.claims.len());
    let mut covered = 0;
    for c in &r.claims {
        let (name, version, params) = &c.key;
        let key = format!("{name} v{version} params {params}");
        let prefix = brick_prefix(name, params);
        let mine: Vec<&ReceiptRow> = r
            .rows
            .iter()
            .filter(|row| {
                row.brick
                    .as_ref()
                    .is_some_and(|b| (&b.name, b.version, &b.params) == (name, *version, params))
            })
            .collect();
        if mine.is_empty() {
            return bad(format!("brick-claim {key} has no rows"));
        }
        covered += mine.len();
        if mine.iter().any(|row| row.module_sha != c.module_sha) {
            return bad(format!("{key}: a row is about another module-as-top"));
        }
        let contract = mine[0].brick.as_ref().and_then(|b| b.contract.clone());
        if mine
            .iter()
            .any(|row| row.brick.as_ref().and_then(|b| b.contract.clone()) != contract)
        {
            return bad(format!("{key}: the rows disagree on the contract digest"));
        }
        let mut need: BTreeSet<&str> = BTreeSet::new();
        if c.kind == "comb" {
            if mine.iter().any(|row| kind_of(row) != "block") {
                return bad(format!(
                    "{key}: a comb brick has a reset, invariant or step row"
                ));
            }
            let miter = format!("{prefix}/miter");
            let exhaustive = format!("{prefix}/exhaustive");
            match mine
                .iter()
                .find(|row| row.id == miter && row.method == "sat-drat")
            {
                Some(row) => need.insert(row.id.as_str()),
                None => return bad(format!("{key}: the required obligation {miter} is missing")),
            };
            if let Some(row) = mine.iter().find(|row| row.id == exhaustive) {
                need.insert(row.id.as_str());
            }
        } else {
            let stem =
                |row: &ReceiptRow| row.id.rsplit_once('/').map_or("", |(a, _)| a).to_string();
            let (mut bases, mut steps) = (BTreeSet::new(), BTreeSet::new());
            let (mut resets, mut functional) = (Vec::new(), 0);
            for row in &mine {
                match kind_of(row) {
                    "reset" => {
                        resets.push(row.id.as_str());
                        need.insert(row.id.as_str());
                    }
                    "invariant-base" => {
                        bases.insert(stem(row));
                        need.insert(row.id.as_str());
                    }
                    "invariant-step" => {
                        steps.insert(stem(row));
                        need.insert(row.id.as_str());
                    }
                    "step-equiv" => {
                        functional += 1;
                        need.insert(row.id.as_str());
                    }
                    "block" if row.id.ends_with("/miter") || row.id.ends_with("/exhaustive") => {
                        functional += usize::from(row.id.ends_with("/miter"));
                        need.insert(row.id.as_str());
                    }
                    _ => {}
                }
            }
            if resets.is_empty() || functional == 0 {
                return bad(format!(
                    "{key}: a seq brick needs a reset row and a step row"
                ));
            }
            if bases != steps {
                return bad(format!(
                    "{key}: an invariant base has no step or the reverse"
                ));
            }
            for row in mine.iter().filter(|x| kind_of(x) == "step-equiv") {
                let reset = row.cites.iter().any(|c| resets.contains(&c.as_str()));
                let inv = bases.is_empty()
                    || row.cites.iter().any(|c| {
                        mine.iter()
                            .any(|x| &x.id == c && kind_of(x) == "invariant-base")
                    });
                if !reset || !inv {
                    return bad(format!(
                        "{key}: a step row must cite a reset and an invariant base"
                    ));
                }
            }
        }
        if let Some(missing) = need.iter().find(|n| !c.requires.iter().any(|q| q == **n)) {
            return bad(format!(
                "{key}: the required obligation {missing} is not listed"
            ));
        }
        let mut text = String::new();
        for id in &c.requires {
            match mine.iter().find(|row| &row.id == id) {
                Some(row) => {
                    text.push_str(&row.text);
                    text.push('\n');
                }
                None => return bad(format!("{key}: lists {id}, which is not one of its rows")),
            }
        }
        // `requires` is strictly ascending, which is the id order the digest is taken in.
        let sha = sha256_hex(text.as_bytes());
        if sha != c.claim_sha {
            return bad(format!(
                "{key}: claim-sha is {} but the listed rows digest to {sha}",
                c.claim_sha
            ));
        }
        out.push(Derived { line: c.clone() });
    }
    if covered != r.rows.len() {
        return bad("a row carries a brick key that no brick-claim line covers".into());
    }
    Ok(out)
}

/// Hold the manifest to the pinned receipts.
///
/// `pinned` are the `(file name, text)` pairs of the receipt set the **caller** fixed, in
/// manifest order: the files it has itself re-verified (`check`, `check-cpu`). The manifest does
/// not get a say in which files those are. Checks:
///
/// * the pinned set is not empty and its names are plain, relative and unique;
/// * the manifest's `receipts` list names exactly the pinned files, in the same order (so it can
///   neither point at a sibling file nor leave a receipt, and its rows, out);
/// * each file's SHA-256 equals the one the manifest lists;
/// * **the manifest-chip rule**: a pinned receipt is for the manifest's chip, or for the chip
///   token `brick` **and reached through a `brick-cite`** of the chip's own receipts. A brick
///   receipt is never accepted for being pinned alone;
/// * the manifest's rows are **all** the rows of the chip's receipts and, from each brick
///   receipt, exactly the rows its citations rely on, in pinned order, each exactly once, each
///   naming its own receipt file in `receipt`;
/// * every citation is re-derived: its brick claim exists in a pinned brick receipt, its
///   `claim-sha` and `module-sha` equal the claim's, and what it relies on is listed by the
///   claim; the manifest's `brick_cites` equal the receipts' `brick-cite` lines, in order, with
///   a label of `pinned` or `re-run`;
/// * every field of every row equals what its receipt line says (table in the module docs).
pub fn cross_check(manifest: &str, pinned: &[(String, String)]) -> Result<(), HwError> {
    let bad = |m: String| Err(HwError(m));
    let doc = JsonValue::parse(manifest).map_err(|e| HwError(format!("manifest: {e}")))?;
    let listed = doc
        .get("receipts")
        .and_then(JsonValue::as_array)
        .unwrap_or(&[]);
    if listed.is_empty() {
        return bad("the manifest lists no receipt files, so nothing binds it to a receipt".into());
    }
    let mut seen = BTreeSet::new();
    if pinned.is_empty()
        || pinned
            .iter()
            .any(|(n, _)| !receipt_name_ok(n) || !seen.insert(n.as_str()))
    {
        return bad("the pinned receipt set must hold plain, unique relative names".into());
    }
    let listed_names: Vec<&str> = listed
        .iter()
        .map(|e| e.get("file").and_then(JsonValue::as_str).unwrap_or(""))
        .collect();
    let pinned_names: Vec<&str> = pinned.iter().map(|(n, _)| n.as_str()).collect();
    if listed_names != pinned_names {
        return bad(format!(
            "the manifest lists the receipt files {listed_names:?} but the pinned receipt set is {pinned_names:?}; the manifest does not choose its receipts"
        ));
    }
    let chip = doc.get("chip").and_then(JsonValue::as_str).unwrap_or("");
    let mut receipts: Vec<(&String, Receipt)> = Vec::new();
    for (entry, (file, text)) in listed.iter().zip(pinned) {
        let sha = entry
            .get("sha256")
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        if sha256_hex(text.as_bytes()) != sha {
            return bad(format!(
                "{file}: its SHA-256 is not the one the manifest lists; the receipt changed"
            ));
        }
        let r = parse_receipt_full(text).map_err(|e| HwError(format!("{file}: {}", e.0)))?;
        if r.chip != chip && r.chip != "brick" {
            return bad(format!(
                "{file}: the receipt is for chip {:?}, the manifest for {chip:?}",
                r.chip
            ));
        }
        if chip == "brick" {
            return bad(
                "the manifest of a chip cannot itself be for the chip token `brick`".into(),
            );
        }
        receipts.push((file, r));
    }
    // The citations of the chip's own receipts, in pinned order.
    let cites: Vec<&BrickCiteLine> = receipts
        .iter()
        .filter(|(_, r)| r.chip == chip)
        .flat_map(|(_, r)| r.cites.iter())
        .collect();
    // Every brick claim of every pinned brick receipt, re-derived.
    let mut claims: Vec<(usize, Derived)> = Vec::new();
    for (k, (file, r)) in receipts.iter().enumerate() {
        if r.chip == "brick" {
            claims.extend(derive_brick_claims(file, r)?.into_iter().map(|d| (k, d)));
        }
    }
    let mut relied: Vec<BTreeSet<&str>> = vec![BTreeSet::new(); receipts.len()];
    for c in &cites {
        let key = format!("{} v{} params {}", c.key.0, c.key.1, c.key.2);
        let Some((k, d)) = claims.iter().find(|(_, d)| d.line.key == c.key) else {
            return bad(format!(
                "the brick-cite {key} names a claim no pinned brick receipt holds"
            ));
        };
        if d.line.claim_sha != c.claim_sha {
            return bad(format!(
                "the brick-cite {key}: claim-sha differs from the claim's"
            ));
        }
        if d.line.module_sha != c.module_sha {
            return bad(format!(
                "the brick-cite {key}: module {} is not the brick's module-as-top",
                c.module
            ));
        }
        if let Some(id) = c.relies.iter().find(|r| !d.line.requires.contains(r)) {
            return bad(format!(
                "the brick-cite {key} relies on {id}, which the claim does not list"
            ));
        }
        relied[*k].extend(c.relies.iter().map(String::as_str));
    }
    if let Some(k) = receipts
        .iter()
        .enumerate()
        .find(|(k, (_, r))| r.chip == "brick" && relied[*k].is_empty())
        .map(|(k, _)| k)
    {
        return bad(format!(
            "{}: a brick receipt is pinned but no brick-cite of the chip reaches it",
            receipts[k].0
        ));
    }
    // The manifest's own list of citations equals the receipts', in order.
    let stated = manifest_brick_cites(&doc)?;
    if stated.len() != cites.len() {
        return bad(format!(
            "the manifest lists {} brick citations but the receipts hold {}",
            stated.len(),
            cites.len()
        ));
    }
    for (m, c) in stated.iter().zip(&cites) {
        let same = (&m.name, m.version, &m.params) == (&c.key.0, c.key.1, &c.key.2)
            && m.claim_sha == format!("sha256:{}", c.claim_sha)
            && m.relies == c.relies;
        if !same {
            return bad(format!(
                "the manifest's brick citation of {} differs from the receipt's brick-cite",
                m.name
            ));
        }
    }
    // The rows: all of the chip's, and the relied rows of each brick receipt.
    let mut expected: Vec<(String, ReceiptRow)> = Vec::new();
    for (k, (file, r)) in receipts.iter().enumerate() {
        for row in &r.rows {
            if r.chip == chip || relied[k].contains(row.id.as_str()) {
                expected.push(((*file).clone(), row.clone()));
            }
        }
    }
    let claims_json = doc
        .get("claims")
        .and_then(JsonValue::as_array)
        .unwrap_or(&[]);
    if claims_json.len() != expected.len() {
        return bad(format!(
            "the manifest has {} rows but the receipts have {}",
            claims_json.len(),
            expected.len()
        ));
    }
    for (claim, (file, r)) in claims_json.iter().zip(&expected) {
        row_equals(claim, file, r)?;
    }
    Ok(())
}

/// One manifest row against its receipt line.
fn row_equals(claim: &JsonValue, file: &str, r: &ReceiptRow) -> Result<(), HwError> {
    let text = |k: &str| claim.get(k).and_then(JsonValue::as_str).unwrap_or("");
    let id = r.id.as_str();
    let field = |name: &str, want: &str| -> Result<(), HwError> {
        if text(name) == want {
            Ok(())
        } else {
            Err(differs(id, name, text(name), want))
        }
    };
    field("id", id)?;
    field("receipt", file)?;
    field("symbol", &r.module)?;
    let method = match (r.method.as_str(), r.k) {
        ("induction", Some(k)) if pos_int(&k.to_string()).is_some() => format!("induction({k})"),
        ("induction", _) => return Err(HwError(format!("{id}: an induction row needs k >= 1"))),
        (m, _) => m.to_string(),
    };
    field("method", &method)?;
    field("domain", &r.domain)?;
    field("kind", r.kind.as_deref().unwrap_or("block"))?;
    let mut cites = r.cites.clone();
    cites.sort();
    let stated: Vec<&str> = claim
        .get("cites")
        .and_then(JsonValue::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(JsonValue::as_str)
        .collect();
    if stated != cites {
        return Err(differs(id, "cites", &stated.join(","), &cites.join(",")));
    }
    let null = JsonValue::Null;
    let (exhaustive, proof) = (
        claim.get("exhaustive").unwrap_or(&null),
        claim.get("proof").unwrap_or(&null),
    );
    match &r.cnf {
        None => {
            if *proof != JsonValue::Null {
                return Err(HwError(format!(
                    "{id}: an enumeration has no proof block in the receipt"
                )));
            }
            let cases = exhaustive.get("cases").and_then(JsonValue::as_i64);
            if cases != r.cases.and_then(|c| i64::try_from(c).ok()) {
                return Err(differs(
                    id,
                    "exhaustive.cases",
                    &format!("{cases:?}"),
                    &format!("{:?}", r.cases),
                ));
            }
            let domain = exhaustive.get("domain").and_then(JsonValue::as_str);
            if domain != (r.domain == "full").then_some("full") {
                return Err(differs(
                    id,
                    "exhaustive.domain",
                    &format!("{domain:?}"),
                    &r.domain,
                ));
            }
        }
        Some(cnf) => {
            if *exhaustive != JsonValue::Null {
                return Err(HwError(format!(
                    "{id}: a SAT row has no enumeration in the receipt"
                )));
            }
            let want = |k: &str| proof.get(k).and_then(JsonValue::as_str).unwrap_or("");
            let certificate = format!("cnf:sha256:{cnf}");
            if want("certificate") != certificate {
                return Err(differs(
                    id,
                    "proof.certificate",
                    want("certificate"),
                    &certificate,
                ));
            }
            let kind = if r.collapsed == "no" {
                "miter"
            } else {
                "trivial-miter"
            };
            if want("certificate_kind") != kind {
                return Err(differs(
                    id,
                    "proof.certificate_kind",
                    want("certificate_kind"),
                    kind,
                ));
            }
            let label = r
                .bounded
                .map_or_else(|| "checked".to_string(), |n| format!("bounded({n})"));
            if want("label") != label {
                return Err(differs(id, "proof.label", want("label"), &label));
            }
        }
    }
    Ok(())
}
