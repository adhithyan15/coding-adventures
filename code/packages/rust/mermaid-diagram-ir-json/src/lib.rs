//! # mermaid-diagram-ir-json
//!
//! The MD04 bridge: Mermaid source text in, one JSON document out, shaped like
//! the TypeScript `GraphDiagram` that `diagram-layout-graph` consumes.
//!
//! ```text
//! &str --> size bound --> sha256 --> XML-legal check --> detect family
//!      --> parse (panic contained) --> bounds + validation --> wire model
//!      --> deterministic JSON text
//! ```
//!
//! ## Authority
//!
//! This crate is a pure function.  It never opens a file, reads the clock or
//! environment, spawns a process or writes to a stream (CLAUDE.md rules
//! 16-19).  The CLI (`code/programs/rust/mermaid-to-diagram-ir`) owns all host
//! I/O and hands this crate a `&str`.
//!
//! ## One rule above all: never partial output
//!
//! Every path returns exactly one complete envelope.  If any bound is crossed
//! or any value fails validation, the envelope is an `error` that says why; the
//! diagram is never truncated, "repaired" or half-emitted.
//!
//! See `code/specs/MD04-mermaid-diagram-ir-bridge.md` for the full contract.

#![forbid(unsafe_code)]

mod json;

use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};

use diagram_ir::{
    DiagramDirection, DiagramLabel, DiagramShape, DiagramStyle, EdgeKind, GraphDiagram, GraphEdge,
    GraphGroup, GraphNode,
};
use json::Json;
use mermaid_parser::{
    detect_mermaid_type, parse_any_mermaid, MermaidDiagram, MermaidDiagramType, ParseError,
};

/// Wire format version.  Bump on any non-additive change (MD04).
pub const SCHEMA_VERSION: i64 = 1;
/// Bridge (this crate) name and version, recorded in every envelope.
pub const BRIDGE_NAME: &str = "mermaid-diagram-ir-json";
pub const BRIDGE_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Families this slice can transport, in the order they appear in the envelope.
pub const SUPPORTED_FAMILIES: [&str; 2] = ["flowchart", "state"];

/// Structural limits.  Passed in by the caller (dependency injection); the
/// defaults are the numbers MD04 documents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub max_input_bytes: usize,
    pub max_nodes: usize,
    pub max_edges: usize,
    pub max_groups: usize,
    /// Unicode scalar values per label/title/class/icon string.
    pub max_label_chars: usize,
    /// Bytes per node/group/edge id.
    pub max_id_bytes: usize,
    /// Group nesting depth; a top-level group has depth 1.
    pub max_nesting_depth: usize,
    pub max_output_bytes: usize,
}

impl Default for Bounds {
    fn default() -> Self {
        Bounds {
            max_input_bytes: 65_536,
            max_nodes: 500,
            max_edges: 1_000,
            max_groups: 128,
            max_label_chars: 500,
            max_id_bytes: 128,
            max_nesting_depth: 8,
            max_output_bytes: 4_194_304,
        }
    }
}

/// Which kind of envelope was produced; the CLI maps this to an exit code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Unsupported,
    Error,
}

/// The finished result: the envelope text and its status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversion {
    pub status: Status,
    /// Compact JSON followed by one `\n`.
    pub json: String,
    /// The same document, pretty printed (also ends with `\n`).
    pub pretty: String,
}

/// A structured failure, rendered as the envelope's `error` member.
#[derive(Clone, Debug, PartialEq, Eq)]
struct BridgeError {
    code: &'static str,
    message: String,
    span: Option<(usize, usize)>,
    bound: Option<(&'static str, usize, usize)>,
}

impl BridgeError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        BridgeError {
            code,
            message: message.into(),
            span: None,
            bound: None,
        }
    }

    fn at(mut self, line: usize, column: usize) -> Self {
        self.span = Some((line, column));
        self
    }

    fn exceeded(name: &'static str, limit: usize, actual: usize) -> Self {
        BridgeError {
            code: "bound_exceeded",
            message: format!("{name} is {limit}; input needs {actual}"),
            span: None,
            bound: Some((name, limit, actual)),
        }
    }

    fn to_json(&self) -> Json {
        let mut members = vec![
            ("code", Json::str(self.code)),
            ("message", Json::str(&self.message)),
        ];
        if let Some((line, column)) = self.span {
            members.push((
                "span",
                Json::Obj(vec![
                    ("line", Json::Int(line as i64)),
                    ("column", Json::Int(column as i64)),
                ]),
            ));
        }
        if let Some((name, limit, actual)) = self.bound {
            members.push((
                "bound",
                Json::Obj(vec![
                    ("name", Json::str(name)),
                    ("limit", Json::Int(limit as i64)),
                    ("actual", Json::Int(actual as i64)),
                ]),
            ));
        }
        Json::Obj(members)
    }
}

/// The non-error outcomes of the pipeline.
enum Outcome {
    Diagram(&'static str, Json),
    Unsupported(String),
}

/// Convert Mermaid source to the MD04 envelope.
///
/// Always returns a complete, valid envelope; see the module docs.
pub fn convert(source: &str, bounds: &Bounds) -> Conversion {
    let bytes = source.len();
    let mut hash = None;
    let outcome = if bytes > bounds.max_input_bytes {
        // Refuse before spending any work (not even hashing) on it.
        Err(BridgeError::exceeded(
            "max_input_bytes",
            bounds.max_input_bytes,
            bytes,
        ))
    } else {
        hash = Some(coding_adventures_sha256::sha256_hex(source.as_bytes()));
        run(source, bounds)
    };

    let (status, tail) = match outcome {
        Ok(Outcome::Diagram(family, diagram)) => (
            Status::Ok,
            vec![
                ("status", Json::str("ok")),
                ("family", Json::str(family)),
                ("diagram", diagram),
            ],
        ),
        Ok(Outcome::Unsupported(family)) => (
            Status::Unsupported,
            vec![
                ("status", Json::str("unsupported")),
                ("family", Json::Str(family)),
                ("reason", Json::str("family_not_supported")),
                (
                    "supported_families",
                    Json::Arr(SUPPORTED_FAMILIES.iter().map(|f| Json::str(f)).collect()),
                ),
            ],
        ),
        Err(error) => (
            Status::Error,
            vec![("status", Json::str("error")), ("error", error.to_json())],
        ),
    };

    let mut envelope = envelope_head(bytes, hash);
    envelope.extend(tail);
    let doc = Json::Obj(envelope);
    let (mut json, mut pretty) = (doc.to_compact(), doc.to_pretty());

    // The output bound is checked on the finished text.  If it trips, the
    // replacement is a small error envelope, never a truncated diagram.
    if status == Status::Ok && json.len() + 1 > bounds.max_output_bytes {
        let error =
            BridgeError::exceeded("max_output_bytes", bounds.max_output_bytes, json.len() + 1);
        let mut head = envelope_head(bytes, Some(sha(source)));
        head.push(("status", Json::str("error")));
        head.push(("error", error.to_json()));
        let doc = Json::Obj(head);
        json = doc.to_compact();
        pretty = doc.to_pretty();
        json.push('\n');
        pretty.push('\n');
        return Conversion {
            status: Status::Error,
            json,
            pretty,
        };
    }
    json.push('\n');
    pretty.push('\n');
    Conversion {
        status,
        json,
        pretty,
    }
}

fn sha(source: &str) -> String {
    coding_adventures_sha256::sha256_hex(source.as_bytes())
}

fn envelope_head(bytes: usize, hash: Option<String>) -> Vec<(&'static str, Json)> {
    let mut source = vec![("bytes", Json::Int(bytes as i64))];
    if let Some(hash) = hash {
        source.push(("sha256", Json::Str(hash)));
    }
    vec![
        ("schema_version", Json::Int(SCHEMA_VERSION)),
        (
            "bridge",
            Json::Obj(vec![
                ("name", Json::str(BRIDGE_NAME)),
                ("version", Json::str(BRIDGE_VERSION)),
            ]),
        ),
        (
            "parser",
            Json::Obj(vec![
                ("name", Json::str("mermaid-parser")),
                ("version", Json::str(mermaid_parser::VERSION)),
                (
                    "mermaid_compat",
                    Json::str(mermaid_parser::MERMAID_COMPATIBILITY_BASELINE),
                ),
            ]),
        ),
        ("source", Json::Obj(source)),
    ]
}

// ---------------------------------------------------------------------------
// Pipeline
// ---------------------------------------------------------------------------

fn run(source: &str, bounds: &Bounds) -> Result<Outcome, BridgeError> {
    reject_xml_illegal(source)?;

    // Detection and parsing both run inside `catch_unwind`: the grammar-driven
    // lexer `expect`s on input it cannot tokenise, and a panic must become a
    // diagnostic, not take down the build that embeds us.
    let family = match contained(|| detect_mermaid_type(source))? {
        Ok(family) => family,
        Err(e) => {
            return Err(BridgeError::new("unknown_diagram_type", e.message).at(e.line, e.col));
        }
    };
    let name = match family {
        MermaidDiagramType::Flowchart => "flowchart",
        MermaidDiagramType::State => "state",
        other => return Ok(Outcome::Unsupported(other.canonical_id().to_string())),
    };

    let parsed: Result<MermaidDiagram, ParseError> = contained(|| parse_any_mermaid(source))?;
    let graph = match parsed {
        Ok(MermaidDiagram::Graph(graph)) => graph,
        Ok(_) => {
            return Err(BridgeError::new(
                "parse_error",
                "parser returned a non-graph IR for a graph family",
            ));
        }
        Err(e) => return Err(BridgeError::new("parse_error", e.message).at(e.line, e.col)),
    };

    if family == MermaidDiagramType::Flowchart {
        reject_reserved_flowchart_ids(&graph)?;
    }
    let diagram = map_graph(&graph, bounds)?;
    Ok(Outcome::Diagram(name, diagram))
}

/// Run `f`, converting a panic into `parser_rejected`.
fn contained<T>(f: impl FnOnce() -> T) -> Result<T, BridgeError> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|payload| {
        let text = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("parser panicked");
        let message: String = text.chars().take(200).collect();
        let mut error = BridgeError::new(
            "parser_rejected",
            format!("the parser cannot read this input: {message}"),
        );
        if let Some((line, column)) = span_in_text(text) {
            error = error.at(line, column);
        }
        error
    })
}

/// Find the first `<digits>:<digits>` in a panic message such as
/// "LexerError at 3:5: Unexpected sequence '-'".
fn span_in_text(text: &str) -> Option<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() && (i == 0 || !chars[i - 1].is_ascii_digit()) {
            let mut j = i;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            if j + 1 < chars.len() && chars[j] == ':' && chars[j + 1].is_ascii_digit() {
                let mut k = j + 1;
                while k < chars.len() && chars[k].is_ascii_digit() {
                    k += 1;
                }
                let line: String = chars[i..j].iter().collect();
                let column: String = chars[j + 1..k].iter().collect();
                if let (Ok(line), Ok(column)) = (line.parse(), column.parse()) {
                    return Some((line, column));
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    None
}

/// Reject characters XML 1.0 cannot carry (C0 controls except TAB/LF/CR,
/// U+FFFE, U+FFFF).  No SVG consumer can represent them, and failing here
/// gives an exact source position.
fn reject_xml_illegal(source: &str) -> Result<(), BridgeError> {
    let (mut line, mut column) = (1usize, 1usize);
    for c in source.chars() {
        let illegal =
            (c < ' ' && !matches!(c, '\t' | '\n' | '\r')) || matches!(c, '\u{fffe}' | '\u{ffff}');
        if illegal {
            return Err(BridgeError::new(
                "invalid_input",
                format!("character U+{:04X} cannot appear in XML text", c as u32),
            )
            .at(line, column));
        }
        if c == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    Ok(())
}

/// The flowchart parser does not implement these statements, and for some of
/// them (`subgraph`, `end`) it silently reads them as ordinary node ids, which
/// would produce a wrong diagram.  Refuse rather than mis-render.
const RESERVED_FLOWCHART_IDS: [&str; 8] = [
    "subgraph",
    "end",
    "classDef",
    "class",
    "style",
    "linkStyle",
    "click",
    "direction",
];

fn reject_reserved_flowchart_ids(graph: &GraphDiagram) -> Result<(), BridgeError> {
    for node in &graph.nodes {
        if RESERVED_FLOWCHART_IDS.contains(&node.id.as_str()) {
            return Err(BridgeError::new(
                "unsupported_syntax",
                format!(
                    "`{}` is a Mermaid flowchart statement that this parser subset does not implement",
                    node.id
                ),
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Validation and mapping: Rust diagram-ir -> wire model
// ---------------------------------------------------------------------------

fn map_graph(graph: &GraphDiagram, b: &Bounds) -> Result<Json, BridgeError> {
    if !graph.links.is_empty() {
        return Err(BridgeError::new(
            "unsupported_feature",
            "diagram links are not transported by this bridge",
        ));
    }
    check_count("max_nodes", b.max_nodes, graph.nodes.len())?;
    check_count("max_edges", b.max_edges, graph.edges.len())?;
    check_count("max_groups", b.max_groups, graph.groups.len())?;

    let node_ids = unique_ids(graph.nodes.iter().map(|n| n.id.as_str()), "node", b)?;
    let group_ids = unique_ids(graph.groups.iter().map(|g| g.id.as_str()), "group", b)?;
    // Edge endpoints may name a node or a composite-state group (MD04 gap 1).
    let endpoint_ok = |id: &str| node_ids.contains(id) || group_ids.contains(id);
    for edge in &graph.edges {
        for end in [&edge.from, &edge.to] {
            check_id(end, b)?;
            if !endpoint_ok(end) {
                return Err(BridgeError::new(
                    "invalid_reference",
                    format!("edge endpoint `{end}` is not a node or group"),
                ));
            }
        }
    }
    check_group_graph(graph, &node_ids, &group_ids, b)?;

    let mut members = vec![
        ("kind", Json::str("graph")),
        ("direction", Json::str(direction(&graph.direction))),
    ];
    if let Some(title) = &graph.title {
        members.push(("title", text(title, b)?));
    }
    members.push((
        "nodes",
        Json::Arr(
            graph
                .nodes
                .iter()
                .map(|n| map_node(n, b))
                .collect::<Result<_, _>>()?,
        ),
    ));
    members.push((
        "edges",
        Json::Arr(
            graph
                .edges
                .iter()
                .map(|e| map_edge(e, b))
                .collect::<Result<_, _>>()?,
        ),
    ));
    if !graph.groups.is_empty() {
        members.push((
            "groups",
            Json::Arr(
                graph
                    .groups
                    .iter()
                    .map(|g| map_group(g, b))
                    .collect::<Result<_, _>>()?,
            ),
        ));
    }
    members.push((
        "hideEmptyDescriptions",
        Json::Bool(graph.hide_empty_descriptions),
    ));
    if let Some(width) = graph.requested_width {
        members.push(("requestedWidth", number(width)?));
    }
    let mut accessibility = Vec::new();
    if let Some(t) = &graph.accessibility_title {
        accessibility.push(("title", text(t, b)?));
    }
    if let Some(d) = &graph.accessibility_description {
        accessibility.push(("description", text(d, b)?));
    }
    if !accessibility.is_empty() {
        members.push(("accessibility", Json::Obj(accessibility)));
    }
    Ok(Json::Obj(members))
}

fn check_count(name: &'static str, limit: usize, actual: usize) -> Result<(), BridgeError> {
    if actual > limit {
        Err(BridgeError::exceeded(name, limit, actual))
    } else {
        Ok(())
    }
}

fn check_id(id: &str, b: &Bounds) -> Result<(), BridgeError> {
    if id.is_empty() {
        return Err(BridgeError::new("invalid_value", "an id is empty"));
    }
    if id.len() > b.max_id_bytes {
        return Err(BridgeError::exceeded(
            "max_id_bytes",
            b.max_id_bytes,
            id.len(),
        ));
    }
    Ok(())
}

fn unique_ids<'a>(
    ids: impl Iterator<Item = &'a str>,
    what: &str,
    b: &Bounds,
) -> Result<BTreeSet<&'a str>, BridgeError> {
    let mut seen = BTreeSet::new();
    for id in ids {
        check_id(id, b)?;
        if !seen.insert(id) {
            return Err(BridgeError::new(
                "invalid_reference",
                format!("duplicate {what} id `{id}`"),
            ));
        }
    }
    Ok(seen)
}

/// Group membership, parents and nesting depth.
fn check_group_graph(
    graph: &GraphDiagram,
    node_ids: &BTreeSet<&str>,
    group_ids: &BTreeSet<&str>,
    b: &Bounds,
) -> Result<(), BridgeError> {
    for g in &graph.groups {
        for id in g.node_ids.iter().chain(g.regions.iter().flatten()) {
            if !node_ids.contains(id.as_str()) && !group_ids.contains(id.as_str()) {
                return Err(BridgeError::new(
                    "invalid_reference",
                    format!("group `{}` lists unknown member `{id}`", g.id),
                ));
            }
        }
        // Walk the parent chain.  A chain longer than the number of groups
        // must revisit one, i.e. contain a cycle.
        let mut depth = 1usize;
        let mut current = g;
        while let Some(parent_id) = &current.parent_id {
            let parent = graph
                .groups
                .iter()
                .find(|p| &p.id == parent_id)
                .ok_or_else(|| {
                    BridgeError::new(
                        "invalid_reference",
                        format!("group `{}` has unknown parent `{parent_id}`", current.id),
                    )
                })?;
            depth += 1;
            if depth > graph.groups.len() + 1 {
                return Err(BridgeError::new(
                    "invalid_reference",
                    format!("group `{}` has a cyclic parent chain", g.id),
                ));
            }
            current = parent;
        }
        if depth > b.max_nesting_depth {
            return Err(BridgeError::exceeded(
                "max_nesting_depth",
                b.max_nesting_depth,
                depth,
            ));
        }
    }
    Ok(())
}

fn direction(d: &DiagramDirection) -> &'static str {
    match d {
        DiagramDirection::Tb => "tb",
        DiagramDirection::Bt => "bt",
        DiagramDirection::Lr => "lr",
        DiagramDirection::Rl => "rl",
    }
}

/// A bounded string.  The text itself is passed through untouched; the JSON
/// writer does the only escaping.
fn text(s: &str, b: &Bounds) -> Result<Json, BridgeError> {
    let chars = s.chars().count();
    if chars > b.max_label_chars {
        return Err(BridgeError::exceeded(
            "max_label_chars",
            b.max_label_chars,
            chars,
        ));
    }
    Ok(Json::str(s))
}

fn number(n: f64) -> Result<Json, BridgeError> {
    if !n.is_finite() || !(0.0..=10_000.0).contains(&n) {
        return Err(BridgeError::new(
            "invalid_value",
            "a numeric value is not finite or outside 0..=10000",
        ));
    }
    Ok(Json::Float(n))
}

fn label(l: &DiagramLabel, b: &Bounds) -> Result<Json, BridgeError> {
    let mut members = vec![("text", text(&l.text, b)?)];
    if let Some(markdown) = &l.markdown {
        members.push(("markdown", text(markdown, b)?));
    }
    if !l.spans.is_empty() {
        let spans = l
            .spans
            .iter()
            .map(|s| {
                Ok(Json::Obj(vec![
                    ("text", text(&s.text, b)?),
                    ("bold", Json::Bool(s.bold)),
                    ("italic", Json::Bool(s.italic)),
                ]))
            })
            .collect::<Result<Vec<_>, BridgeError>>()?;
        members.push(("spans", Json::Arr(spans)));
    }
    Ok(Json::Obj(members))
}

/// `shape` is TS-compatible (4 values); `sourceShape` is the full Rust name.
fn shape(s: &DiagramShape) -> (&'static str, String) {
    let source = shape_name(s);
    let ts = match s {
        DiagramShape::Rect => "rect",
        DiagramShape::RoundedRect => "rounded_rect",
        DiagramShape::Ellipse => "ellipse",
        DiagramShape::Diamond => "diamond",
        _ => "rect",
    };
    (ts, source)
}

/// snake_case of the Rust variant name, derived from `Debug` so the table can
/// never drift from the enum (new variants are covered automatically).
fn shape_name(s: &DiagramShape) -> String {
    let debug = format!("{s:?}");
    let variant = debug.split(['(', ' ']).next().unwrap_or("");
    let mut out = String::new();
    for (i, c) in variant.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn valid_color(s: &str) -> bool {
    if let Some(hex) = s.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit());
    }
    !s.is_empty() && s.len() <= 32 && s.chars().all(|c| c.is_ascii_alphabetic())
}

fn valid_font_family(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | ',' | '\''))
}

/// Returns (`style`, `styleExtra`) members to append to the owning object.
fn style(s: &Option<DiagramStyle>) -> Result<Vec<(&'static str, Json)>, BridgeError> {
    let Some(s) = s else {
        return Ok(Vec::new());
    };
    let bad = |what: &str| BridgeError::new("invalid_value", format!("invalid style {what}"));
    let color = |v: &Option<String>, what: &str| -> Result<Option<Json>, BridgeError> {
        match v {
            None => Ok(None),
            Some(c) if valid_color(c) => Ok(Some(Json::str(c))),
            Some(_) => Err(bad(what)),
        }
    };
    let mut ts = Vec::new();
    if let Some(v) = color(&s.fill, "fill")? {
        ts.push(("fill", v));
    }
    if let Some(v) = color(&s.stroke, "stroke")? {
        ts.push(("stroke", v));
    }
    if let Some(w) = s.stroke_width {
        ts.push(("strokeWidth", number(w)?));
    }
    if let Some(v) = color(&s.text_color, "textColor")? {
        ts.push(("textColor", v));
    }
    if let Some(w) = s.font_size {
        ts.push(("fontSize", number(w)?));
    }
    if let Some(w) = s.corner_radius {
        ts.push(("cornerRadius", number(w)?));
    }
    let mut extra = Vec::new();
    if let Some(dash) = &s.stroke_dash {
        let dash = dash.iter().map(|d| number(*d)).collect::<Result<_, _>>()?;
        extra.push(("strokeDash", Json::Arr(dash)));
    }
    if let Some(w) = s.font_weight {
        extra.push(("fontWeight", Json::Int(i64::from(w))));
    }
    if let Some(i) = s.font_italic {
        extra.push(("fontItalic", Json::Bool(i)));
    }
    if let Some(f) = &s.font_family {
        if !valid_font_family(f) {
            return Err(bad("fontFamily"));
        }
        extra.push(("fontFamily", Json::str(f)));
    }
    let mut out = Vec::new();
    if !ts.is_empty() {
        out.push(("style", Json::Obj(ts)));
    }
    if !extra.is_empty() {
        out.push(("styleExtra", Json::Obj(extra)));
    }
    Ok(out)
}

fn map_node(n: &GraphNode, b: &Bounds) -> Result<Json, BridgeError> {
    let mut m = vec![("id", Json::str(&n.id)), ("label", label(&n.label, b)?)];
    if let Some(s) = &n.shape {
        let (ts, source) = shape(s);
        m.push(("shape", Json::str(ts)));
        m.push(("sourceShape", Json::Str(source)));
    }
    m.extend(style(&n.style)?);
    if !n.classes.is_empty() {
        let classes = n
            .classes
            .iter()
            .map(|c| text(c, b))
            .collect::<Result<_, _>>()?;
        m.push(("classes", Json::Arr(classes)));
    }
    if let Some(icon) = &n.icon {
        m.push(("icon", text(icon, b)?));
    }
    Ok(Json::Obj(m))
}

fn map_edge(e: &GraphEdge, b: &Bounds) -> Result<Json, BridgeError> {
    let mut m = Vec::new();
    if let Some(id) = &e.id {
        check_id(id, b)?;
        m.push(("id", Json::str(id)));
    }
    m.push(("from", Json::Obj(vec![("node", Json::str(&e.from))])));
    m.push(("to", Json::Obj(vec![("node", Json::str(&e.to))])));
    if let Some(l) = &e.label {
        m.push(("label", label(l, b)?));
    }
    let (kind, source) = match e.kind {
        EdgeKind::Directed => ("directed", "directed"),
        EdgeKind::Bidirectional => ("directed", "bidirectional"),
        EdgeKind::Undirected => ("undirected", "undirected"),
        EdgeKind::NoteAssociation => ("undirected", "note_association"),
    };
    m.push(("kind", Json::str(kind)));
    m.push(("sourceKind", Json::str(source)));
    m.extend(style(&e.style)?);
    Ok(Json::Obj(m))
}

fn map_group(g: &GraphGroup, b: &Bounds) -> Result<Json, BridgeError> {
    let ids = |v: &[String]| Json::Arr(v.iter().map(|s| Json::str(s)).collect());
    let mut m = vec![("id", Json::str(&g.id)), ("label", label(&g.label, b)?)];
    if let Some(p) = &g.parent_id {
        m.push(("parentId", Json::str(p)));
    }
    m.push(("nodeIds", ids(&g.node_ids)));
    if !g.regions.is_empty() {
        m.push((
            "regions",
            Json::Arr(g.regions.iter().map(|r| ids(r)).collect()),
        ));
    }
    if let Some(d) = &g.direction {
        m.push(("direction", Json::str(direction(d))));
    }
    m.extend(style(&g.style)?);
    Ok(Json::Obj(m))
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn spans_are_found_in_panic_text() {
        assert_eq!(span_in_text("LexerError at 3:5: x"), Some((3, 5)));
        assert_eq!(span_in_text("v1.2 then 10:20"), Some((10, 20)));
        assert_eq!(span_in_text("no position 12 here"), None);
        assert_eq!(span_in_text("trailing 7:"), None);
        assert_eq!(span_in_text(""), None);
    }

    #[test]
    fn shape_names_are_snake_case() {
        assert_eq!(shape_name(&DiagramShape::RoundedRect), "rounded_rect");
        assert_eq!(shape_name(&DiagramShape::Note), "note");
        assert_eq!(
            shape_name(&DiagramShape::InvertedTriangle),
            "inverted_triangle"
        );
        assert_eq!(
            shape_name(&DiagramShape::BlockArrow(Default::default())),
            "block_arrow"
        );
        assert_eq!(shape(&DiagramShape::Diamond).0, "diamond");
        assert_eq!(shape(&DiagramShape::Cloud).0, "rect");
    }

    #[test]
    fn colors_and_fonts_are_allow_listed() {
        for ok in ["#fff", "#ffff", "#ff00aa", "#ff00aa80", "red", "Tomato"] {
            assert!(valid_color(ok), "{ok}");
        }
        for bad in [
            "",
            "#ff",
            "#gggggg",
            "url(x)",
            "red;x",
            "a".repeat(33).as_str(),
            "rgb(1,2,3)",
        ] {
            assert!(!valid_color(bad), "{bad}");
        }
        assert!(valid_font_family("Helvetica Neue, 'Arial'"));
        assert!(!valid_font_family("a;b"));
        assert!(!valid_font_family("url(x)"));
        assert!(!valid_font_family(""));
    }

    // ---- hand-built IR: paths the real parsers cannot (yet) reach -----------

    use diagram_ir::DiagramTextSpan;

    fn node(id: &str) -> GraphNode {
        GraphNode {
            id: id.into(),
            label: DiagramLabel::new(id),
            shape: None,
            style: None,
            classes: Vec::new(),
            icon: None,
        }
    }

    fn edge(from: &str, to: &str) -> GraphEdge {
        GraphEdge {
            id: None,
            from: from.into(),
            to: to.into(),
            label: None,
            kind: EdgeKind::Directed,
            style: None,
        }
    }

    fn group(id: &str, parent: Option<&str>, members: &[&str]) -> GraphGroup {
        GraphGroup {
            id: id.into(),
            label: DiagramLabel::new(id),
            parent_id: parent.map(String::from),
            node_ids: members.iter().map(|s| s.to_string()).collect(),
            regions: Vec::new(),
            direction: None,
            style: None,
        }
    }

    fn graph(
        nodes: Vec<GraphNode>,
        edges: Vec<GraphEdge>,
        groups: Vec<GraphGroup>,
    ) -> GraphDiagram {
        GraphDiagram {
            direction: DiagramDirection::Rl,
            requested_width: None,
            hide_empty_descriptions: true,
            title: None,
            accessibility_title: None,
            accessibility_description: None,
            links: Vec::new(),
            groups,
            nodes,
            edges,
        }
    }

    fn code(g: &GraphDiagram) -> &'static str {
        map_graph(g, &Bounds::default()).unwrap_err().code
    }

    #[test]
    fn links_are_refused() {
        let mut g = graph(vec![node("a")], vec![], vec![]);
        g.links.push(diagram_ir::GraphLink {
            node_id: "a".into(),
            url: "javascript:alert(1)".into(),
            tooltip: None,
            target: None,
        });
        assert_eq!(code(&g), "unsupported_feature");
    }

    #[test]
    fn reference_integrity_is_enforced() {
        assert_eq!(
            code(&graph(vec![node("a"), node("a")], vec![], vec![])),
            "invalid_reference"
        );
        assert_eq!(
            code(&graph(vec![node("a")], vec![edge("a", "zz")], vec![])),
            "invalid_reference"
        );
        assert_eq!(
            code(&graph(vec![node("a")], vec![edge("zz", "a")], vec![])),
            "invalid_reference"
        );
        assert_eq!(
            code(&graph(vec![node("")], vec![], vec![])),
            "invalid_value"
        );
        let groups = |g: Vec<GraphGroup>| graph(vec![node("a")], vec![], g);
        assert_eq!(
            code(&groups(vec![group("g", None, &["nope"])])),
            "invalid_reference"
        );
        assert_eq!(
            code(&groups(vec![group("g", Some("nope"), &["a"])])),
            "invalid_reference"
        );
        assert_eq!(
            code(&groups(vec![
                group("g", Some("h"), &[]),
                group("h", Some("g"), &[])
            ])),
            "invalid_reference"
        );
        assert_eq!(
            code(&groups(vec![group("g", None, &[]), group("g", None, &[])])),
            "invalid_reference"
        );
        // regions are checked like node_ids
        let mut bad = group("g", None, &["a"]);
        bad.regions = vec![vec!["ghost".into()]];
        assert_eq!(code(&groups(vec![bad])), "invalid_reference");
    }

    #[test]
    fn a_fully_loaded_graph_maps_every_member() {
        let mut n = node("a");
        n.label = DiagramLabel::markdown(
            "hi",
            "**hi**",
            vec![DiagramTextSpan {
                text: "hi".into(),
                bold: true,
                italic: false,
            }],
        );
        n.shape = Some(DiagramShape::Stadium);
        n.classes = vec!["c1".into()];
        n.icon = Some("fa:star".into());
        n.style = Some(DiagramStyle {
            fill: Some("#abc".into()),
            stroke: Some("red".into()),
            stroke_width: Some(2.5),
            stroke_dash: Some(vec![4.0, 2.0]),
            text_color: Some("#000000".into()),
            font_size: Some(14.0),
            font_weight: Some(700),
            font_italic: Some(true),
            font_family: Some("Helvetica Neue, serif".into()),
            corner_radius: Some(3.0),
        });
        let mut e = edge("a", "g");
        e.id = Some("e1".into());
        e.kind = EdgeKind::Bidirectional;
        e.label = Some(DiagramLabel::new("x"));
        let mut g = group("g", None, &["a"]);
        g.regions = vec![vec!["a".into()]];
        g.direction = Some(DiagramDirection::Bt);
        g.style = Some(DiagramStyle {
            fill: Some("#fff".into()),
            ..Default::default()
        });
        let mut d = graph(vec![n], vec![e], vec![g]);
        d.title = Some("T".into());
        d.requested_width = Some(640.0);
        d.accessibility_title = Some("at".into());
        d.accessibility_description = Some("ad".into());
        let json = map_graph(&d, &Bounds::default()).unwrap().to_compact();
        for needle in [
            r#""direction":"rl""#,
            r#""title":"T""#,
            r#""sourceShape":"stadium""#,
            r#""markdown":"**hi**""#,
            r#""spans":[{"text":"hi","bold":true,"italic":false}]"#,
            r#""classes":["c1"]"#,
            r#""icon":"fa:star""#,
            r#""strokeWidth":2.5"#,
            r#""strokeDash":[4,2]"#,
            r#""fontWeight":700"#,
            r#""fontItalic":true"#,
            r#""fontFamily":"Helvetica Neue, serif""#,
            r#""id":"e1""#,
            r#""kind":"directed","sourceKind":"bidirectional""#,
            r#""regions":[["a"]]"#,
            r#""direction":"bt""#,
            r#""requestedWidth":640"#,
            r#""accessibility":{"title":"at","description":"ad"}"#,
            r#""hideEmptyDescriptions":true"#,
        ] {
            assert!(json.contains(needle), "missing {needle} in {json}");
        }
    }

    #[test]
    fn hostile_style_values_fail_the_whole_document() {
        let styled = |s: DiagramStyle| {
            let mut n = node("a");
            n.style = Some(s);
            graph(vec![n], vec![], vec![])
        };
        let d = DiagramStyle::default;
        for bad in [
            DiagramStyle {
                fill: Some("url(javascript:x)".into()),
                ..d()
            },
            DiagramStyle {
                stroke: Some("red\"onload=\"x".into()),
                ..d()
            },
            DiagramStyle {
                text_color: Some("#12".into()),
                ..d()
            },
            DiagramStyle {
                font_family: Some("a;b".into()),
                ..d()
            },
            DiagramStyle {
                stroke_width: Some(f64::NAN),
                ..d()
            },
            DiagramStyle {
                font_size: Some(-1.0),
                ..d()
            },
            DiagramStyle {
                corner_radius: Some(1e9),
                ..d()
            },
            DiagramStyle {
                stroke_dash: Some(vec![1.0, f64::INFINITY]),
                ..d()
            },
        ] {
            assert_eq!(code(&styled(bad.clone())), "invalid_value", "{bad:?}");
        }
        let mut g = graph(vec![node("a"), node("b")], vec![edge("a", "b")], vec![]);
        g.edges[0].style = Some(DiagramStyle {
            stroke: Some("<x>".into()),
            ..d()
        });
        assert_eq!(code(&g), "invalid_value");
        let mut g = graph(vec![node("a")], vec![], vec![group("g", None, &["a"])]);
        g.groups[0].style = Some(DiagramStyle {
            fill: Some("<x>".into()),
            ..d()
        });
        assert_eq!(code(&g), "invalid_value");
        let mut g = graph(vec![node("a")], vec![], vec![]);
        g.requested_width = Some(f64::NAN);
        assert_eq!(code(&g), "invalid_value");
    }

    #[test]
    fn long_strings_everywhere_are_bounded() {
        let b = Bounds {
            max_label_chars: 3,
            ..Bounds::default()
        };
        let long = || "xxxx".to_string();
        let fails =
            |g: GraphDiagram| assert_eq!(map_graph(&g, &b).unwrap_err().code, "bound_exceeded");
        let mut g = graph(vec![node("a")], vec![], vec![]);
        g.title = Some(long());
        fails(g);
        let mut g = graph(vec![node("a")], vec![], vec![]);
        g.accessibility_title = Some(long());
        fails(g);
        let mut g = graph(vec![node("a")], vec![], vec![]);
        g.accessibility_description = Some(long());
        fails(g);
        let mut g = graph(vec![node("a")], vec![], vec![]);
        g.nodes[0].classes = vec![long()];
        fails(g);
        let mut g = graph(vec![node("a")], vec![], vec![]);
        g.nodes[0].icon = Some(long());
        fails(g);
        let mut g = graph(vec![node("a")], vec![], vec![]);
        g.nodes[0].label = DiagramLabel::markdown("ok", long(), vec![]);
        fails(g);
        let mut g = graph(vec![node("a")], vec![], vec![]);
        g.nodes[0].label = DiagramLabel::markdown(
            "ok",
            "ok",
            vec![DiagramTextSpan {
                text: long(),
                bold: false,
                italic: false,
            }],
        );
        fails(g);
        let mut g = graph(vec![node("a")], vec![edge("a", "a")], vec![]);
        g.edges[0].id = Some("eeeee".repeat(40));
        assert_eq!(
            map_graph(
                &g,
                &Bounds {
                    max_id_bytes: 10,
                    ..Bounds::default()
                }
            )
            .unwrap_err()
            .code,
            "bound_exceeded"
        );
    }

    #[test]
    fn numbers_are_range_checked() {
        assert!(number(0.0).is_ok());
        assert!(number(10_000.0).is_ok());
        assert!(number(-1.0).is_err());
        assert!(number(10_000.5).is_err());
        assert!(number(f64::NAN).is_err());
        assert!(number(f64::INFINITY).is_err());
    }
}
