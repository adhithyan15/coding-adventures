//! HNL data model: Port, Net, NetSlice, Instance, Module, Netlist.
//!
//! Includes JSON serde (stable schema) and structural validation rules R1-R11, R13
//! (plus R8-R10 via [`crate::analysis`]) and `Netlist::flatten`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::cells::BUILTIN_CELL_TYPES;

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

struct StrictMapVisitor<V>(std::marker::PhantomData<V>);

impl<'de, V: Deserialize<'de>> serde::de::Visitor<'de> for StrictMapVisitor<V> {
    type Value = HashMap<String, V>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a map with unique keys")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
        let mut out = HashMap::new();
        while let Some((k, v)) = a.next_entry::<String, V>()? {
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
    d.deserialize_map(StrictMapVisitor(std::marker::PhantomData))
}

/// A JSON value whose objects (at every depth) reject duplicate keys.
struct StrictValue(serde_json::Value);

impl<'de> Deserialize<'de> for StrictValue {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde_json::Value;
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Value;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("any JSON value")
            }
            fn visit_unit<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }
            fn visit_bool<E>(self, b: bool) -> Result<Value, E> {
                Ok(Value::Bool(b))
            }
            fn visit_i64<E>(self, n: i64) -> Result<Value, E> {
                Ok(Value::from(n))
            }
            fn visit_u64<E>(self, n: u64) -> Result<Value, E> {
                Ok(Value::from(n))
            }
            fn visit_f64<E>(self, n: f64) -> Result<Value, E> {
                Ok(Value::from(n))
            }
            fn visit_str<E>(self, s: &str) -> Result<Value, E> {
                Ok(Value::String(s.to_string()))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut a: A) -> Result<Value, A::Error> {
                let mut v = Vec::new();
                while let Some(StrictValue(x)) = a.next_element()? {
                    v.push(x);
                }
                Ok(Value::Array(v))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, a: A) -> Result<Value, A::Error> {
                let m = StrictMapVisitor::<StrictValue>(std::marker::PhantomData).visit_map(a)?;
                Ok(Value::Object(m.into_iter().map(|(k, v)| (k, v.0)).collect()))
            }
        }
        d.deserialize_any(V).map(StrictValue)
    }
}

fn strict_params<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<HashMap<String, serde_json::Value>, D::Error> {
    let m: HashMap<String, StrictValue> = strict_map(d)?;
    Ok(m.into_iter().map(|(k, v)| (k, v.0)).collect())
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
pub const MAX_WIDTH: u32 = 1 << 16;
/// Largest total number of declared port + net bits in one module, and the
/// largest number of net bits a flattened netlist may contain.
pub const MAX_FLAT_BITS: u64 = 8_000_000;
/// Largest total number of declared port + net bits across all modules.
pub const MAX_TOTAL_BITS: u64 = 32_000_000;
/// Largest number of instances (user-module and built-in) `flatten` may
/// expand in total.
pub const MAX_FLAT_CELLS: u64 = 1_000_000;
/// Deepest module nesting `flatten` will follow.
pub const MAX_HIER_DEPTH: usize = 256;
/// Total elementary steps (connection bits resolved, port and net bits bound)
/// `flatten` may spend. Instances and bits alone under-count: one instance can
/// bind thousands of port bits, and every copy of it binds them again.
pub const MAX_FLAT_WORK: u64 = 50_000_000;
/// Bytes of names and cloned instance parameters a flattened netlist may emit.
pub const MAX_FLAT_BYTES: u64 = 256 * 1024 * 1024;
/// Longest allowed module, port, net, instance, pin or cell-type name, in
/// bytes. (Flattened names concatenate up to `MAX_HIER_DEPTH` of them.)
pub const MAX_NAME_LEN: usize = 256;
/// Largest JSON document `from_json` will parse. Callers should also cap what
/// they read from disk or the network to about this size *before* calling.
pub const MAX_JSON_BYTES: usize = 64 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Direction
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    #[serde(default, deserialize_with = "strict_map", serialize_with = "sorted_map")]
    pub connections: HashMap<String, NetSlice>,
    #[serde(default, deserialize_with = "strict_params", serialize_with = "sorted_map")]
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
    #[serde(deserialize_with = "strict_map", serialize_with = "sorted_map")]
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
        if let Some(first) = check_limits(&nl).into_iter().next() {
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
        if let Some(first) = check_limits(self).into_iter().next() {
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
        let bad = c.is_control()
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}');
        if bad {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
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

/// Check width and size limits of every module; one message per violation.
/// Deterministic (modules sorted by name).
pub(crate) fn check_limits(nl: &Netlist) -> Vec<String> {
    let mut out = Vec::new();
    let mut names: Vec<&String> = nl.modules.keys().collect();
    names.sort();
    let mut grand: u64 = 0;
    for name in names {
        let m = &nl.modules[name];
        let mut total: u64 = 0;
        let decls = m
            .ports
            .iter()
            .map(|p| ("port", &p.name, p.width))
            .chain(m.nets.iter().map(|n| ("net", &n.name, n.width)));
        for (kind, n, w) in decls {
            if w == 0 || w > MAX_WIDTH {
                out.push(format!(
                    "LIMIT: module {name:?}: {kind} {n:?} has width {w}, allowed 1..={MAX_WIDTH}"
                ));
            }
            total += u64::from(w);
        }
        if total > MAX_FLAT_BITS {
            out.push(format!(
                "LIMIT: module {name:?}: {total} declared bits exceed the limit {MAX_FLAT_BITS}"
            ));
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
        let mut long: Vec<(&str, usize)> = Vec::new();
        let mut note = |kind: &'static str, n: &str| {
            if n.len() > MAX_NAME_LEN {
                long.push((kind, n.len()));
            }
        };
        note("module name", name);
        for p in &m.ports {
            note("port name", &p.name);
        }
        for n in &m.nets {
            note("net name", &n.name);
        }
        for i in &m.instances {
            note("instance name", &i.name);
            note("cell type", &i.cell_type);
            for (pin, sl) in &i.connections {
                note("pin name", pin);
                note("connected net name", &sl.net);
            }
        }
        for (kind, len) in long.iter().take(100) {
            out.push(format!(
                "LIMIT: module {:?}: a {kind} of {len} bytes exceeds the limit {MAX_NAME_LEN}",
                name.chars().take(64).collect::<String>()
            ));
        }
    }
    out
}

fn validate_netlist(nl: &Netlist) -> ValidationReport {
    let mut report = ValidationReport::default();

    // R1 — top exists.
    if !nl.modules.contains_key(&nl.top) {
        report
            .errors
            .push(format!("R1: top module {:?} not in modules", nl.top));
        return report;
    }

    // Size limits first: the bit-level rules below allocate per net bit.
    let limit_errors = check_limits(nl);
    let too_big = !limit_errors.is_empty();
    report.errors.extend(limit_errors);

    for (mod_name, module) in &nl.modules {
        validate_module(mod_name, module, nl, &mut report);
    }

    // R8, R9, R10, R13 — bit-level driver and cycle analysis, per module.
    // Sorted so the diagnostics come out in a stable order.
    let mut names: Vec<&String> = nl.modules.keys().collect();
    names.sort();
    if !too_big {
        crate::analysis::check_connectivity(nl, &names, &mut report);
    }

    // R11 — no transitive self-instantiation.
    for mod_name in crate::analysis::recursive_modules(nl) {
        report.errors.push(format!(
            "R11: module {mod_name:?} transitively instantiates itself"
        ));
    }

    report
}

fn validate_module(mod_name: &str, module: &Module, nl: &Netlist, report: &mut ValidationReport) {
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
        report
            .errors
            .push(format!("module {mod_name:?}: duplicate port names"));
    }
    if net_names.len() != module.nets.len() {
        report
            .errors
            .push(format!("module {mod_name:?}: duplicate net names"));
    }

    for inst in &module.instances {
        // Resolve: builtin or user module.
        let (inst_inputs, inst_pin_set, inst_widths): (
            Vec<&str>,
            HashSet<&str>,
            HashMap<&str, u32>,
        ) = if let Some(sig) = BUILTIN_CELL_TYPES.get(inst.cell_type.as_str()) {
            let pins: HashSet<&str> = sig
                .inputs
                .iter()
                .chain(sig.outputs.iter())
                .copied()
                .collect();
            let widths: HashMap<&str, u32> = pins.iter().map(|&p| (p, sig.width(p))).collect();
            (sig.inputs.to_vec(), pins, widths)
        } else if let Some(user_mod) = nl.modules.get(&inst.cell_type) {
            let ports: HashSet<&str> = user_mod.ports.iter().map(|p| p.name.as_str()).collect();
            let inputs: Vec<&str> = user_mod
                .ports
                .iter()
                .filter(|p| p.direction == Direction::Input)
                .map(|p| p.name.as_str())
                .collect();
            let widths: HashMap<&str, u32> = user_mod
                .ports
                .iter()
                .map(|p| (p.name.as_str(), p.width))
                .collect();
            (inputs, ports, widths)
        } else {
            // R2 — unknown cell type.
            report.errors.push(format!(
                "R2: instance {mod_name}.{}: unknown cell type {:?}",
                inst.name, inst.cell_type
            ));
            continue;
        };

        // R3 — every input pin connected.
        for in_pin in &inst_inputs {
            if !inst.connections.contains_key(*in_pin) {
                report.errors.push(format!(
                    "R3: instance {mod_name}.{}: input pin {:?} not connected",
                    inst.name, in_pin
                ));
            }
        }

        for (conn_pin, conn_slice) in &inst.connections {
            // R4 — connection key is a real pin.
            if !inst_pin_set.contains(conn_pin.as_str()) {
                report.errors.push(format!(
                    "R4: instance {mod_name}.{}: pin {:?} not declared on {:?}",
                    inst.name, conn_pin, inst.cell_type
                ));
                continue;
            }

            // R5 — width compatibility.
            let expected = inst_widths.get(conn_pin.as_str()).copied().unwrap_or(1);
            if conn_slice.width() != expected {
                report.errors.push(format!(
                    "R5: instance {mod_name}.{}.{conn_pin}: \
                     width {} != expected {expected}",
                    inst.name,
                    conn_slice.width()
                ));
            }

            // R6 — net exists.
            let net_ok = net_names.contains(conn_slice.net.as_str())
                || port_names.contains(conn_slice.net.as_str());
            if !net_ok {
                report.errors.push(format!(
                    "R6: instance {mod_name}.{}.{conn_pin}: net {:?} not declared",
                    inst.name, conn_slice.net
                ));
                continue;
            }

            // R7 — bits in range.
            let target_width = net_widths
                .get(conn_slice.net.as_str())
                .or_else(|| port_widths.get(conn_slice.net.as_str()))
                .copied()
                .unwrap_or(0);
            for &bit in &conn_slice.bits {
                if bit >= target_width {
                    report.errors.push(format!(
                        "R7: instance {mod_name}.{}.{conn_pin}: \
                         bit {bit} out of range for {:?} (width {target_width})",
                        inst.name, conn_slice.net
                    ));
                }
            }
        }
    }
}
