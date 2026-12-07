//! HNL data model: Port, Net, NetSlice, Instance, Module, Netlist.
//!
//! Includes JSON serde (stable schema) and structural validation rules R1-R11, R13
//! (plus R8-R10 via [`crate::analysis`]) and `Netlist::flatten`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::analysis::CellTable;
use crate::diag::{clip, q, Sink, MAX_DIAGNOSTICS_PER_RULE};

pub const SCHEMA_VERSION: &str = "0.1.0";

// ---------------------------------------------------------------------------
// Canonical output: maps are written with sorted keys
// ---------------------------------------------------------------------------
//
// The public fields are `HashMap`s (other crates build them), and a HashMap's
// iteration order changes from process to process. `to_json` must produce the
// same bytes for the same netlist every time (proofs and receipts bind to a
// hash of the text), so maps are serialised through a sorted view. (Objects
// inside `parameters` are `serde_json::Value`, whose maps are already sorted.)

fn sorted_map<S, V>(m: &HashMap<String, V>, s: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
    V: Serialize,
{
    s.collect_map(m.iter().collect::<std::collections::BTreeMap<_, _>>())
}

// ---------------------------------------------------------------------------
// Strict maps: duplicate keys are an error
// ---------------------------------------------------------------------------
//
// serde's default map deserialisation silently keeps the LAST of two equal
// keys. Another reader of the same file may keep the FIRST, so a hostile
// document could show a reviewer one module and give the tools another
// (CWE-436, an interpretation conflict). Every map this crate reads - module
// names, pin connections, parameter objects at any depth - therefore rejects a
// repeated key, naming it (escaped) in the error.

struct StrictMapVisitor<V> {
    /// Most entries accepted; the entry after that is refused as it arrives,
    /// before anything is stored.
    cap: usize,
    what: &'static str,
    _v: std::marker::PhantomData<V>,
}

impl<'de, V: Deserialize<'de>> serde::de::Visitor<'de> for StrictMapVisitor<V> {
    type Value = HashMap<String, V>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a map with unique keys")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
        let mut out = HashMap::new();
        while let Some((k, v)) = a.next_entry::<String, V>()? {
            if out.len() >= self.cap {
                return Err(serde::de::Error::custom(format!(
                    "more than {} {}",
                    self.cap, self.what
                )));
            }
            if out.contains_key(&k) {
                return Err(serde::de::Error::custom(format!(
                    "duplicate map key \"{}\"",
                    sanitize_message(&k)
                )));
            }
            out.insert(k, v);
        }
        Ok(out)
    }
}

fn strict_map<'de, D, V>(d: D) -> Result<HashMap<String, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    V: Deserialize<'de>,
{
    d.deserialize_map(StrictMapVisitor {
        cap: usize::MAX,
        what: "entries",
        _v: std::marker::PhantomData,
    })
}

/// The `modules` map: like `strict_map`, but refuses the (`MAX_MODULES` + 1)th
/// module as it is read. A 4 MiB document of `"1a2b":{}` entries describes
/// about 360 000 empty modules, which parse into about 108 MB.
fn strict_modules<'de, D>(d: D) -> Result<HashMap<String, Module>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    d.deserialize_map(StrictMapVisitor {
        cap: MAX_MODULES,
        what: "modules",
        _v: std::marker::PhantomData,
    })
}

/// One instance parameter value: a JSON integer in the `i64` range or a string
/// of at most `MAX_NAME_LEN` bytes (spec: `parameters: dict[str, int | str]`).
/// Objects, arrays, floats, booleans and null are rejected at parse time, so
/// no nested value ever exists and a clone costs a known, small amount.
struct ParamValue(serde_json::Value);

const PARAM_EXPECTED: &str = "an integer or a string of at most 256 bytes";

impl<'de> Deserialize<'de> for ParamValue {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = serde_json::Value;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(PARAM_EXPECTED)
            }
            fn visit_i64<E>(self, n: i64) -> Result<Self::Value, E> {
                Ok(serde_json::Value::from(n))
            }
            fn visit_u64<E: serde::de::Error>(self, n: u64) -> Result<Self::Value, E> {
                match i64::try_from(n) {
                    Ok(n) => Ok(serde_json::Value::from(n)),
                    Err(_) => Err(E::custom("a parameter integer is outside the i64 range")),
                }
            }
            fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<Self::Value, E> {
                if s.len() > MAX_NAME_LEN {
                    return Err(E::custom(format!(
                        "a parameter string of {} bytes exceeds the limit {MAX_NAME_LEN}",
                        s.len()
                    )));
                }
                Ok(serde_json::Value::String(s.to_string()))
            }
        }
        d.deserialize_any(V).map(ParamValue)
    }
}

/// The `parameters` map of one instance: unique keys, at most
/// `MAX_PARAMS_PER_INSTANCE` entries, keys of at most `MAX_NAME_LEN` bytes.
fn strict_params<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<HashMap<String, serde_json::Value>, D::Error> {
    struct V;
    impl<'de> serde::de::Visitor<'de> for V {
        type Value = HashMap<String, serde_json::Value>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a map of at most 64 parameters with unique keys")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut a: A,
        ) -> Result<Self::Value, A::Error> {
            let mut out = HashMap::new();
            while let Some((k, v)) = a.next_entry::<String, ParamValue>()? {
                if k.len() > MAX_NAME_LEN {
                    return Err(serde::de::Error::custom(format!(
                        "a parameter name of {} bytes exceeds the limit {MAX_NAME_LEN}",
                        k.len()
                    )));
                }
                if out.len() >= MAX_PARAMS_PER_INSTANCE {
                    return Err(serde::de::Error::custom(format!(
                        "more than {MAX_PARAMS_PER_INSTANCE} parameters on one instance"
                    )));
                }
                if out.contains_key(&k) {
                    return Err(serde::de::Error::custom(format!(
                        "duplicate map key \"{}\"",
                        sanitize_message(&k)
                    )));
                }
                out.insert(k, v.0);
            }
            Ok(out)
        }
    }
    d.deserialize_map(V)
}

// ---------------------------------------------------------------------------
// Resource limits
// ---------------------------------------------------------------------------
//
// Netlists arrive as JSON from outside, and a tiny document can describe an
// astronomically large circuit: a net of width 4294967295, or twenty modules
// that each instantiate the next one twice (2^20 copies of the leaf). Every
// analysis here is bit-by-bit, so these limits bound memory and time *before*
// anything is allocated. They are enforced by `from_json`, `validate` and
// `flatten`.

/// Largest allowed width of one port or net, in bits (and the smallest is 1).
pub const MAX_WIDTH: u32 = 4_096;
/// Largest total number of declared port + net bits in one module, and the
/// largest number of net bits a flattened netlist may contain.
pub const MAX_FLAT_BITS: u64 = 1_000_000;
/// Most modules a netlist may define. About 10x the largest planned
/// hierarchy (a few hundred module definitions). The Rust `hnl-builder`
/// crate (#21018, landing after this one) uses the same value as its default
/// `Limits::max_modules`. It bounds the per-module bookkeeping (parsed
/// `Module` records, one `PinTable` each) that no bit or byte budget sees: an
/// empty module costs about 300 bytes resident for 9 bytes of JSON.
pub const MAX_MODULES: usize = 4_096;
/// Largest total number of declared port + net bits across all modules.
pub const MAX_TOTAL_BITS: u64 = 4_000_000;
/// Largest number of instances (user-module and built-in) `flatten` may
/// expand in total.
pub const MAX_FLAT_CELLS: u64 = 100_000;
/// Deepest module nesting `flatten` will follow.
pub const MAX_HIER_DEPTH: usize = 64;
/// Total elementary steps (connection bits resolved, port and net bits bound)
/// `flatten` may spend. Instances and bits alone under-count: one instance can
/// bind thousands of port bits, and every copy of it binds them again.
pub const MAX_FLAT_WORK: u64 = 5_000_000;
/// Charged memory `flatten` may hold: names, cloned instance parameters, and a
/// realistic per-net (128 B), per-bound-bit (24 B) and per-scope-entry (64 B)
/// cost. Peak heap stays well under 256 MB (see the README table).
pub const MAX_FLAT_BYTES: u64 = 128 * 1024 * 1024;
/// Longest allowed module, port, net, instance, pin or cell-type name, in
/// bytes. (Flattened names concatenate up to `MAX_HIER_DEPTH` of them.)
pub const MAX_NAME_LEN: usize = 256;
/// Largest JSON document `from_json` will parse. Callers should also cap what
/// they read from disk or the network to about this size *before* calling.
pub const MAX_JSON_BYTES: usize = 4 * 1024 * 1024;
/// Deepest array/object nesting `from_json` accepts. A real HNL document is
/// 8 levels deep and parameters are scalars, so 12 leaves slack. It is checked
/// by an iterative pre-scan before the (recursive) parser runs.
pub const MAX_JSON_DEPTH: usize = 12;
/// Most parameters one instance may carry.
pub const MAX_PARAMS_PER_INSTANCE: usize = 64;
/// Most parameters in a whole document, so cloning them in `flatten` (each
/// copy is charged `64 + key + value` bytes) stays inside the byte budget.
pub const MAX_PARAMS_TOTAL: u64 = 100_000;

/// Deepest nesting of `s` as JSON text, found by an iterative scan that
/// skips string contents (so brackets inside strings do not count). Stops as
/// soon as the depth passes `limit`.
fn json_depth_exceeds(s: &str, limit: usize) -> bool {
    let (mut depth, mut in_str, mut esc) = (0usize, false, false);
    for &b in s.as_bytes() {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'[' | b'{' => {
                depth += 1;
                if depth > limit {
                    return true;
                }
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Direction
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Input,
    Output,
    Inout,
}

// ---------------------------------------------------------------------------
// Level
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    Generic,
    Stdcell,
    Mixed,
}

// ---------------------------------------------------------------------------
// Port
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    pub name: String,
    #[serde(rename = "dir")]
    pub direction: Direction,
    pub width: u32,
}

impl Port {
    pub fn new(name: impl Into<String>, direction: Direction, width: u32) -> Self {
        assert!(width >= 1, "port width must be >= 1");
        Self {
            name: name.into(),
            direction,
            width,
        }
    }
}

// ---------------------------------------------------------------------------
// Net
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Net {
    pub name: String,
    pub width: u32,
}

impl Net {
    pub fn new(name: impl Into<String>, width: u32) -> Self {
        assert!(width >= 1, "net width must be >= 1");
        Self {
            name: name.into(),
            width,
        }
    }
}

// ---------------------------------------------------------------------------
// NetSlice
// ---------------------------------------------------------------------------

/// A connection to specific bits of a named net or port.
///
/// A 1-bit connection to net `a` bit 0: `NetSlice { net: "a", bits: [0] }`.
/// A 4-bit connection to net `sum` bits 3:0: `bits: [3,2,1,0]` (MSB-first).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetSlice {
    pub net: String,
    pub bits: Vec<u32>,
}

impl NetSlice {
    pub fn single(net: impl Into<String>, bit: u32) -> Self {
        Self {
            net: net.into(),
            bits: vec![bit],
        }
    }

    /// Bits `msb` down to `lsb`, as a descending list. Panics if the span exceeds
    /// `MAX_WIDTH` (like `Port::new`, a caller bug, and it also keeps this
    /// helper from allocating billions of entries).
    pub fn range(net: impl Into<String>, msb: u32, lsb: u32) -> Self {
        assert!(
            msb < lsb || msb - lsb < MAX_WIDTH,
            "NetSlice::range span exceeds MAX_WIDTH"
        );
        let bits = (lsb..=msb).rev().collect();
        Self {
            net: net.into(),
            bits,
        }
    }

    pub fn width(&self) -> u32 {
        // Saturating, never truncating: a slice with more than u32::MAX bits
        // must not wrap around to a small, plausible width.
        u32::try_from(self.bits.len()).unwrap_or(u32::MAX)
    }
}

// ---------------------------------------------------------------------------
// Instance
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instance {
    pub name: String,
    #[serde(rename = "type")]
    pub cell_type: String,
    #[serde(
        default,
        deserialize_with = "strict_map",
        serialize_with = "sorted_map"
    )]
    pub connections: HashMap<String, NetSlice>,
    #[serde(
        default,
        deserialize_with = "strict_params",
        serialize_with = "sorted_map"
    )]
    pub parameters: HashMap<String, serde_json::Value>,
}

impl Instance {
    pub fn new(name: impl Into<String>, cell_type: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            cell_type: cell_type.into(),
            connections: HashMap::new(),
            parameters: HashMap::new(),
        }
    }

    pub fn connect(mut self, pin: impl Into<String>, slice: NetSlice) -> Self {
        self.connections.insert(pin.into(), slice);
        self
    }
}

// ---------------------------------------------------------------------------
// Module
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Module {
    #[serde(skip)]
    pub name: String,
    #[serde(default)]
    pub ports: Vec<Port>,
    #[serde(default)]
    pub nets: Vec<Net>,
    #[serde(default)]
    pub instances: Vec<Instance>,
}

impl Module {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Default::default()
        }
    }

    pub fn port(&self, name: &str) -> Option<&Port> {
        self.ports.iter().find(|p| p.name == name)
    }

    pub fn net(&self, name: &str) -> Option<&Net> {
        self.nets.iter().find(|n| n.name == name)
    }
}

// ---------------------------------------------------------------------------
// Netlist
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Netlist {
    #[serde(rename = "format", default = "default_format")]
    pub format: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub level: Level,
    pub top: String,
    /// Module bodies keyed by name. During serde the name comes from the
    /// map key, so each `Module`'s `name` field is skipped in JSON.
    #[serde(deserialize_with = "strict_modules", serialize_with = "sorted_map")]
    pub modules: HashMap<String, Module>,
}

fn default_format() -> String {
    "HNL".to_string()
}
fn default_version() -> String {
    SCHEMA_VERSION.to_string()
}

impl Netlist {
    pub fn new(top: impl Into<String>) -> Self {
        Self {
            format: "HNL".to_string(),
            version: SCHEMA_VERSION.to_string(),
            level: Level::Generic,
            top: top.into(),
            modules: HashMap::new(),
        }
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(s: &str) -> Result<Self, NetlistError> {
        if s.len() > MAX_JSON_BYTES {
            return Err(NetlistError::LimitExceeded(format!(
                "JSON document of {} bytes exceeds {MAX_JSON_BYTES}",
                s.len()
            )));
        }
        if json_depth_exceeds(s, MAX_JSON_DEPTH) {
            return Err(NetlistError::LimitExceeded(format!(
                "JSON nesting deeper than {MAX_JSON_DEPTH} levels"
            )));
        }
        let mut nl: Self = serde_json::from_str(s).map_err(NetlistError::Json)?;
        if nl.format != "HNL" {
            return Err(NetlistError::BadFormat(nl.format));
        }
        let file_major = nl.version.split('.').next().unwrap_or("0");
        let lib_major = SCHEMA_VERSION.split('.').next().unwrap_or("0");
        if file_major != lib_major {
            return Err(NetlistError::VersionMismatch {
                file: nl.version.clone(),
                lib: SCHEMA_VERSION.to_string(),
            });
        }
        // serde bypasses `Port::new`/`Net::new`, so enforce sane sizes here.
        if let Some(first) = check_limits(&nl, 1).into_iter().next() {
            return Err(NetlistError::LimitExceeded(first));
        }
        // Restore module names from map keys.
        for (name, module) in &mut nl.modules {
            module.name = name.clone();
        }
        Ok(nl)
    }

    pub fn stats(&self) -> NetlistStats {
        let mut cell_counts: HashMap<String, usize> = HashMap::new();
        let mut total_cells = 0;
        let mut total_nets = 0;
        for module in self.modules.values() {
            total_nets += module.nets.len();
            for inst in &module.instances {
                *cell_counts.entry(inst.cell_type.clone()).or_insert(0) += 1;
                total_cells += 1;
            }
        }
        NetlistStats {
            cell_counts,
            total_cells,
            total_nets,
        }
    }

    /// Inline every instance of a user module into the top module.
    ///
    /// Returns a new netlist whose only module is `top`, containing only
    /// built-in cells. See [`crate::flatten`] for the algorithm and the
    /// naming scheme (`inst_subinst_net`). Flattening a flat netlist returns
    /// an identical copy.
    ///
    /// Errors: unknown top, unknown module/cell type, recursion, width
    /// mismatch, or a connection naming an undeclared net / pin / bit.
    pub fn flatten(&self) -> Result<Netlist, NetlistError> {
        if let Some(first) = check_limits(self, 1).into_iter().next() {
            return Err(NetlistError::LimitExceeded(first));
        }
        crate::flatten::flatten_module(self, &self.top)
    }

    pub fn validate(&self) -> ValidationReport {
        let mut r = validate_netlist(self);
        // Diagnostics embed names from the document: neutralise control characters.
        for m in r.errors.iter_mut().chain(r.warnings.iter_mut()) {
            *m = sanitize_message(m);
        }
        r
    }
}

// ---------------------------------------------------------------------------
// Stats + Error
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct NetlistStats {
    pub cell_counts: HashMap<String, usize>,
    pub total_cells: usize,
    pub total_nets: usize,
}

#[derive(Debug)]
pub enum NetlistError {
    Json(serde_json::Error),
    BadFormat(String),
    VersionMismatch {
        file: String,
        lib: String,
    },
    /// `flatten`: the `top` module is not in `modules`.
    UnknownTop(String),
    /// `flatten`: an instance names neither a built-in cell nor a module.
    UnknownModule {
        instance: String,
        module: String,
    },
    /// `flatten`: a module (transitively) instantiates itself (rule R11).
    Recursive(String),
    /// `flatten`: a connection's width differs from its pin's width (rule R5).
    WidthMismatch(String),
    /// `flatten`: a connection is structurally broken (rules R4/R6/R7).
    Malformed(String),
    /// A documented resource limit (width, bits, cells, depth) was exceeded.
    LimitExceeded(String),
}

/// Longest diagnostic (in characters) the library will hand back.
pub const MAX_MESSAGE_CHARS: usize = 1024;

/// Make a diagnostic safe to print or log: control characters (newline, NUL,
/// ESC for ANSI sequences, ...) and Unicode bidi/zero-width controls are
/// shown as `\u{..}` escapes, and the text is cut at `MAX_MESSAGE_CHARS`.
/// Names come from untrusted documents and appear in messages, so without
/// this a name such as `"x\n[ERROR] forged"` could forge log lines or
/// terminal output (CWE-117).
pub(crate) fn sanitize_message(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(MAX_MESSAGE_CHARS) + 8);
    for (n, c) in s.chars().enumerate() {
        if n >= MAX_MESSAGE_CHARS {
            out.push('…');
            break;
        }
        let bad = c.is_control() || is_invisible_format_char(c);
        if bad {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// Characters that print as nothing or reorder text, and so can hide or fake
/// content in a log line (the "Trojan Source" family, CWE-117/CWE-451). Listed
/// explicitly rather than by Unicode category, so the set is reviewable and
/// needs no extra dependency.
fn is_invisible_format_char(c: char) -> bool {
    matches!(
        c,
        '\u{061C}'                    // Arabic letter mark (bidi)
        | '\u{180E}'                  // Mongolian vowel separator
        | '\u{200B}'..='\u{200F}'    // zero-width space/joiners, LRM, RLM
        | '\u{2028}' | '\u{2029}'    // line / paragraph separator
        | '\u{202A}'..='\u{202E}'    // bidi embeddings and overrides
        | '\u{2060}'..='\u{206F}'    // word joiner, invisible operators, deprecated format chars, isolates
        | '\u{FEFF}'                  // byte-order mark / zero-width no-break space
        | '\u{FFF9}'..='\u{FFFB}'    // interlinear annotation
        | '\u{00AD}'                  // soft hyphen
        | '\u{034F}'                  // combining grapheme joiner
        | '\u{115F}' | '\u{1160}' | '\u{3164}' | '\u{FFA0}' // Hangul fillers
        | '\u{2800}'                  // braille blank
        | '\u{FE00}'..='\u{FE0F}'    // variation selectors
        | '\u{1D173}'..='\u{1D17A}'  // musical formatting characters
        | '\u{00A0}' | '\u{202F}' | '\u{3000}' | '\u{2000}'..='\u{200A}' // non-breaking and exotic spaces
        | '\u{E0000}'..='\u{E007F}'  // tags block
        | '\u{17B4}' | '\u{17B5}'    // Khmer inherent vowels
        | '\u{180B}'..='\u{180D}'   // Mongolian free variation selectors
        | '\u{1680}' | '\u{205F}'    // Ogham space mark, medium mathematical space
        | '\u{E0100}'..='\u{E01EF}' // variation selectors supplement
        | '\u{1BCA0}'..='\u{1BCA3}' // shorthand format controls
    )
}

impl std::fmt::Display for NetlistError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            NetlistError::Json(e) => format!("JSON: {e}"),
            NetlistError::BadFormat(fmt) => format!("not an HNL document (format={fmt:?})"),
            NetlistError::VersionMismatch { file, lib } => {
                format!("HNL version mismatch: file={file}, lib={lib}")
            }
            NetlistError::UnknownTop(m) => format!("top module {m:?} not in modules"),
            NetlistError::UnknownModule { instance, module } => {
                format!("instance {instance}: unknown cell type or module {module:?}")
            }
            NetlistError::Recursive(m) => {
                format!("module {m:?} transitively instantiates itself")
            }
            NetlistError::WidthMismatch(m) => format!("width mismatch: {m}"),
            NetlistError::Malformed(m) => format!("malformed netlist: {m}"),
            NetlistError::LimitExceeded(m) => format!("resource limit exceeded: {m}"),
        };
        f.write_str(&sanitize_message(&msg))
    }
}

impl std::error::Error for NetlistError {}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct ValidationReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ValidationReport {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Check width and size limits of every module; one message per violation,
/// returning as soon as `cap` messages are collected (so `cap == 1` stops at
/// the first violation without scanning the rest). Deterministic (modules
/// sorted by name). The work is one pass over the declarations: O(input).
pub(crate) fn check_limits(nl: &Netlist, cap: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // First, before anything is sorted or allocated per module.
    if nl.modules.len() > MAX_MODULES {
        out.push(format!(
            "LIMIT: {} modules exceed the limit {MAX_MODULES}",
            nl.modules.len()
        ));
        return out;
    }
    let mut names: Vec<&String> = nl.modules.keys().collect();
    names.sort();
    let mut grand: u64 = 0;
    let mut params_total: u64 = 0;
    for name in names {
        let m = &nl.modules[name];
        let shown = q(name);
        let mut total: u64 = 0;
        let decls = m
            .ports
            .iter()
            .map(|p| ("port", &p.name, p.width))
            .chain(m.nets.iter().map(|n| ("net", &n.name, n.width)));
        for (kind, n, w) in decls {
            if w == 0 || w > MAX_WIDTH {
                out.push(format!(
                    "LIMIT: module {shown}: {kind} {} has width {w}, allowed 1..={MAX_WIDTH}",
                    q(n)
                ));
                if out.len() >= cap {
                    return out;
                }
            }
            total += u64::from(w);
        }
        if total > MAX_FLAT_BITS {
            out.push(format!(
                "LIMIT: module {shown}: {total} declared bits exceed the limit {MAX_FLAT_BITS}"
            ));
            if out.len() >= cap {
                return out;
            }
        }

        grand += total;
        if grand > MAX_TOTAL_BITS {
            out.push(format!(
                "LIMIT: more than {MAX_TOTAL_BITS} declared bits in the whole netlist"
            ));
            return out;
        }

        // Name lengths: flattened names concatenate up to MAX_HIER_DEPTH of
        // these, so each one must stay short. Only lengths are reported.
        if too_long(&mut out, cap, &shown, "module name", name) {
            return out;
        }
        for p in &m.ports {
            if too_long(&mut out, cap, &shown, "port name", &p.name) {
                return out;
            }
        }
        for n in &m.nets {
            if too_long(&mut out, cap, &shown, "net name", &n.name) {
                return out;
            }
        }
        for i in &m.instances {
            if too_long(&mut out, cap, &shown, "instance name", &i.name)
                || too_long(&mut out, cap, &shown, "cell type", &i.cell_type)
            {
                return out;
            }
            for (pin, sl) in &i.connections {
                if too_long(&mut out, cap, &shown, "pin name", pin)
                    || too_long(&mut out, cap, &shown, "connected net name", &sl.net)
                {
                    return out;
                }
            }
            // Programmatic netlists skip the parser's checks, so enforce
            // the parameter shape here too.
            params_total += i.parameters.len() as u64;
            if i.parameters.len() > MAX_PARAMS_PER_INSTANCE {
                out.push(format!(
                    "LIMIT: module {shown}: instance {} has {} parameters (limit {MAX_PARAMS_PER_INSTANCE})",
                    q(&i.name),
                    i.parameters.len()
                ));
                if out.len() >= cap {
                    return out;
                }
            }
            for (k, v) in i.parameters.iter().take(MAX_PARAMS_PER_INSTANCE + 1) {
                let ok = match v {
                    serde_json::Value::Number(n) => n.is_i64(),
                    serde_json::Value::String(t) => t.len() <= MAX_NAME_LEN,
                    _ => false,
                };
                if !ok || k.len() > MAX_NAME_LEN {
                    out.push(format!(
                        "LIMIT: module {shown}: instance {} has a parameter that is not an integer or a string of at most {MAX_NAME_LEN} bytes",
                        q(&i.name)
                    ));
                    if out.len() >= cap {
                        return out;
                    }
                    break;
                }
            }
            if params_total > MAX_PARAMS_TOTAL {
                out.push(format!(
                    "LIMIT: more than {MAX_PARAMS_TOTAL} parameters in the whole netlist"
                ));
                return out;
            }
        }
    }
    out
}

/// Record a LIMIT message if `n` is longer than `MAX_NAME_LEN`; `true` once
/// `cap` messages are held. Only the length is reported.
fn too_long(out: &mut Vec<String>, cap: usize, shown: &str, kind: &str, n: &str) -> bool {
    if n.len() > MAX_NAME_LEN {
        out.push(format!(
            "LIMIT: module {shown}: a {kind} of {} bytes exceeds the limit {MAX_NAME_LEN}",
            n.len()
        ));
        return out.len() >= cap;
    }
    false
}

fn validate_netlist(nl: &Netlist) -> ValidationReport {
    let mut sink = Sink::new();

    // Module count first: everything below builds per-module tables.
    if nl.modules.len() > MAX_MODULES {
        sink.error("LIMIT", || {
            format!(
                "LIMIT: {} modules exceed the limit {MAX_MODULES}",
                nl.modules.len()
            )
        });
        return sink.finish();
    }

    // R1 — top exists.
    if !nl.modules.contains_key(&nl.top) {
        sink.error("R1", || {
            format!("R1: top module {} not in modules", q(&nl.top))
        });
        return sink.finish();
    }

    // Size limits first: the bit-level rules below allocate per net bit.
    // (One more than the per-rule cap, so the sink can tell it was cut.)
    let limit_errors = check_limits(nl, MAX_DIAGNOSTICS_PER_RULE + 1);
    let too_big = !limit_errors.is_empty();
    for e in limit_errors {
        sink.error("LIMIT", || e);
    }

    // Sorted, so that the diagnostics (and which ones survive the caps) are
    // the same on every run.
    let mut names: Vec<&String> = nl.modules.keys().collect();
    names.sort();
    let table = CellTable::new(nl);
    for mod_name in &names {
        sink.begin(mod_name);
        validate_module(mod_name, &nl.modules[*mod_name], &table, &mut sink);
    }

    // R8, R9, R10, R13 — bit-level driver and cycle analysis, per module.
    if !too_big {
        crate::analysis::check_connectivity(nl, &names, &table, &mut sink);
    }

    // R11 — no transitive self-instantiation.
    sink.begin("");
    for mod_name in crate::analysis::recursive_modules(nl) {
        if !sink.error("R11", || {
            format!(
                "R11: module {} transitively instantiates itself",
                q(mod_name)
            )
        }) {
            break;
        }
    }

    sink.finish()
}

/// Rules R2-R7 for one module. Every per-instance cost is O(that instance's
/// connections): pin lookups go through the shared [`CellTable`] (built once
/// per netlist), never through a per-instance copy of the cell's pin list.
fn validate_module(mod_name: &str, module: &Module, table: &CellTable, sink: &mut Sink) {
    use std::collections::HashSet;

    let port_names: HashSet<&str> = module.ports.iter().map(|p| p.name.as_str()).collect();
    let net_names: HashSet<&str> = module.nets.iter().map(|n| n.name.as_str()).collect();
    // Name -> width maps (first declaration wins, as `Module::net`/`port` do):
    // a linear search per connection made R7 quadratic in the module size.
    let mut net_widths: HashMap<&str, u32> = HashMap::new();
    for n in &module.nets {
        net_widths.entry(n.name.as_str()).or_insert(n.width);
    }
    let mut port_widths: HashMap<&str, u32> = HashMap::new();
    for p in &module.ports {
        port_widths.entry(p.name.as_str()).or_insert(p.width);
    }

    if port_names.len() != module.ports.len() {
        sink.error("DUP", || {
            format!("module {}: duplicate port names", q(mod_name))
        });
    }
    if net_names.len() != module.nets.len() {
        sink.error("DUP", || {
            format!("module {}: duplicate net names", q(mod_name))
        });
    }

    let m = clip(mod_name);
    for inst in &module.instances {
        let iname = || clip(&inst.name);
        // Resolve: builtin or user module.
        let Some(cell) = table.get(&inst.cell_type) else {
            // R2 — unknown cell type.
            sink.error("R2", || {
                format!(
                    "R2: instance {m}.{}: unknown cell type {}",
                    iname(),
                    q(&inst.cell_type)
                )
            });
            continue;
        };

        // R3 — every input pin connected. Only the cell's INPUT pins are
        // walked (`cell.inputs`), and the walk stops at the first suppressed
        // report, so one instance costs at most (its connections + 1) steps:
        // a pin that is present is one of the instance's own connections.
        // (Walking all pins made 100 000 instances of a 200 000-output module
        // cost 20 000 000 000 steps.)
        for &pi in &cell.inputs {
            let pin = &cell.pins[pi as usize];
            if !inst.connections.contains_key(pin.name)
                && !sink.error("R3", || {
                    format!(
                        "R3: instance {m}.{}: input pin {} not connected",
                        iname(),
                        q(pin.name)
                    )
                })
            {
                break;
            }
        }

        // Sorted by pin name: HashMap order is arbitrary, and with the caps
        // *which* violations are reported must not depend on it.
        let mut conns: Vec<(&String, &NetSlice)> = inst.connections.iter().collect();
        conns.sort_unstable_by(|a, b| a.0.cmp(b.0));
        for (conn_pin, conn_slice) in conns {
            // R4 — connection key is a real pin.
            let Some((_, pin)) = cell.get(conn_pin) else {
                sink.error("R4", || {
                    format!(
                        "R4: instance {m}.{}: pin {} not declared on {}",
                        iname(),
                        q(conn_pin),
                        q(&inst.cell_type)
                    )
                });
                continue;
            };

            // R5 — width compatibility.
            let expected = pin.width;
            if conn_slice.width() != expected {
                sink.error("R5", || {
                    format!(
                        "R5: instance {m}.{}.{}: width {} != expected {expected}",
                        iname(),
                        clip(conn_pin),
                        conn_slice.width()
                    )
                });
            }

            // R6 — net exists.
            let net_ok = net_names.contains(conn_slice.net.as_str())
                || port_names.contains(conn_slice.net.as_str());
            if !net_ok {
                sink.error("R6", || {
                    format!(
                        "R6: instance {m}.{}.{}: net {} not declared",
                        iname(),
                        clip(conn_pin),
                        q(&conn_slice.net)
                    )
                });
                continue;
            }

            // R7 — bits in range.
            let target_width = net_widths
                .get(conn_slice.net.as_str())
                .or_else(|| port_widths.get(conn_slice.net.as_str()))
                .copied()
                .unwrap_or(0);
            for &bit in &conn_slice.bits {
                if bit >= target_width
                    && !sink.error("R7", || {
                        format!(
                            "R7: instance {m}.{}.{}: bit {bit} out of range for {} (width {target_width})",
                            iname(),
                            clip(conn_pin),
                            q(&conn_slice.net)
                        )
                    })
                {
                    break;
                }
            }
        }
    }
}
