//! # TOML, read with the repository's grammar-driven crates
//!
//! `Cargo.toml` decides things the Rust source never shows: a `build = ".."`
//! key compiles a script before the crate, `proc-macro = true` makes the crate
//! run at compile time, a dependency table pulls in foreign code.  To police
//! those we must *read* the manifest, and a line-by-line `grep` is easy to
//! evade (`package = { build = ".." }`, a quoted table name `["lib"]`, a
//! multi-line array whose body looks like a header).
//!
//! The repository forbids hand-written lexers and parsers, so this module is a
//! thin wrapper over `coding-adventures-toml-parser` (which runs the generic
//! `GrammarLexer` / `GrammarParser` on `code/grammars/toml/toml.{tokens,grammar}`).
//! It does three things the grammar crates leave to the consumer:
//!
//! 1. **Flatten every value to a full key path**, so the rules look at paths,
//!    however the author spelled them:
//!
//! ```text
//!   [package]                      path ["package","build"]  = Str("x")
//!   build = "x"
//!   package.build = "x"            same path
//!   package = { build = "x" }      same path
//!   "build" = "x"                  same path (quotes are not part of the key)
//!   bin = [{ path = "x.rs" }]      path ["bin","[]","path"] = Str("x.rs")
//! ```
//!
//! 2. **Fail closed on duplicates.**  The grammar accepts `a = 1` then `a = 2`
//!    (its header says key uniqueness is a post-parse pass that the crate does
//!    not run), so a repeated non-table path is an error here, never a silent
//!    last-wins.
//!
//! 3. **Refuse escapes.**  The TOML lexer strips the quotes of a string token
//!    but leaves its escapes undecoded (`"package"` arrives as the text
//!    `package`).  Decoding is a second implementation to trust, so a
//!    backslash in a basic or multi-line basic string (a key or a value) is an
//!    error: `"package".build` cannot slip past as a key we failed to
//!    normalise.  Literal strings (`'..'`) have no escapes and are fine.
//!
//! `parse_with_headers` also returns the source table header kinds. Consumers
//! that bind a particular table can refuse array-of-table lookalikes instead
//! of inferring syntax from flattened key paths.
//!
//! The parser's own recursion cap (165 levels) bounds nesting; anything it
//! refuses is a [`TomlError`] and so a finding (fail closed, VOS03 section 3).

use coding_adventures_toml_parser::{try_parse_toml, TomlParseError};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

/// A flattened value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// A string.
    Str(String),
    /// `true` or `false`.
    Bool(bool),
    /// A number, date or time, kept as text.
    Other(String),
    /// An array (elements that are tables are flattened separately, see
    /// [`Entry`]; they appear here as [`Value::Table`]).
    Array(Vec<Value>),
    /// An inline table or a table header; its members are separate entries
    /// with a longer path.
    Table,
}

/// One flattened `path = value` with the 1-based line it was written on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Full key path from the document root.
    pub path: Vec<String>,
    /// The value.
    pub value: Value,
    /// Line of the key.
    pub line: u32,
}

/// A syntactic table declaration, kept separately from flattened values so
/// consumers that bind a specific Cargo table can distinguish `[table]` from
/// `[[array.table]]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderKind {
    /// A regular table header such as `[package]`.
    Table,
    /// An array-of-tables header such as `[[package]]`.
    ArrayTable,
}

/// The path and syntactic kind of a table header in source order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// Full table path.
    pub path: Vec<String>,
    /// Header syntax.
    pub kind: HeaderKind,
    /// 1-based source line.
    pub line: u32,
}

/// Definition origin for one flattened entry returned by [`parse_with_origins`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryOrigin {
    /// A table-header marker, such as `[package]`.
    Header,
    /// A value and every nested inline-table member emitted from one key/value
    /// statement share this identifier. Different statements always differ.
    Assignment(u32),
}

/// Entry interval for one parsed inline table, using indexes into the
/// flattened entry vector returned by [`parse_with_origins`]. The interval
/// contains the table's inline members but not the entry that names the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineTableOrigin {
    /// First flattened member entry, inclusive.
    pub first_entry: usize,
    /// End of the flattened member interval, exclusive.
    pub end_entry: usize,
    /// Entry index that names this inline table after its members.
    pub marker_entry: usize,
}

/// Source-preserving TOML projection for consumers that need definition
/// identity in addition to flattened values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedTomlWithOrigins {
    /// Flattened path/value entries.
    pub entries: Vec<Entry>,
    /// Source-order table headers.
    pub headers: Vec<Header>,
    /// Origin aligned by index with [`Self::entries`].
    pub entry_origins: Vec<EntryOrigin>,
    /// Inline-table member intervals.
    pub inline_tables: Vec<InlineTableOrigin>,
    /// Key/value statements with their active header scope and relative key.
    pub assignments: Vec<KeyValueAssignment>,
    /// Source-order references into `headers` and `assignments`.
    pub events: Vec<SourceEvent>,
}

/// One key/value statement before flattening, retaining TOML header scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyValueAssignment {
    /// Active table header path when this key was written.
    pub header_path: Vec<String>,
    /// Key path relative to the active header.
    pub key_path: Vec<String>,
}

/// One source-order event in a parsed TOML document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceEvent {
    /// Index into [`ParsedTomlWithOrigins::headers`].
    Header(usize),
    /// Index into [`ParsedTomlWithOrigins::assignments`].
    Assignment(usize),
}

/// A parse failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TomlError {
    /// 1-based line (1 when the grammar crates give no position, as for a
    /// lexical or syntax error).
    pub line: u32,
    /// Reason.
    pub message: String,
}

fn err<T>(line: u32, message: &str) -> Result<T, TomlError> {
    Err(TomlError {
        line,
        message: message.to_string(),
    })
}

fn line_of(n: &GrammarASTNode) -> u32 {
    u32::try_from(n.start_line.unwrap_or(1)).unwrap_or(u32::MAX)
}

fn child_nodes(n: &GrammarASTNode) -> impl Iterator<Item = &GrammarASTNode> {
    n.children.iter().filter_map(|c| match c {
        ASTNodeOrToken::Node(m) => Some(m),
        ASTNodeOrToken::Token(_) => None,
    })
}

/// The one token of a node that wraps exactly one token.
fn only_token(n: &GrammarASTNode) -> Option<(&str, &str)> {
    match n.children.as_slice() {
        [ASTNodeOrToken::Token(t)] => {
            Some((t.type_name.as_deref().unwrap_or(""), t.value.as_str()))
        }
        _ => None,
    }
}

/// `a . "b" . 'c'` as its parts.
fn key_path(key: &GrammarASTNode) -> Result<Vec<String>, TomlError> {
    let line = line_of(key);
    let mut parts = Vec::new();
    for simple in child_nodes(key) {
        crate::steps::tick();
        let Some((kind, text)) = only_token(simple) else {
            return err(line, "unsupported key form");
        };
        match kind {
            "BARE_KEY" | "LITERAL_STRING" | "TRUE" | "FALSE" | "INTEGER" => {
                parts.push(text.to_string())
            }
            "BASIC_STRING" => {
                if text.contains('\\') {
                    return err(
                        line,
                        "escape in a quoted key is not supported (fail closed)",
                    );
                }
                parts.push(text.to_string());
            }
            _ => return err(line, "unsupported key form (fail closed)"),
        }
    }
    if parts.is_empty() {
        return err(line, "empty key");
    }
    Ok(parts)
}

fn value(
    node: &GrammarASTNode,
    path: &[String],
    out: &mut Vec<Entry>,
    origins: &mut Vec<EntryOrigin>,
    inline_tables: &mut Vec<InlineTableOrigin>,
    origin: EntryOrigin,
    record_inline_origin: bool,
) -> Result<Value, TomlError> {
    let line = line_of(node);
    if let Some((kind, text)) = only_token(node) {
        return Ok(match kind {
            "BASIC_STRING" | "ML_BASIC_STRING" => {
                if text.contains('\\') {
                    return err(
                        line,
                        "escape in a TOML string is not supported (fail closed)",
                    );
                }
                Value::Str(text.to_string())
            }
            "LITERAL_STRING" | "ML_LITERAL_STRING" => Value::Str(text.to_string()),
            "TRUE" => Value::Bool(true),
            "FALSE" => Value::Bool(false),
            _ => Value::Other(text.to_string()),
        });
    }
    // array or inline table
    let Some(inner) = child_nodes(node).next() else {
        return err(line, "empty value");
    };
    match inner.rule_name.as_str() {
        "array" => {
            let mut sub = path.to_vec();
            sub.push("[]".to_string());
            let mut items = Vec::new();
            for values in child_nodes(inner) {
                crate::steps::tick();
                for v in child_nodes(values) {
                    crate::steps::tick();
                    items.push(value(v, &sub, out, origins, inline_tables, origin, false)?);
                }
            }
            Ok(Value::Array(items))
        }
        "inline_table" => {
            let first_entry = out.len();
            for kv in child_nodes(inner) {
                crate::steps::tick();
                let mut full = path.to_vec();
                let mut nodes = child_nodes(kv);
                let (Some(k), Some(v)) = (nodes.next(), nodes.next()) else {
                    return err(line, "malformed inline table member");
                };
                full.extend(key_path(k)?);
                let val = value(
                    v,
                    &full,
                    out,
                    origins,
                    inline_tables,
                    origin,
                    record_inline_origin,
                )?;
                out.push(Entry {
                    path: full,
                    value: val,
                    line: line_of(kv),
                });
                origins.push(origin);
            }
            if record_inline_origin {
                inline_tables.push(InlineTableOrigin {
                    first_entry,
                    end_entry: out.len(),
                    marker_entry: out.len(),
                });
            }
            Ok(Value::Table)
        }
        _ => err(line, "unsupported value form"),
    }
}

/// Parse `text` into flattened entries, in document order.
pub fn parse(text: &str) -> Result<Vec<Entry>, TomlError> {
    parse_with_headers(text).map(|(entries, _)| entries)
}

/// Parse flattened values and retain table-header syntax for consumers that
/// must distinguish real tables from array-table generations.
pub fn parse_with_headers(text: &str) -> Result<(Vec<Entry>, Vec<Header>), TomlError> {
    parse_with_origins(text).map(|parsed| (parsed.entries, parsed.headers))
}

/// Parse flattened values, table-header syntax, and the statement origin for
/// each flattened entry. The existing [`parse`] and [`parse_with_headers`]
/// projections keep their original return shapes.
pub fn parse_with_origins(text: &str) -> Result<ParsedTomlWithOrigins, TomlError> {
    let ast = try_parse_toml(text).map_err(|e| TomlError {
        line: 1,
        message: match e {
            TomlParseError::Lexical => "TOML tokenization failed".to_string(),
            TomlParseError::Syntax => "TOML parsing failed".to_string(),
        },
    })?;
    let mut out: Vec<Entry> = Vec::new();
    let mut prefix: Vec<String> = Vec::new();
    // Each `[[x]]` header starts a NEW table of the array `x`, so the same
    // key under two of them is not a duplicate.
    let mut generation = 0usize;
    let mut generations: Vec<usize> = Vec::new();
    let mut headers = Vec::new();
    let mut origins = Vec::new();
    let mut inline_tables = Vec::new();
    let mut assignments = Vec::new();
    let mut events = Vec::new();
    let mut assignment_id = 0u32;
    for expr in child_nodes(&ast) {
        crate::steps::tick();
        let Some(inner) = child_nodes(expr).next() else {
            continue;
        };
        let line = line_of(inner);
        let before = out.len();
        match inner.rule_name.as_str() {
            "table_header" | "array_table_header" => {
                let kind = if inner.rule_name == "array_table_header" {
                    generation += 1;
                    HeaderKind::ArrayTable
                } else {
                    HeaderKind::Table
                };
                let Some(key) = child_nodes(inner).next() else {
                    return err(line, "malformed table header");
                };
                prefix = key_path(key)?;
                events.push(SourceEvent::Header(headers.len()));
                headers.push(Header {
                    path: prefix.clone(),
                    kind,
                    line,
                });
                out.push(Entry {
                    path: prefix.clone(),
                    value: Value::Table,
                    line,
                });
                origins.push(EntryOrigin::Header);
            }
            "keyval" => {
                let mut nodes = child_nodes(inner);
                let (Some(k), Some(v)) = (nodes.next(), nodes.next()) else {
                    return err(line, "malformed key/value");
                };
                let relative_key = key_path(k)?;
                events.push(SourceEvent::Assignment(assignments.len()));
                assignments.push(KeyValueAssignment {
                    header_path: prefix.clone(),
                    key_path: relative_key.clone(),
                });
                let mut full = prefix.clone();
                full.extend(relative_key);
                assignment_id = assignment_id.checked_add(1).ok_or_else(|| TomlError {
                    line,
                    message: "TOML assignment-origin counter overflow".to_string(),
                })?;
                let origin = EntryOrigin::Assignment(assignment_id);
                let val = value(
                    v,
                    &full,
                    &mut out,
                    &mut origins,
                    &mut inline_tables,
                    origin,
                    true,
                )?;
                out.push(Entry {
                    path: full,
                    value: val,
                    line,
                });
                origins.push(origin);
            }
            _ => return err(line, "unsupported expression"),
        }
        generations.extend(std::iter::repeat_n(generation, out.len() - before));
    }
    // The grammar crate does not enforce key uniqueness; do it here.
    let mut seen: std::collections::BTreeSet<(usize, &Vec<String>)> =
        std::collections::BTreeSet::new();
    for (e, g) in out.iter().zip(&generations) {
        crate::steps::tick();
        // elements of an array of inline tables share the path `.. [] ..`
        let in_array = e.path.iter().any(|p| p == "[]");
        if e.value != Value::Table && !in_array && !seen.insert((*g, &e.path)) {
            return err(e.line, "duplicate key");
        }
    }
    Ok(ParsedTomlWithOrigins {
        entries: out,
        headers,
        entry_origins: origins,
        inline_tables,
        assignments,
        events,
    })
}

#[cfg(test)]
mod tests {
    use super::{parse_with_headers, parse_with_origins, EntryOrigin, HeaderKind};

    #[test]
    fn table_headers_preserve_array_of_tables_context() {
        let (_, headers) = parse_with_headers(
            "[package]\nname='root'\n[[package]]\nname='not-root'\n[dependencies.demo]\npath='../demo'\n[[bin]]\nname='one'\n[[bin]]\nname='two'\n",
        )
        .unwrap();
        assert_eq!(headers[0].path, ["package"]);
        assert_eq!(headers[0].kind, HeaderKind::Table);
        assert_eq!(headers[1].path, ["package"]);
        assert_eq!(headers[1].kind, HeaderKind::ArrayTable);
        assert_eq!(headers[2].path, ["dependencies", "demo"]);
        assert_eq!(headers[2].kind, HeaderKind::Table);
        assert_eq!(headers[3].kind, HeaderKind::ArrayTable);
        assert_eq!(headers[4].kind, HeaderKind::ArrayTable);
    }

    #[test]
    fn flattened_values_retain_their_defining_assignment_group() {
        let parsed = parse_with_origins(
            "package = { name = 'demo', metadata = { tag = 'x' } }\narray = [{ nested = { item = 1 } }]\n\"[]\" = { child = { value = 2 } }\n[dependencies]\ndemo = { path = '../demo' }\n[dependencies.contract]\npath = '../contract'\n",
        )
        .unwrap();
        assert_eq!(parsed.entries.len(), parsed.entry_origins.len());
        let origin = |path: &[&str]| {
            let index = parsed
                .entries
                .iter()
                .position(|entry| {
                    entry
                        .path
                        .iter()
                        .map(String::as_str)
                        .eq(path.iter().copied())
                })
                .unwrap();
            parsed.entry_origins[index]
        };
        assert_eq!(origin(&["package"]), origin(&["package", "name"]));
        assert_eq!(
            origin(&["package"]),
            origin(&["package", "metadata", "tag"])
        );
        assert_eq!(
            origin(&["dependencies", "demo"]),
            origin(&["dependencies", "demo", "path"])
        );
        assert!(matches!(origin(&["dependencies"]), EntryOrigin::Header));
        assert!(matches!(
            origin(&["dependencies", "contract"]),
            EntryOrigin::Header
        ));
        assert_eq!(parsed.headers.len(), 2);
        assert_eq!(parsed.inline_tables.len(), 5);
        assert!(parsed.inline_tables.iter().all(|table| {
            parsed
                .entries
                .get(table.marker_entry)
                .is_some_and(|entry| entry.value == super::Value::Table)
        }));
        assert!(parsed
            .inline_tables
            .iter()
            .any(|table| { parsed.entries[table.marker_entry].path == ["[]".to_string()] }));
        let closed_contract = parsed
            .inline_tables
            .iter()
            .find(|table| {
                parsed.entries[table.marker_entry]
                    .path
                    .iter()
                    .map(String::as_str)
                    .eq(["dependencies", "demo"])
            })
            .unwrap();
        let path_index = parsed
            .entries
            .iter()
            .position(|entry| {
                entry
                    .path
                    .iter()
                    .map(String::as_str)
                    .eq(["dependencies", "demo", "path"])
            })
            .unwrap();
        assert!((closed_contract.first_entry..closed_contract.end_entry).contains(&path_index));
        assert_eq!(closed_contract.marker_entry, closed_contract.end_entry);
        let (_, old_headers) = parse_with_headers("[package]\nname = 'demo'\n").unwrap();
        assert_eq!(old_headers.len(), 1);
    }
}
