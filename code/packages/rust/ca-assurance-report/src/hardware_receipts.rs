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
    if rest.len() != head && rest.len() != head + TRAILER.len() * 2 {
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
    let bounded = if trailer {
        num32("bounded", f("bounded"))?
    } else {
        None
    };
    let cites = if trailer && f("cites") != "-" {
        f("cites").split(',').map(str::to_string).collect()
    } else {
        Vec::new()
    };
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
    })
}

/// Read a whole receipt: `hw-proof 1`, `chip <c>`, `budget ...`, `enum-bits <n>`, the claim
/// lines, `end`, and nothing after it. Returns the chip and the rows.
pub fn parse_receipt(text: &str) -> Result<(String, Vec<ReceiptRow>), HwError> {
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
    let rows = &lines[4..lines.len() - 1];
    if rows.len() > MAX_ROWS {
        return bad("a receipt holds too many rows");
    }
    let rows = rows
        .iter()
        .map(|l| parse_row(l))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((chip.to_string(), rows))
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
/// * the manifest's `chip` is the receipts' chip;
/// * the manifest's rows are **all** the rows of **all** the pinned receipts, in order, each
///   exactly once, each naming its own receipt file in `receipt`;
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
    let mut expected: Vec<(String, ReceiptRow)> = Vec::new();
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
        let (receipt_chip, rows) =
            parse_receipt(text).map_err(|e| HwError(format!("{file}: {}", e.0)))?;
        if receipt_chip != chip {
            return bad(format!(
                "{file}: the receipt is for chip {receipt_chip:?}, the manifest for {chip:?}"
            ));
        }
        expected.extend(rows.into_iter().map(|r| (file.clone(), r)));
    }
    let claims = doc
        .get("claims")
        .and_then(JsonValue::as_array)
        .unwrap_or(&[]);
    if claims.len() != expected.len() {
        return bad(format!(
            "the manifest has {} rows but the receipts have {}",
            claims.len(),
            expected.len()
        ));
    }
    for (claim, (file, r)) in claims.iter().zip(&expected) {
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
