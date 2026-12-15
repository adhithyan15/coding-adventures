//! # Bricks: the claim a second chip can cite (ING05 section 2, slice K1b)
//!
//! A *brick* is a reusable block (an adder, a register file) whose proofs are filed under the
//! brick, not under a chip. This module is the **receipt side** of that idea: the vocabulary a
//! receipt needs so that a brick's rows can be named, summed into one digest, and cited from
//! another chip's receipt, plus the typed refusals when any of it is malformed. It adds no
//! proving: `prove`/`gen` are unchanged, and a chip receipt without a brick is byte for byte
//! what it was.
//!
//! ```text
//!   brick receipt (chip token `brick`)               chip receipt (chip token `ingot4`)
//!   ---------------------------------------          --------------------------------------
//!   claim gate/brick/regfile/<slug>/miter ...        claim gate/ingot4/... (unchanged)
//!        ... brick regfile v1 params <p> contract -
//!   brick-claim regfile v1 params <p>                brick-cite regfile v1 params <p>
//!        module-sha H kind comb requires <ids>            module regfile_16x4_r1w2 module-sha H
//!        claim-sha sha256:S                               claim-sha sha256:S relies <ids>
//!   end                                              end
//! ```
//!
//! ## The key, the slug and the id family
//!
//! The key of a brick claim is `(name, version, params, module-sha)`. `params` is a canonical
//! string (`key=value;key=value`, keys sorted, see [`canonical_params`]); `slug` is a short
//! id-safe digest of it ([`slug`]). Every row of a brick claim has an id of the family
//!
//! ```text
//!   gate/brick/<name>/<slug>/<obligation>        chip token: brick
//! ```
//!
//! `check_job_list` in `receipt` already requires `gate/<chip>/`; with the chip token `brick`
//! that *is* this family, so the engine needed no change to accept it. What this module adds
//! is the rule that the family and the tag agree ([`BrickTag::claim_prefix`]) and that the
//! chip token `brick` is used by brick rows only.
//!
//! ## The three new line shapes
//!
//! ```text
//!   ... label <l> kind <k|block> bounded <n|-> cites <ids|-> brick <name> v<N> params <p> contract <sha256:hex|->
//!   brick-claim <name> v<N> params <p> module-sha hnlf-sha256:<hex> kind <comb|seq> requires <id,id,...> claim-sha sha256:<hex>
//!   brick-cite  <name> v<N> params <p> module <M> module-sha hnlf-sha256:<hex> claim-sha sha256:<hex> relies <id,id,...>
//! ```
//!
//! * The **trailer** grows from the trio `kind bounded cites` to that trio plus the
//!   `brick ... contract ...` words, all or none. A slice-1 block row has no `kind`; a brick
//!   row always has the whole trailer (a trailer without a kind is not parseable), so such a
//!   row prints the kind `block`. Rows outside a brick never print `block`.
//! * `claim-sha` is the SHA-256 of the **receipt text lines of exactly the required rows**, in
//!   byte order of the row id, each followed by `\n` ([`claim_sha`]). Those lines carry the
//!   `spec` digest, the `iface` digests and the brick trailer, so the digest covers what was
//!   checked and under which assumptions.
//! * `brick-cite` has **no method, verdict or CNF**. It is not a row: it is a citation.
//!
//! Order inside a receipt is fixed: `claim` rows, then `brick-claim` lines (ascending by key),
//! then `brick-cite` lines. A line out of place is refused.
//!
//! ## What `check` refuses
//!
//! [`parse_receipt`] reads a receipt text and refuses a malformed line anywhere (a
//! [`BrickError`], never a panic); [`verify_claims`] recomputes every `brick-claim`;
//! [`verify_cite`] checks a chip's citation against a brick receipt: the key exists, the
//! `claim-sha` and `module-sha` agree, and what the chip relies on is a subset of the claim.
//! A claim that lacks an obligation its kind requires is refused **even if every row it lists
//! passes**, because the digest of an incomplete list is still a valid digest of that list.
//!
//! ## Spec digest over model files
//!
//! [`spec_source_of_files`] builds the byte string that `Claim::with_model_files` hashes into
//! `spec`: files sorted by name, each framed with its name and length. The single caller-given
//! string of `Claim::comb(id, source, ..)` is unchanged, so receipts that exist stay identical.

use crate::error::echo;
use crate::receipt::{
    domain_grammar, hex64, id_token, known_label, plain_u64, sha_id, token, RowKind, MAX_CITES,
};
use coding_adventures_sha256::sha256_hex;
use std::collections::BTreeSet;
use std::fmt;

/// The chip token of a brick receipt.
pub const BRICK_CHIP: &str = "brick";
/// The id family every brick row lives in.
pub const ID_FAMILY: &str = "gate/brick/";
/// The longest receipt line read (the same bound as the report's independent reader).
pub const MAX_LINE: usize = 8192;
/// The most rows a receipt holds (the same bound as the report's reader).
pub const MAX_ROWS: usize = 4096;
/// The most ids a `requires` or `relies` list holds (keeps a line under [`MAX_LINE`]).
pub const MAX_LIST: usize = 64;
/// The longest canonical `params` string.
pub const MAX_PARAMS: usize = 512;
/// The most model files one spec digest hashes.
pub const MAX_MODEL_FILES: usize = 64;
/// The most bytes of model source one spec digest hashes.
pub const MAX_MODEL_BYTES: usize = 4 << 20;

// ---------------------------------------------------------------------- the typed errors --

/// Why a brick line, a brick receipt or a citation is refused. Every variant is a refusal;
/// there is no "warning". The `&'static str` says *which position* was wrong, never echoing
/// hostile text; ids that are echoed go through [`echo`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrickError {
    /// The brick name is not lowercase kebab-case.
    Name(&'static str),
    /// The version is not `v<N>` with `N` a plain positive number.
    Version(&'static str),
    /// The `params` string is not canonical.
    Params(&'static str),
    /// The contract digest is not `sha256:<64 hex>` or `-`.
    Contract(&'static str),
    /// A claim row line is malformed (field, order or value).
    RowLine(&'static str),
    /// The brick trailer of a row is malformed.
    Trailer(&'static str),
    /// A `brick-claim` line is malformed.
    ClaimLine(&'static str),
    /// A `brick-cite` line is malformed.
    CiteLine(&'static str),
    /// The receipt as a whole is malformed (header, order of sections, bounds, chip rules).
    Receipt(&'static str),
    /// A row id is outside the family of its brick tag.
    IdFamily(String),
    /// A claim lists a row id the receipt does not hold for that brick key.
    UnknownRow(String),
    /// A cited key has no `brick-claim` line.
    UnknownClaim(String),
    /// The claim lacks an obligation its brick kind requires.
    MissingObligation(String),
    /// The shape of the rows is not the shape the declared brick kind allows.
    KindMismatch(&'static str),
    /// The recomputed `claim-sha` differs from the stated one.
    ClaimShaMismatch {
        /// The digest the line states.
        stated: String,
        /// The digest of the listed rows.
        computed: String,
    },
    /// The module digest of the claim, its rows or the citing chip disagree.
    ModuleShaMismatch(&'static str),
    /// A citation relies on an obligation the claim does not list.
    RelianceNotInClaim(String),
    /// A model-file list is not acceptable.
    ModelFiles(&'static str),
}

impl fmt::Display for BrickError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BrickError::Name(m) => write!(f, "brick name: {m}"),
            BrickError::Version(m) => write!(f, "brick version: {m}"),
            BrickError::Params(m) => write!(f, "brick params: {m}"),
            BrickError::Contract(m) => write!(f, "brick contract digest: {m}"),
            BrickError::RowLine(m) => write!(f, "receipt row: {m}"),
            BrickError::Trailer(m) => write!(f, "brick trailer: {m}"),
            BrickError::ClaimLine(m) => write!(f, "brick-claim line: {m}"),
            BrickError::CiteLine(m) => write!(f, "brick-cite line: {m}"),
            BrickError::Receipt(m) => write!(f, "brick receipt: {m}"),
            BrickError::IdFamily(id) => write!(f, "row id {id} is outside the brick id family"),
            BrickError::UnknownRow(id) => write!(f, "the claim lists {id}, which is not its row"),
            BrickError::UnknownClaim(k) => write!(f, "no brick-claim line for {k}"),
            BrickError::MissingObligation(id) => {
                write!(f, "the claim does not list the required obligation {id}")
            }
            BrickError::KindMismatch(m) => write!(f, "brick kind: {m}"),
            BrickError::ClaimShaMismatch { stated, computed } => write!(
                f,
                "claim-sha is {} but the listed rows digest to {}",
                echo(stated),
                echo(computed)
            ),
            BrickError::ModuleShaMismatch(m) => write!(f, "module-sha: {m}"),
            BrickError::RelianceNotInClaim(id) => {
                write!(
                    f,
                    "the citation relies on {id}, which the claim does not list"
                )
            }
            BrickError::ModelFiles(m) => write!(f, "model files: {m}"),
        }
    }
}

impl std::error::Error for BrickError {}

impl From<BrickError> for crate::error::Failure {
    /// A brick refusal is a structural finding (`HW10`).
    fn from(e: BrickError) -> Self {
        crate::error::Failure::finding(crate::error::Code::Hw10, e.to_string())
    }
}

// ------------------------------------------------------------- names, params and slugs --

/// A brick name: lowercase kebab-case, 1 to 64 bytes, starting with a letter, ending with a
/// letter or digit, no `--`, and none of the words a receipt may never contain.
pub fn name_grammar(name: &str) -> Result<(), BrickError> {
    let b = name.as_bytes();
    if b.is_empty() || b.len() > 64 {
        return Err(BrickError::Name("1 to 64 bytes"));
    }
    if !b[0].is_ascii_lowercase() {
        return Err(BrickError::Name("must start with a lowercase letter"));
    }
    if !b
        .iter()
        .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return Err(BrickError::Name("only [a-z0-9-]"));
    }
    if b[b.len() - 1] == b'-' || name.contains("--") {
        return Err(BrickError::Name("no trailing or doubled dash"));
    }
    if id_token("a brick name", name).is_err() {
        return Err(BrickError::Name("carries a word a receipt never contains"));
    }
    Ok(())
}

/// One value of a `params` pair: a decimal integer without leading zeros (booleans are `0` and
/// `1`), a lowercase enum token `[a-z][a-z0-9_]*`, or a blob digest `sha256:<64 hex>`.
fn param_value(v: &str) -> bool {
    if let Some(h) = v.strip_prefix("sha256:") {
        return h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    }
    let b = v.as_bytes();
    if b.is_empty() {
        return false;
    }
    if b.iter().all(u8::is_ascii_digit) {
        return b.len() == 1 || b[0] != b'0';
    }
    b[0].is_ascii_lowercase()
        && b.iter()
            .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

/// One key of a `params` pair: `[a-z][a-z0-9_]*`.
fn param_key(k: &str) -> bool {
    let b = k.as_bytes();
    !b.is_empty()
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

/// Whether `p` is a canonical `params` string (ING05 2.3): at least one `key=value` pair, keys
/// sorted in ASCII order without repeats, pairs joined by `;`, no spaces, at most
/// [`MAX_PARAMS`] bytes.
pub fn params_grammar(p: &str) -> Result<(), BrickError> {
    if p.is_empty() || p.len() > MAX_PARAMS {
        return Err(BrickError::Params("1 to 512 bytes"));
    }
    let mut last: Option<&str> = None;
    for pair in p.split(';') {
        let Some((k, v)) = pair.split_once('=') else {
            return Err(BrickError::Params("each pair is key=value"));
        };
        if !param_key(k) {
            return Err(BrickError::Params("a key is [a-z][a-z0-9_]*"));
        }
        if !param_value(v) {
            return Err(BrickError::Params(
                "a value is an integer, a lowercase token or sha256:<hex>",
            ));
        }
        if last.is_some_and(|l| l >= k) {
            return Err(BrickError::Params("keys sorted ascending, no repeats"));
        }
        last = Some(k);
    }
    Ok(())
}

/// Build the canonical `params` string from unsorted pairs: sorts by key and validates.
pub fn canonical_params(pairs: &[(&str, &str)]) -> Result<String, BrickError> {
    let mut sorted: Vec<&(&str, &str)> = pairs.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let text = sorted
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(";");
    params_grammar(&text)?;
    Ok(text)
}

/// The id component of a canonical `params` string (ING05 2.3): `<key><value>` for each pair,
/// non-alphanumerics dropped, lowercase, concatenated, when that is at most 40 bytes; otherwise
/// the first 12 hex digits of `sha256(params)`.
pub fn slug(params: &str) -> Result<String, BrickError> {
    params_grammar(params)?;
    let long: String = params
        .split(';')
        .flat_map(|pair| pair.chars())
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if long.len() <= 40 {
        Ok(long)
    } else {
        Ok(sha256_hex(params.as_bytes())[..12].to_string())
    }
}

// ------------------------------------------------------------------------ the brick tag --

/// The key (minus the hash) and contract digest that a brick row's trailer carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrickTag {
    /// Kebab-case name.
    pub name: String,
    /// The version `N` of `v<N>`, at least 1.
    pub version: u32,
    /// Canonical params.
    pub params: String,
    /// 64 hex digits of the contract digest, or `None` (printed `-`) until a contract exists.
    pub contract: Option<String>,
}

impl BrickTag {
    /// A validated tag.
    pub fn new(
        name: &str,
        version: u32,
        params: &str,
        contract: Option<&str>,
    ) -> Result<BrickTag, BrickError> {
        let tag = BrickTag {
            name: name.to_string(),
            version,
            params: params.to_string(),
            contract: contract.map(str::to_string),
        };
        tag.validate()?;
        Ok(tag)
    }

    /// The grammar of every part.
    pub fn validate(&self) -> Result<(), BrickError> {
        name_grammar(&self.name)?;
        if self.version == 0 {
            return Err(BrickError::Version("at least 1"));
        }
        params_grammar(&self.params)?;
        if let Some(c) = &self.contract {
            if hex64("a contract digest", c).is_err() {
                return Err(BrickError::Contract("64 lower-case hex digits or -"));
            }
        }
        Ok(())
    }

    /// `gate/brick/<name>/<slug>`: every row id of this brick claim starts with this, then `/`.
    pub fn claim_prefix(&self) -> Result<String, BrickError> {
        self.validate()?;
        Ok(format!("{ID_FAMILY}{}/{}", self.name, slug(&self.params)?))
    }

    /// The same key (contract excluded), for matching rows to a `brick-claim` line.
    fn same_key(&self, name: &str, version: u32, params: &str) -> bool {
        self.name == name && self.version == version && self.params == params
    }

    /// The seven words after the trio: `brick <name> v<N> params <p> contract <sha256:hex|->`.
    pub fn trailer(&self) -> Result<String, BrickError> {
        self.validate()?;
        let contract = self
            .contract
            .as_ref()
            .map_or_else(|| "-".to_string(), |c| format!("sha256:{c}"));
        Ok(format!(
            "brick {} v{} params {} contract {contract}",
            self.name, self.version, self.params
        ))
    }
}

/// `v<N>`: a plain positive number that fits `u32`.
fn version_word(w: &str) -> Result<u32, BrickError> {
    let Some(n) = w.strip_prefix('v') else {
        return Err(BrickError::Version("must be v<N>"));
    };
    match plain_u64(n) {
        Some(v) if v >= 1 && u32::try_from(v).is_ok() => Ok(u32::try_from(v).unwrap_or(1)),
        _ => Err(BrickError::Version("N is a plain number from 1")),
    }
}

/// Read the seven brick words of a trailer (`brick`, name, `vN`, `params`, p, `contract`, c).
fn tag_from_words(w: &[&str]) -> Result<BrickTag, BrickError> {
    let bad = |m| Err(BrickError::Trailer(m));
    if w.len() != 7 {
        return bad("the brick part is seven words");
    }
    if w[0] != "brick" || w[3] != "params" || w[5] != "contract" {
        return bad("the words are brick, name, v<N>, params, <p>, contract, <c>");
    }
    let contract = match w[6] {
        "-" => None,
        c => match c.strip_prefix("sha256:") {
            Some(h) if hex64("a contract digest", h).is_ok() => Some(h.to_string()),
            _ => return Err(BrickError::Contract("sha256:<64 hex> or -")),
        },
    };
    let tag = BrickTag {
        name: w[1].to_string(),
        version: version_word(w[2])?,
        params: w[4].to_string(),
        contract,
    };
    tag.validate()?;
    Ok(tag)
}

// ------------------------------------------------------------------------- row lines --

/// The fixed fields of a claim row, in file order (VER18 8.2): the same list the report's reader
/// keeps, written again.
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

/// One parsed `claim` row: what the brick checks need, plus the exact text (for `claim-sha`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowLine {
    /// The row id.
    pub id: String,
    /// The module name.
    pub module: String,
    /// `hnlf-sha256:<hex>` of the module as top.
    pub module_sha: String,
    /// The slice 2 kind (`None`: a block row).
    pub kind: Option<RowKind>,
    /// The ids the row cites.
    pub cites: Vec<String>,
    /// The method word (`enumerated`, `sat-drat`, `induction`).
    pub method: String,
    /// The brick trailer, if the row has one.
    pub brick: Option<BrickTag>,
    /// The line exactly as read.
    pub text: String,
}

fn kind_of(word: &str) -> Option<RowKind> {
    use RowKind::*;
    [
        Reset,
        InvariantBase,
        InvariantStep,
        Bmc,
        StepEquiv,
        ResetSecondForm,
        Refine,
    ]
    .into_iter()
    .find(|k| k.as_str() == word)
}

/// A number or `-`.
fn num_or_dash(w: &str) -> bool {
    w == "-" || plain_u64(w).is_some()
}

/// The `iface` field: `-` or 1 to 512 characters of `[A-Za-z0-9_=,./:+-]` (`K=1,inv=<hex>,...`).
fn iface_ok(w: &str) -> bool {
    !w.is_empty()
        && w.len() <= 512
        && w.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'_' | b'=' | b',' | b'.' | b'/' | b':' | b'+' | b'-')
        })
}

/// A digest or `-`.
fn hex_or_dash(w: &str) -> bool {
    w == "-" || hex64("a digest", w).is_ok()
}

/// An id or `-`.
fn id_or_dash(w: &str) -> bool {
    w == "-" || id_token("an id", w).is_ok()
}

/// Read one `claim` row, strictly: every field in order, every value in its grammar, the
/// trailer all or none (6 words without a brick, 13 with one).
pub fn parse_row_line(line: &str) -> Result<RowLine, BrickError> {
    let bad = |m| Err(BrickError::RowLine(m));
    if line.len() > MAX_LINE {
        return bad("the line is too long");
    }
    let words: Vec<&str> = line.split(' ').collect();
    if words
        .iter()
        .any(|w| w.is_empty() || !w.bytes().all(|b| b.is_ascii_graphic()))
    {
        return bad("an empty or unprintable word");
    }
    if words.len() < 2 || words[0] != "claim" {
        return bad("a row starts with `claim <id>`");
    }
    if id_token("a row id", words[1]).is_err() {
        return bad("the row id is not an identifier");
    }
    let rest = &words[2..];
    let head = FIELDS.len() * 2;
    let trio = 6;
    if rest.len() != head && rest.len() != head + trio && rest.len() != head + trio + 7 {
        return bad("the number of words after the id");
    }
    let mut value = std::collections::BTreeMap::new();
    for (pair, name) in rest
        .chunks(2)
        .zip(FIELDS.iter().chain(&["kind", "bounded", "cites"]))
    {
        if pair[0] != *name {
            return bad("a field is missing or out of order");
        }
        if pair.len() != 2 {
            return bad("a field has no value");
        }
        value.insert(*name, pair[1]);
    }
    let f = |k: &str| value.get(k).copied().unwrap_or("-");
    if sha_id("a netlist digest", f("netlist")).is_err()
        || sha_id("a module digest", f("module-sha")).is_err()
        || id_token("a module name", f("module")).is_err()
    {
        return bad("netlist, module or module-sha is malformed");
    }
    let (method, verdict) = (f("method"), f("verdict"));
    let fits = matches!(
        (method, verdict),
        ("enumerated", "enumerated-equal") | ("sat-drat" | "induction", "unsat")
    );
    if !fits {
        return bad("the method and the verdict do not fit");
    }
    let cnf = f("cnf");
    if !hex_or_dash(cnf) || (method == "enumerated") != (cnf == "-") {
        return bad("the cnf digest does not fit the method");
    }
    let numbers_ok = ["k", "cases", "and", "vars", "clauses", "control-index"]
        .iter()
        .all(|n| num_or_dash(f(n)));
    if !numbers_ok || (method == "induction") == (f("k") == "-") {
        return bad("a count field is not a plain number or -");
    }
    if domain_grammar(f("domain")).is_err()
        || hex64("a spec digest", f("spec")).is_err()
        || !hex_or_dash(f("abs"))
        || !iface_ok(f("iface"))
        || !id_or_dash(f("inv"))
        || !id_or_dash(f("reset"))
        || !id_or_dash(f("env"))
        || token("a collapse", f("collapsed")).is_err()
    {
        return bad("a digest, domain or id field is malformed");
    }
    let conj_ok = f("conj-controls") == "-"
        || f("conj-controls")
            .split_once('/')
            .is_some_and(|(a, b)| plain_u64(a).is_some() && plain_u64(b).is_some());
    if !matches!(f("control"), "sat" | "sat-reset-network" | "killed")
        || !conj_ok
        || !matches!(f("witness"), "witnessed" | "none")
        || !matches!(f("diff-start"), "-" | "loaded" | "reachable-only")
        || !known_label(&f("label").replace('_', " "))
    {
        return bad("the control, witness, diff-start or label is malformed");
    }
    let (kind, cites, brick) = if rest.len() == head {
        (None, Vec::new(), None)
    } else {
        let has_brick = rest.len() > head + trio;
        let kind = match f("kind") {
            "block" if has_brick => None,
            w => Some(kind_of(w).ok_or(BrickError::Trailer("an unknown kind"))?),
        };
        if !num_or_dash(f("bounded")) || f("bounded").len() > 10 {
            return Err(BrickError::Trailer("bounded is a number or -"));
        }
        let cites: Vec<String> = if f("cites") == "-" {
            Vec::new()
        } else {
            f("cites").split(',').map(str::to_string).collect()
        };
        if cites.len() > MAX_CITES || cites.iter().any(|c| id_token("a cited id", c).is_err()) {
            return Err(BrickError::Trailer("cites is a list of ids or -"));
        }
        if kind.is_none() && (f("bounded") != "-" || !cites.is_empty()) {
            return Err(BrickError::Trailer("a block row has no bound and no cites"));
        }
        let brick = if has_brick {
            Some(tag_from_words(&rest[head + trio..])?)
        } else {
            None
        };
        (kind, cites, brick)
    };
    if let Some(tag) = &brick {
        let prefix = format!("{}/", tag.claim_prefix()?);
        if !words[1].starts_with(&prefix) || words[1].len() == prefix.len() {
            return Err(BrickError::IdFamily(echo(words[1])));
        }
    }
    Ok(RowLine {
        id: words[1].to_string(),
        module: f("module").to_string(),
        module_sha: f("module-sha").to_string(),
        kind,
        cites,
        method: method.to_string(),
        brick,
        text: line.to_string(),
    })
}

// --------------------------------------------------------------- brick-claim / brick-cite --

/// Whether a brick is combinational or sequential, which decides what it must list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrickKind {
    /// No state: a functional `miter` row, and `exhaustive` when it exists.
    Comb,
    /// State: reset, the functional step row, every invariant base and step.
    Seq,
}

impl BrickKind {
    fn word(self) -> &'static str {
        match self {
            BrickKind::Comb => "comb",
            BrickKind::Seq => "seq",
        }
    }
}

/// The `brick-claim` line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimLine {
    /// Name, version, params (the contract digest is on the rows).
    pub name: String,
    /// `v<N>`.
    pub version: u32,
    /// Canonical params.
    pub params: String,
    /// `hnlf-sha256:<hex>` of the module as top.
    pub module_sha: String,
    /// Combinational or sequential.
    pub kind: BrickKind,
    /// The required row ids, strictly ascending.
    pub requires: Vec<String>,
    /// 64 hex digits.
    pub claim_sha: String,
}

/// The `brick-cite` line, in a chip's receipt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CiteLine {
    /// Name, version, params.
    pub name: String,
    /// `v<N>`.
    pub version: u32,
    /// Canonical params.
    pub params: String,
    /// The chip's module that instances the brick.
    pub module: String,
    /// `hnlf-sha256:<hex>` of that module as top.
    pub module_sha: String,
    /// 64 hex digits of the claim digest relied on.
    pub claim_sha: String,
    /// The obligations relied on, strictly ascending.
    pub relies: Vec<String>,
}

/// A strictly ascending, non-empty list of ids inside `prefix/`, at most [`MAX_LIST`].
fn id_list(
    word: &str,
    prefix: &str,
    err: fn(&'static str) -> BrickError,
) -> Result<Vec<String>, BrickError> {
    let ids: Vec<&str> = word.split(',').collect();
    if ids.is_empty() || ids.len() > MAX_LIST {
        return Err(err("the list holds 1 to 64 ids"));
    }
    for (k, id) in ids.iter().enumerate() {
        if id_token("a listed id", id).is_err() {
            return Err(err("a listed id is not an identifier"));
        }
        if !id.starts_with(prefix) || id.len() == prefix.len() {
            return Err(err("a listed id is outside the brick's id family"));
        }
        if k > 0 && ids[k - 1] >= *id {
            return Err(err("ids are strictly ascending"));
        }
    }
    Ok(ids.into_iter().map(str::to_string).collect())
}

fn sha_prefixed(w: &str, err: fn(&'static str) -> BrickError) -> Result<String, BrickError> {
    match w.strip_prefix("sha256:") {
        Some(h) if hex64("a digest", h).is_ok() => Ok(h.to_string()),
        _ => Err(err("a digest is sha256:<64 hex>")),
    }
}

fn hnlf(w: &str, err: fn(&'static str) -> BrickError) -> Result<String, BrickError> {
    if sha_id("a module digest", w).is_ok() {
        Ok(w.to_string())
    } else {
        Err(err("a module digest is hnlf-sha256:<64 hex>"))
    }
}

fn words_of(line: &str, err: fn(&'static str) -> BrickError) -> Result<Vec<&str>, BrickError> {
    if line.len() > MAX_LINE {
        return Err(err("the line is too long"));
    }
    let w: Vec<&str> = line.split(' ').collect();
    if w.iter()
        .any(|x| x.is_empty() || !x.bytes().all(|b| b.is_ascii_graphic()))
    {
        return Err(err("an empty or unprintable word"));
    }
    Ok(w)
}

/// Name, version and params of a key from words `[name, vN, "params", p]`.
fn key_words(
    w: &[&str],
    err: fn(&'static str) -> BrickError,
) -> Result<(String, u32, String), BrickError> {
    if w[2] != "params" {
        return Err(err("the key is <name> v<N> params <p>"));
    }
    name_grammar(w[0])?;
    let v = version_word(w[1])?;
    params_grammar(w[3])?;
    Ok((w[0].to_string(), v, w[3].to_string()))
}

impl ClaimLine {
    /// The line, after validating every part.
    pub fn render(&self) -> Result<String, BrickError> {
        name_grammar(&self.name)?;
        if self.version == 0 {
            return Err(BrickError::Version("at least 1"));
        }
        let prefix = format!(
            "{}/",
            BrickTag::new(&self.name, self.version, &self.params, None)?.claim_prefix()?
        );
        if sha_id("a module digest", &self.module_sha).is_err() {
            return Err(BrickError::ClaimLine("module-sha is hnlf-sha256:<64 hex>"));
        }
        if hex64("a digest", &self.claim_sha).is_err() {
            return Err(BrickError::ClaimLine("claim-sha is sha256:<64 hex>"));
        }
        let list = self.requires.join(",");
        // Re-parse the list with the same rules the reader applies, so a line that renders
        // is a line that reads.
        id_list(&list, &prefix, BrickError::ClaimLine)?;
        Ok(format!(
            "brick-claim {} v{} params {} module-sha {} kind {} requires {list} claim-sha sha256:{}",
            self.name,
            self.version,
            self.params,
            self.module_sha,
            self.kind.word(),
            self.claim_sha
        ))
    }

    /// Read a `brick-claim` line; the inverse of [`ClaimLine::render`].
    pub fn parse(line: &str) -> Result<ClaimLine, BrickError> {
        let w = words_of(line, BrickError::ClaimLine)?;
        if w.len() != 13 || w[0] != "brick-claim" {
            return Err(BrickError::ClaimLine("thirteen words from `brick-claim`"));
        }
        let (name, version, params) = key_words(&w[1..5], BrickError::ClaimLine)?;
        if w[5] != "module-sha" || w[7] != "kind" || w[9] != "requires" || w[11] != "claim-sha" {
            return Err(BrickError::ClaimLine(
                "the words are module-sha, kind, requires, claim-sha in that order",
            ));
        }
        let kind = match w[8] {
            "comb" => BrickKind::Comb,
            "seq" => BrickKind::Seq,
            _ => return Err(BrickError::ClaimLine("kind is comb or seq")),
        };
        let prefix = format!(
            "{}/",
            BrickTag::new(&name, version, &params, None)?.claim_prefix()?
        );
        Ok(ClaimLine {
            module_sha: hnlf(w[6], BrickError::ClaimLine)?,
            kind,
            requires: id_list(w[10], &prefix, BrickError::ClaimLine)?,
            claim_sha: sha_prefixed(w[12], BrickError::ClaimLine)?,
            name,
            version,
            params,
        })
    }

    /// `<name> v<N> params <p>`, for messages.
    pub fn key(&self) -> String {
        format!("{} v{} params {}", self.name, self.version, self.params)
    }
}

impl CiteLine {
    /// The line, after validating every part.
    pub fn render(&self) -> Result<String, BrickError> {
        let prefix = format!(
            "{}/",
            BrickTag::new(&self.name, self.version, &self.params, None)?.claim_prefix()?
        );
        if id_token("a module name", &self.module).is_err() {
            return Err(BrickError::CiteLine("the module is not an identifier"));
        }
        if sha_id("a module digest", &self.module_sha).is_err() {
            return Err(BrickError::CiteLine("module-sha is hnlf-sha256:<64 hex>"));
        }
        if hex64("a digest", &self.claim_sha).is_err() {
            return Err(BrickError::CiteLine("claim-sha is sha256:<64 hex>"));
        }
        let list = self.relies.join(",");
        id_list(&list, &prefix, BrickError::CiteLine)?;
        Ok(format!(
            "brick-cite {} v{} params {} module {} module-sha {} claim-sha sha256:{} relies {list}",
            self.name, self.version, self.params, self.module, self.module_sha, self.claim_sha
        ))
    }

    /// Read a `brick-cite` line.
    pub fn parse(line: &str) -> Result<CiteLine, BrickError> {
        let w = words_of(line, BrickError::CiteLine)?;
        if w.len() != 13 || w[0] != "brick-cite" {
            return Err(BrickError::CiteLine("thirteen words from `brick-cite`"));
        }
        let (name, version, params) = key_words(&w[1..5], BrickError::CiteLine)?;
        if w[5] != "module" || w[7] != "module-sha" || w[9] != "claim-sha" || w[11] != "relies" {
            return Err(BrickError::CiteLine(
                "the words are module, module-sha, claim-sha, relies in that order",
            ));
        }
        if id_token("a module name", w[6]).is_err() {
            return Err(BrickError::CiteLine("the module is not an identifier"));
        }
        let prefix = format!(
            "{}/",
            BrickTag::new(&name, version, &params, None)?.claim_prefix()?
        );
        Ok(CiteLine {
            module: w[6].to_string(),
            module_sha: hnlf(w[8], BrickError::CiteLine)?,
            claim_sha: sha_prefixed(w[10], BrickError::CiteLine)?,
            relies: id_list(w[12], &prefix, BrickError::CiteLine)?,
            name,
            version,
            params,
        })
    }
}

// ---------------------------------------------------------------------------- receipts --

/// A whole receipt as the brick checks read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrickReceipt {
    /// The chip token.
    pub chip: String,
    /// The `claim` rows, in file order.
    pub rows: Vec<RowLine>,
    /// The `brick-claim` lines (only in a brick receipt).
    pub claims: Vec<ClaimLine>,
    /// The `brick-cite` lines (only in a chip receipt).
    pub cites: Vec<CiteLine>,
}

/// Read a receipt, strictly. Refuses: a missing header or `end`, a section out of order, an
/// unparseable line, more rows than [`MAX_ROWS`], brick tags outside a `brick` receipt, a row
/// without a tag inside one, a `brick-claim` in a chip receipt, a `brick-cite` in a brick
/// receipt, claim lines not strictly ascending by key.
pub fn parse_receipt(text: &str) -> Result<BrickReceipt, BrickError> {
    let bad = |m| Err(BrickError::Receipt(m));
    let Some(body) = text.strip_suffix('\n') else {
        return bad("a receipt ends with a newline");
    };
    let lines: Vec<&str> = body.split('\n').collect();
    if lines.len() < 5 || lines[0] != "hw-proof 1" || lines[lines.len() - 1] != "end" {
        return bad("the header or `end` is missing");
    }
    let Some(chip) = lines[1].strip_prefix("chip ") else {
        return bad("the second line is `chip <name>`");
    };
    if chip.is_empty() || chip.len() > 64 || !chip.bytes().all(|b| b.is_ascii_graphic()) {
        return bad("the chip name is not a plain token");
    }
    if !lines[2].starts_with("budget ") || !lines[3].starts_with("enum-bits ") {
        return bad("the budget and enum-bits lines are missing");
    }
    let mut out = BrickReceipt {
        chip: chip.to_string(),
        rows: Vec::new(),
        claims: Vec::new(),
        cites: Vec::new(),
    };
    // Sections: 0 = rows, 1 = brick-claim, 2 = brick-cite. A line may only move forward.
    let mut section = 0;
    let body_lines = &lines[4..lines.len() - 1];
    if body_lines.len() > MAX_ROWS {
        return bad("too many lines");
    }
    for line in body_lines {
        let verb = line.split(' ').next().unwrap_or("");
        let at = match verb {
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
            0 => out.rows.push(parse_row_line(line)?),
            1 => {
                let c = ClaimLine::parse(line)?;
                if let Some(last) = out.claims.last() {
                    let a = (&last.name, last.version, &last.params);
                    if a >= (&c.name, c.version, &c.params) {
                        return bad("brick-claim lines are strictly ascending by key");
                    }
                }
                out.claims.push(c);
            }
            _ => out.cites.push(CiteLine::parse(line)?),
        }
    }
    let ids: BTreeSet<&str> = out.rows.iter().map(|r| r.id.as_str()).collect();
    if ids.len() != out.rows.len() {
        return bad("a row id appears twice");
    }
    let is_brick = chip == BRICK_CHIP;
    if is_brick {
        if out.rows.iter().any(|r| r.brick.is_none()) {
            return bad("every row of a brick receipt carries the brick trailer");
        }
        if !out.cites.is_empty() {
            return bad("a brick receipt cites nothing in this version");
        }
    } else if out.rows.iter().any(|r| r.brick.is_some()) || !out.claims.is_empty() {
        return bad("brick rows and brick-claim lines belong to the chip token `brick`");
    }
    Ok(out)
}

// ----------------------------------------------------------------------------- claim-sha --

/// The digest of a set of rows: `sha256` over each row's text followed by `\n`, rows in
/// ascending byte order of their ids. `rows` need not be sorted. A row id given twice is an
/// error: a digest must not depend on how many times a row is listed.
pub fn claim_sha(rows: &[&RowLine]) -> Result<String, BrickError> {
    let mut sorted: Vec<&&RowLine> = rows.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    if sorted.windows(2).any(|w| w[0].id == w[1].id) {
        return Err(BrickError::Receipt("a row is listed twice"));
    }
    let mut bytes = Vec::new();
    for r in sorted {
        bytes.extend_from_slice(r.text.as_bytes());
        bytes.push(b'\n');
    }
    Ok(sha256_hex(&bytes))
}

/// What a verified claim says, for the caller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedClaim {
    /// The line.
    pub line: ClaimLine,
    /// The contract digest the rows carry (`None`: `-`).
    pub contract: Option<String>,
}

/// The minimum a claim of `kind` must list, derived from the rows of its own key (ING05 2.2).
///
/// * `Comb`: the functional row `<P>/miter` (a `sat-drat` block row) must exist; `<P>/exhaustive`
///   is required exactly when the receipt has it ("when the enumerable domain fits"). No row of
///   the key may be a reset, invariant or step row.
/// * `Seq`: at least one `reset` row and one functional step row (a `step-equiv` row, or a block
///   `.../miter` row); every `reset`, `step-equiv`, `invariant-base`, `invariant-step` row and
///   every block `miter`/`exhaustive` row; each invariant base has its step and the other way
///   round; every `step-equiv` row cites a reset row and, if the key has invariants, a base and
///   its step. `P` is [`BrickTag::claim_prefix`].
fn required_ids(
    kind: BrickKind,
    prefix: &str,
    rows: &[&RowLine],
) -> Result<BTreeSet<String>, BrickError> {
    let stateful = |r: &&RowLine| {
        r.kind.is_some_and(|k| {
            !matches!(k, RowKind::Bmc | RowKind::Refine | RowKind::ResetSecondForm)
        })
    };
    let mut need = BTreeSet::new();
    match kind {
        BrickKind::Comb => {
            if rows.iter().any(stateful) {
                return Err(BrickError::KindMismatch(
                    "a comb brick has a reset, invariant or step row",
                ));
            }
            let miter = format!("{prefix}/miter");
            if !rows.iter().any(|r| r.id == miter && r.method == "sat-drat") {
                return Err(BrickError::MissingObligation(echo(&miter)));
            }
            need.insert(miter);
            let exhaustive = format!("{prefix}/exhaustive");
            if rows.iter().any(|r| r.id == exhaustive) {
                need.insert(exhaustive);
            }
        }
        BrickKind::Seq => {
            let mut resets = Vec::new();
            let mut functional = 0;
            let (mut bases, mut steps) = (BTreeSet::new(), BTreeSet::new());
            for r in rows {
                let stem = r.id.rsplit_once('/').map_or("", |(a, _)| a).to_string();
                match r.kind {
                    Some(RowKind::Reset) => {
                        resets.push(r.id.as_str());
                        need.insert(r.id.clone());
                    }
                    Some(RowKind::InvariantBase) => {
                        bases.insert(stem);
                        need.insert(r.id.clone());
                    }
                    Some(RowKind::InvariantStep) => {
                        steps.insert(stem);
                        need.insert(r.id.clone());
                    }
                    Some(RowKind::StepEquiv) => {
                        functional += 1;
                        need.insert(r.id.clone());
                    }
                    None if r.id.ends_with("/miter") || r.id.ends_with("/exhaustive") => {
                        functional += usize::from(r.id.ends_with("/miter"));
                        need.insert(r.id.clone());
                    }
                    _ => {}
                }
            }
            if resets.is_empty() {
                return Err(BrickError::MissingObligation(echo(&format!(
                    "{prefix}/.../reset"
                ))));
            }
            if functional == 0 {
                return Err(BrickError::MissingObligation(echo(&format!(
                    "{prefix}/.../miter"
                ))));
            }
            if bases != steps {
                return Err(BrickError::KindMismatch(
                    "an invariant base has no step, or a step no base",
                ));
            }
            for r in rows.iter().filter(|r| r.kind == Some(RowKind::StepEquiv)) {
                let cites_reset = r.cites.iter().any(|c| resets.contains(&c.as_str()));
                let cites_inv = bases.is_empty()
                    || r.cites.iter().any(|c| {
                        rows.iter()
                            .any(|x| &x.id == c && x.kind == Some(RowKind::InvariantBase))
                    });
                if !cites_reset || !cites_inv {
                    return Err(BrickError::KindMismatch(
                        "a step row must cite a reset row and, when the brick has invariants, an invariant base",
                    ));
                }
            }
        }
    }
    Ok(need)
}

/// Build the `brick-claim` line for one key from the rows of a freshly generated brick receipt:
/// `requires` is exactly the minimum its kind needs ([`required_ids`]), the module digest is the
/// rows', and `claim-sha` is their digest. This is what a generator writes; [`verify_claims`] is
/// what a checker recomputes, so the two cannot drift apart.
pub fn derive_claim(
    rows: &[RowLine],
    name: &str,
    version: u32,
    params: &str,
    kind: BrickKind,
) -> Result<ClaimLine, BrickError> {
    let tag = BrickTag::new(name, version, params, None)?;
    let prefix = tag.claim_prefix()?;
    let mine: Vec<&RowLine> = rows
        .iter()
        .filter(|r| {
            r.brick
                .as_ref()
                .is_some_and(|t| t.same_key(name, version, params))
        })
        .collect();
    let Some(first) = mine.first() else {
        return Err(BrickError::UnknownClaim(echo(&format!(
            "{name} v{version} params {params}"
        ))));
    };
    let need = required_ids(kind, &prefix, &mine)?;
    let chosen: Vec<&RowLine> = mine
        .iter()
        .copied()
        .filter(|r| need.contains(&r.id))
        .collect();
    Ok(ClaimLine {
        name: name.to_string(),
        version,
        params: params.to_string(),
        module_sha: first.module_sha.clone(),
        kind,
        requires: need.into_iter().collect(),
        claim_sha: claim_sha(&chosen)?,
    })
}

/// Insert extra lines (`brick-claim` lines, then `brick-cite` lines, already rendered) before
/// the closing `end` of a generated receipt. The receipt's own rows stay byte for byte.
pub fn with_lines(receipt: &str, lines: &[String]) -> Result<String, BrickError> {
    let Some(head) = receipt.strip_suffix("end\n") else {
        return Err(BrickError::Receipt(
            "a receipt ends with `end` and a newline",
        ));
    };
    let mut out = head.to_string();
    for l in lines {
        out.push_str(l);
        out.push('\n');
    }
    out.push_str("end\n");
    Ok(out)
}

/// Verify every `brick-claim` line of a brick receipt: its rows exist and agree on the module
/// digest and the contract, everything its kind requires is listed (a claim may list more),
/// every listed id is one of its rows, and `claim-sha` is the digest of exactly the listed rows.
/// Every row of the receipt must belong to some claim line.
pub fn verify_claims(receipt: &BrickReceipt) -> Result<Vec<VerifiedClaim>, BrickError> {
    if receipt.chip != BRICK_CHIP {
        return Err(BrickError::Receipt(
            "only a receipt of chip `brick` holds claims",
        ));
    }
    let ids: BTreeSet<&str> = receipt.rows.iter().map(|r| r.id.as_str()).collect();
    if ids.len() != receipt.rows.len() {
        return Err(BrickError::Receipt("a row id appears twice"));
    }
    let mut out = Vec::with_capacity(receipt.claims.len());
    let mut claimed_rows = 0;
    for c in &receipt.claims {
        let tag = BrickTag::new(&c.name, c.version, &c.params, None)?;
        let prefix = tag.claim_prefix()?;
        let mine: Vec<&RowLine> = receipt
            .rows
            .iter()
            .filter(|r| {
                r.brick
                    .as_ref()
                    .is_some_and(|t| t.same_key(&c.name, c.version, &c.params))
            })
            .collect();
        if mine.is_empty() {
            return Err(BrickError::UnknownClaim(echo(&c.key())));
        }
        claimed_rows += mine.len();
        if mine.iter().any(|r| r.module_sha != c.module_sha) {
            return Err(BrickError::ModuleShaMismatch(
                "a row of the claim is about a different module-as-top",
            ));
        }
        let contract = mine[0].brick.as_ref().and_then(|t| t.contract.clone());
        if mine
            .iter()
            .any(|r| r.brick.as_ref().and_then(|t| t.contract.clone()) != contract)
        {
            return Err(BrickError::Contract("the rows of one claim disagree"));
        }
        let need = required_ids(c.kind, &prefix, &mine)?;
        let listed: BTreeSet<&str> = c.requires.iter().map(String::as_str).collect();
        if let Some(m) = need.iter().find(|n| !listed.contains(n.as_str())) {
            return Err(BrickError::MissingObligation(echo(m)));
        }
        let mut chosen = Vec::with_capacity(c.requires.len());
        for id in &c.requires {
            match mine.iter().find(|r| &r.id == id) {
                Some(r) => chosen.push(*r),
                None => return Err(BrickError::UnknownRow(echo(id))),
            }
        }
        let computed = claim_sha(&chosen)?;
        if computed != c.claim_sha {
            return Err(BrickError::ClaimShaMismatch {
                stated: c.claim_sha.clone(),
                computed,
            });
        }
        out.push(VerifiedClaim {
            line: c.clone(),
            contract,
        });
    }
    if claimed_rows != receipt.rows.len() {
        return Err(BrickError::Receipt(
            "a row carries a brick key that no brick-claim line covers",
        ));
    }
    Ok(out)
}

/// Check one citation of a chip against the verified claims of a brick receipt: the key has a
/// claim, `claim-sha` and `module-sha` equal the claim's, and `relies` is a subset of the
/// claim's `requires`.
pub fn verify_cite<'a>(
    cite: &CiteLine,
    claims: &'a [VerifiedClaim],
) -> Result<&'a VerifiedClaim, BrickError> {
    let Some(found) = claims.iter().find(|v| {
        v.line.name == cite.name && v.line.version == cite.version && v.line.params == cite.params
    }) else {
        return Err(BrickError::UnknownClaim(echo(&format!(
            "{} v{} params {}",
            cite.name, cite.version, cite.params
        ))));
    };
    if found.line.claim_sha != cite.claim_sha {
        return Err(BrickError::ClaimShaMismatch {
            stated: cite.claim_sha.clone(),
            computed: found.line.claim_sha.clone(),
        });
    }
    if found.line.module_sha != cite.module_sha {
        return Err(BrickError::ModuleShaMismatch(
            "the citing chip's module is not the brick's module-as-top",
        ));
    }
    if let Some(id) = cite
        .relies
        .iter()
        .find(|r| !found.line.requires.contains(r))
    {
        return Err(BrickError::RelianceNotInClaim(echo(id)));
    }
    Ok(found)
}

/// Verify a chip receipt's citations against the brick receipts it is checked with. Every cite
/// must resolve (see [`verify_cite`]) in one of `bricks`, each of which is verified first.
pub fn verify_chip_cites(chip: &BrickReceipt, bricks: &[BrickReceipt]) -> Result<(), BrickError> {
    if chip.chip == BRICK_CHIP {
        return Err(BrickError::Receipt(
            "a brick receipt cites nothing in this version",
        ));
    }
    let mut all = Vec::new();
    for b in bricks {
        all.extend(verify_claims(b)?);
    }
    for c in &chip.cites {
        verify_cite(c, &all)?;
    }
    Ok(())
}

// ------------------------------------------------------------------- spec digest files --

/// The bytes that are hashed into a row's `spec` digest for a list of model files.
///
/// ```text
///   spec-files 1\n
///   file <name> <byte-length>\n<bytes>\n          (files in ascending byte order of name)
/// ```
///
/// Why framed rather than "sorted and concatenated": plain concatenation lets bytes move from
/// the end of one file to the start of the next without changing the digest, and lets two files
/// swap names. Naming and measuring each file makes the encoding injective. Why by name: the
/// brick registration lists its model files by path, and sorting by path is a defined order the
/// caller does not control. Names are `[A-Za-z0-9_./-]`, 1 to 256 bytes, unique; at most
/// [`MAX_MODEL_FILES`] files and [`MAX_MODEL_BYTES`] bytes in all.
///
/// A one-file list does **not** hash like the single string of `Claim::comb(id, source, ..)`:
/// that API is unchanged, so an existing receipt keeps its `spec` digest.
pub fn spec_source_of_files(files: &[(&str, &[u8])]) -> Result<Vec<u8>, BrickError> {
    let bad = |m| Err(BrickError::ModelFiles(m));
    if files.is_empty() || files.len() > MAX_MODEL_FILES {
        return bad("1 to 64 files");
    }
    let mut sorted: Vec<&(&str, &[u8])> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let mut total = 0usize;
    for (k, (name, bytes)) in sorted.iter().enumerate() {
        let name_ok = !name.is_empty()
            && name.len() <= 256
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b'-'));
        if !name_ok {
            return bad("a file name is 1 to 256 bytes of [A-Za-z0-9_./-]");
        }
        if k > 0 && sorted[k - 1].0 == *name {
            return bad("a file is listed twice");
        }
        total = total.saturating_add(bytes.len());
    }
    if total > MAX_MODEL_BYTES {
        return bad("more than 4 MiB of model source");
    }
    let mut out = b"spec-files 1\n".to_vec();
    for (name, bytes) in sorted {
        out.extend_from_slice(format!("file {name} {}\n", bytes.len()).as_bytes());
        out.extend_from_slice(bytes);
        out.push(b'\n');
    }
    Ok(out)
}
