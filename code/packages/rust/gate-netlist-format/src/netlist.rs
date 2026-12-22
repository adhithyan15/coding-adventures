//! HNL data model: Port, Net, NetSlice, Instance, Module, Netlist.
//!
//! Includes hand-written JSON reading and writing (stable schema) and structural validation rules R1-R11, R13
//! (plus R8-R10 via `crate::analysis`) and `Netlist::flatten`.

use std::collections::{BTreeMap, HashMap};

use crate::analysis::CellTable;
use crate::diag::{clip, q, Sink, MAX_DIAGNOSTICS_PER_RULE};
use crate::json::{
    as_array, as_members, as_string, as_u32, prescan, Emitter, Fields, JsonError, JsonNumber,
    JsonValue, ScanVerdict,
};

pub const SCHEMA_VERSION: &str = "0.1.0";

// ---------------------------------------------------------------------------
// Reading and writing JSON (hand-written; no serde)
// ---------------------------------------------------------------------------
//
// Every type below has two small functions: `read(&JsonValue)` builds it from
// a parsed value tree and `write(&self, &mut Emitter)` streams it out. The
// field order of every `write` is the field order the old serde derive used,
// and `tests/format_stability.rs` pins the bytes. The reading rules are the
// derive's, spelled out:
//
// * a known field that appears twice is an error;
// * an unknown field is ignored;
// * a missing field is an error unless the type has a default for it
//   (`format`, `version`, `level`, `connections`, `parameters`, `ports`,
//   `nets`, `instances`);
// * a value of the wrong JSON type is an error (`null` is never a default).

// ---------------------------------------------------------------------------
// Canonical output: maps are written with sorted keys
// ---------------------------------------------------------------------------
//
// The public fields are `HashMap`s (other crates build them), and a HashMap's
// iteration order changes from process to process. `to_json` must produce the
// same bytes for the same netlist every time (proofs and receipts bind to a
// hash of the text), so maps are written through a sorted view. (Objects
// inside `parameters` are `JsonValue`s, which the emitter also sorts.)

fn sorted<V>(m: &HashMap<String, V>) -> BTreeMap<&String, &V> {
    m.iter().collect()
}

// ---------------------------------------------------------------------------
// Strict maps: duplicate keys are an error
// ---------------------------------------------------------------------------
//
// A permissive reader silently keeps the LAST of two equal keys. Another
// reader of the same file may keep the FIRST, so a hostile document could show
// a reviewer one module and give the tools another (CWE-436, an
// interpretation conflict). Every map this crate reads - module names, pin
// connections, parameter objects - therefore rejects a repeated key, naming it
// (escaped) in the error.

/// Read the members of the object `v` as a map, refusing a repeated key and
/// any entry beyond `cap` (named `what` in the message).
fn strict_map<V>(
    v: &JsonValue,
    cap: usize,
    what: &str,
    mut read: impl FnMut(&str, &JsonValue) -> Result<V, JsonError>,
) -> Result<HashMap<String, V>, JsonError> {
    let mut out = HashMap::new();
    for (k, val) in as_members(v)? {
        // The value is read first, as the streaming reader did, so a bad
        // value is reported ahead of a limit or a duplicate on the same entry.
        let item = read(k, val)?;
        if out.len() >= cap {
            return Err(JsonError::new(format!("more than {cap} {what}")));
        }
        if out.contains_key(k) {
            return Err(JsonError::new(format!(
                "duplicate map key \"{}\"",
                sanitize_message(k)
            )));
        }
        out.insert(k.clone(), item);
    }
    Ok(out)
}

fn write_sorted_map<V>(
    e: &mut Emitter,
    m: &HashMap<String, V>,
    mut write: impl FnMut(&mut Emitter, &V) -> Result<(), JsonError>,
) -> Result<(), JsonError> {
    e.begin_object();
    for (k, v) in sorted(m) {
        e.key(k);
        write(e, v)?;
    }
    e.end_object();
    Ok(())
}

const PARAM_EXPECTED: &str = "an integer or a string of at most 256 bytes";

/// One instance parameter value: a JSON integer in the `i64` range or a string
/// of at most `MAX_NAME_LEN` bytes (spec: `parameters: dict[str, int | str]`).
/// Objects, arrays, floats, booleans and null are rejected at parse time, so
/// no nested value ever exists and a clone costs a known, small amount.
fn read_param_value(v: &JsonValue) -> Result<JsonValue, JsonError> {
    match v {
        JsonValue::Number(JsonNumber::Integer(n)) => Ok(JsonValue::from(*n)),
        JsonValue::Number(JsonNumber::UInteger(_)) => Err(JsonError::new(
            "a parameter integer is outside the i64 range",
        )),
        JsonValue::String(s) => {
            if s.len() > MAX_NAME_LEN {
                return Err(JsonError::new(format!(
                    "a parameter string of {} bytes exceeds the limit {MAX_NAME_LEN}",
                    s.len()
                )));
            }
            Ok(JsonValue::String(s.clone()))
        }
        other => Err(JsonError::new(format!(
            "invalid type: {}, expected {PARAM_EXPECTED}",
            crate::json::kind_of(other)
        ))),
    }
}

/// The `parameters` map of one instance: unique keys, at most
/// `MAX_PARAMS_PER_INSTANCE` entries, keys of at most `MAX_NAME_LEN` bytes.
fn read_params(v: &JsonValue) -> Result<HashMap<String, JsonValue>, JsonError> {
    strict_map(
        v,
        MAX_PARAMS_PER_INSTANCE,
        "parameters on one instance",
        |k, val| {
            let item = read_param_value(val)?;
            if k.len() > MAX_NAME_LEN {
                return Err(JsonError::new(format!(
                    "a parameter name of {} bytes exceeds the limit {MAX_NAME_LEN}",
                    k.len()
                )));
            }
            Ok(item)
        },
    )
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
/// Most arrays and objects (together) `from_json` accepts, counted by the
/// pre-scan *before* the value tree is built. Each non-empty container is one
/// heap allocation in the tree (about 128 bytes for an array, 224 for an
/// object, before allocator rounding), so without this a 4 MiB document of
/// `[[[[...]]]]` junk costs about 281 MB while a real netlist costs a few
/// MB. The densest real 4 MiB document measured (3-pin instances written by
/// `to_json`) has about 262,000 containers; 500,000 leaves about 1.9x room.
pub const MAX_JSON_CONTAINERS: usize = 500_000;
/// Most parameters one instance may carry.
pub const MAX_PARAMS_PER_INSTANCE: usize = 64;
/// Most parameters in a whole document, so cloning them in `flatten` (each
/// copy is charged `64 + key + value` bytes) stays inside the byte budget.
pub const MAX_PARAMS_TOTAL: u64 = 100_000;

// ---------------------------------------------------------------------------
// Direction
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Input,
    Output,
    Inout,
}

impl Direction {
    /// The spelling in JSON: lower case, nothing else is accepted.
    fn as_json(self) -> &'static str {
        match self {
            Direction::Input => "input",
            Direction::Output => "output",
            Direction::Inout => "inout",
        }
    }

    fn read(v: &JsonValue) -> Result<Self, JsonError> {
        match as_string(v)?.as_str() {
            "input" => Ok(Direction::Input),
            "output" => Ok(Direction::Output),
            "inout" => Ok(Direction::Inout),
            other => Err(JsonError::new(format!(
                "unknown variant `{}`, expected one of `input`, `output`, `inout`",
                sanitize_message(other)
            ))),
        }
    }
}

// ---------------------------------------------------------------------------
// Level
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Level {
    #[default]
    Generic,
    Stdcell,
    Mixed,
}

impl Level {
    fn as_json(&self) -> &'static str {
        match self {
            Level::Generic => "generic",
            Level::Stdcell => "stdcell",
            Level::Mixed => "mixed",
        }
    }

    fn read(v: &JsonValue) -> Result<Self, JsonError> {
        match as_string(v)?.as_str() {
            "generic" => Ok(Level::Generic),
            "stdcell" => Ok(Level::Stdcell),
            "mixed" => Ok(Level::Mixed),
            other => Err(JsonError::new(format!(
                "unknown variant `{}`, expected one of `generic`, `stdcell`, `mixed`",
                sanitize_message(other)
            ))),
        }
    }
}

// ---------------------------------------------------------------------------
// Port
// ---------------------------------------------------------------------------

/// JSON: `{"name": .., "dir": .., "width": ..}` (the direction's key is `dir`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    pub name: String,
    pub direction: Direction,
    pub width: u32,
}

impl Port {
    fn read(v: &JsonValue) -> Result<Self, JsonError> {
        let f = Fields::of(v, ["name", "dir", "width"], "struct Port")?;
        Ok(Self {
            name: as_string(f.require(0, "name")?)?,
            direction: Direction::read(f.require(1, "dir")?)?,
            width: as_u32(f.require(2, "width")?)?,
        })
    }

    fn write(&self, e: &mut Emitter) {
        e.begin_object();
        e.key("name");
        e.string(&self.name);
        e.key("dir");
        e.string(self.direction.as_json());
        e.key("width");
        e.uint(u64::from(self.width));
        e.end_object();
    }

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Net {
    pub name: String,
    pub width: u32,
}

impl Net {
    fn read(v: &JsonValue) -> Result<Self, JsonError> {
        let f = Fields::of(v, ["name", "width"], "struct Net")?;
        Ok(Self {
            name: as_string(f.require(0, "name")?)?,
            width: as_u32(f.require(1, "width")?)?,
        })
    }

    fn write(&self, e: &mut Emitter) {
        e.begin_object();
        e.key("name");
        e.string(&self.name);
        e.key("width");
        e.uint(u64::from(self.width));
        e.end_object();
    }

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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetSlice {
    pub net: String,
    pub bits: Vec<u32>,
}

impl NetSlice {
    fn read(v: &JsonValue) -> Result<Self, JsonError> {
        let f = Fields::of(v, ["net", "bits"], "struct NetSlice")?;
        let bits = as_array(f.require(1, "bits")?)?
            .iter()
            .map(as_u32)
            .collect::<Result<Vec<u32>, _>>()?;
        Ok(Self {
            net: as_string(f.require(0, "net")?)?,
            bits,
        })
    }

    fn write(&self, e: &mut Emitter) {
        e.begin_object();
        e.key("net");
        e.string(&self.net);
        e.key("bits");
        e.begin_array();
        for b in &self.bits {
            e.item();
            e.uint(u64::from(*b));
        }
        e.end_array();
        e.end_object();
    }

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

/// JSON: `{"name", "type", "connections", "parameters"}` (`cell_type` is
/// written as `type`; the last two default to empty maps when absent).
#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    pub name: String,
    pub cell_type: String,
    pub connections: HashMap<String, NetSlice>,
    /// Parameter values are `JsonValue`s (the in-repo, serde-free value type,
    /// re-exported as `gate_netlist_format::JsonValue`). A document may carry
    /// only integers and short strings; a hand-built netlist is checked by
    /// `validate`, which refuses anything else.
    pub parameters: HashMap<String, JsonValue>,
}

impl Instance {
    fn read(v: &JsonValue) -> Result<Self, JsonError> {
        let f = Fields::of(
            v,
            ["name", "type", "connections", "parameters"],
            "struct Instance",
        )?;
        let connections = match f.get(2) {
            Some(c) => strict_map(c, usize::MAX, "entries", |_, s| NetSlice::read(s))?,
            None => HashMap::new(),
        };
        let parameters = match f.get(3) {
            Some(p) => read_params(p)?,
            None => HashMap::new(),
        };
        Ok(Self {
            name: as_string(f.require(0, "name")?)?,
            cell_type: as_string(f.require(1, "type")?)?,
            connections,
            parameters,
        })
    }

    fn write(&self, e: &mut Emitter) -> Result<(), JsonError> {
        e.begin_object();
        e.key("name");
        e.string(&self.name);
        e.key("type");
        e.string(&self.cell_type);
        e.key("connections");
        write_sorted_map(e, &self.connections, |e, s| {
            s.write(e);
            Ok(())
        })?;
        e.key("parameters");
        write_sorted_map(e, &self.parameters, |e, v| e.value(v))?;
        e.end_object();
        Ok(())
    }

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

/// JSON: `{"ports", "nets", "instances"}`, each defaulting to empty. The
/// module's `name` is not written: it is the key in `Netlist::modules`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Module {
    pub name: String,
    pub ports: Vec<Port>,
    pub nets: Vec<Net>,
    pub instances: Vec<Instance>,
}

impl Module {
    /// Read a module body. The name is not in the body; `Netlist::from_json`
    /// fills it in from the map key afterwards.
    fn read(v: &JsonValue) -> Result<Self, JsonError> {
        let f = Fields::of(v, ["ports", "nets", "instances"], "struct Module")?;
        fn list<T>(
            v: Option<&JsonValue>,
            read: fn(&JsonValue) -> Result<T, JsonError>,
        ) -> Result<Vec<T>, JsonError> {
            match v {
                Some(v) => as_array(v)?.iter().map(read).collect(),
                None => Ok(Vec::new()),
            }
        }
        Ok(Self {
            name: String::new(),
            ports: list(f.get(0), Port::read)?,
            nets: list(f.get(1), Net::read)?,
            instances: list(f.get(2), Instance::read)?,
        })
    }

    fn write(&self, e: &mut Emitter) -> Result<(), JsonError> {
        e.begin_object();
        e.key("ports");
        e.begin_array();
        for p in &self.ports {
            e.item();
            p.write(e);
        }
        e.end_array();
        e.key("nets");
        e.begin_array();
        for n in &self.nets {
            e.item();
            n.write(e);
        }
        e.end_array();
        e.key("instances");
        e.begin_array();
        for i in &self.instances {
            e.item();
            i.write(e)?;
        }
        e.end_array();
        e.end_object();
        Ok(())
    }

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

/// JSON: `{"format", "version", "level", "top", "modules"}`. `format`,
/// `version` and `level` default to `"HNL"`, the crate's schema version and
/// `generic` when absent; `top` and `modules` are required.
#[derive(Debug, Clone, PartialEq)]
pub struct Netlist {
    pub format: String,
    pub version: String,
    pub level: Level,
    pub top: String,
    /// Module bodies keyed by name. In JSON the name is the map key, so each
    /// `Module`'s `name` field is not written.
    pub modules: HashMap<String, Module>,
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

    /// Compact JSON text. The same netlist always gives the same bytes (maps
    /// are written sorted). Fails only if a hand-built parameter holds a
    /// number JSON cannot spell, or nests absurdly deep.
    pub fn to_json(&self) -> Result<String, NetlistError> {
        self.write_json(false)
    }

    /// The same document, indented by two spaces.
    pub fn to_json_pretty(&self) -> Result<String, NetlistError> {
        self.write_json(true)
    }

    fn write_json(&self, pretty: bool) -> Result<String, NetlistError> {
        let mut e = Emitter::new(pretty);
        e.begin_object();
        e.key("format");
        e.string(&self.format);
        e.key("version");
        e.string(&self.version);
        e.key("level");
        e.string(self.level.as_json());
        e.key("top");
        e.string(&self.top);
        e.key("modules");
        write_sorted_map(&mut e, &self.modules, |e, m| m.write(e)).map_err(NetlistError::Json)?;
        e.end_object();
        Ok(e.finish())
    }

    fn read(v: &JsonValue) -> Result<Self, JsonError> {
        let f = Fields::of(
            v,
            ["format", "version", "level", "top", "modules"],
            "struct Netlist",
        )?;
        let format = match f.get(0) {
            Some(x) => as_string(x)?,
            None => "HNL".to_string(),
        };
        let version = match f.get(1) {
            Some(x) => as_string(x)?,
            None => SCHEMA_VERSION.to_string(),
        };
        let level = match f.get(2) {
            Some(x) => Level::read(x)?,
            None => Level::Generic,
        };
        let top = as_string(f.require(3, "top")?)?;
        // The (`MAX_MODULES` + 1)th module is refused as it is read. A 4 MiB
        // document of `"1a2b":{}` entries describes about 360 000 empty
        // modules, which would otherwise be built at about 108 MB.
        let modules = strict_map(f.require(4, "modules")?, MAX_MODULES, "modules", |k, m| {
            let mut module = Module::read(m)?;
            module.name = k.to_string();
            Ok(module)
        })?;
        Ok(Self {
            format,
            version,
            level,
            top,
            modules,
        })
    }

    pub fn from_json(s: &str) -> Result<Self, NetlistError> {
        if s.len() > MAX_JSON_BYTES {
            return Err(NetlistError::LimitExceeded(format!(
                "JSON document of {} bytes exceeds {MAX_JSON_BYTES}",
                s.len()
            )));
        }
        match prescan(s, MAX_JSON_DEPTH, MAX_JSON_CONTAINERS) {
            ScanVerdict::Fine => {}
            ScanVerdict::TooDeep => {
                return Err(NetlistError::LimitExceeded(format!(
                    "JSON nesting deeper than {MAX_JSON_DEPTH} levels"
                )));
            }
            ScanVerdict::TooManyContainers => {
                return Err(NetlistError::LimitExceeded(format!(
                    "JSON document with more than {MAX_JSON_CONTAINERS} arrays and objects"
                )));
            }
            ScanVerdict::NegativeZero => {
                return Err(NetlistError::Json(JsonError::new(
                    "invalid type: floating point number `-0`, expected an integer",
                )));
            }
        }
        let tree = crate::json::parse(s, MAX_JSON_DEPTH).map_err(NetlistError::Json)?;
        let nl = Self::read(&tree).map_err(NetlistError::Json)?;
        drop(tree);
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
        // Reading bypasses `Port::new`/`Net::new`, so enforce sane sizes here.
        if let Some(first) = check_limits(&nl, 1).into_iter().next() {
            return Err(NetlistError::LimitExceeded(first));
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
    /// built-in cells. See `crate::flatten` for the algorithm and the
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
    Json(JsonError),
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
                // A non-canonical `UInteger` that fits `i64` is an integer
                // too (the old reader's `is_i64()`), so the same value is
                // accepted however the parser happened to classify it.
                let ok = match v {
                    JsonValue::Number(JsonNumber::Integer(_)) => true,
                    JsonValue::Number(JsonNumber::UInteger(n)) => i64::try_from(*n).is_ok(),
                    JsonValue::String(t) => t.len() <= MAX_NAME_LEN,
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
