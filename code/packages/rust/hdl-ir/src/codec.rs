//! # HIR ⇄ JSON, one reader and one writer per type
//!
//! Each type has a `write_x` that emits it and a `read_x` that rebuilds it from
//! the parsed tree. They are kept next to each other so a field added to one is
//! visibly missing from the other.
//!
//! ## The schema rules (formerly `#[serde(...)]` attributes)
//!
//! * Object members are written in **struct declaration order**; a tagged node
//!   writes `"kind"` first.
//! * An `Option` that is `None` is **omitted**; reading accepts absent or
//!   `null`.
//! * Maps (`modules`, `libraries`, `connections`, `parameters`) are written
//!   with their **keys sorted**, so the same HIR always gives the same text.
//!   (`serde` wrote them in `HashMap` order, which changed from run to run.)
//! * Unknown members are ignored; duplicate known members and duplicate map
//!   keys are refused.
//! * Enumerations are strings. A struct or enum spelled as a JSON array or a
//!   single-key object, which the derived readers tolerated, is refused.

use std::collections::HashMap;

use coding_adventures_bounded_json::{JsonNumber, JsonValue};

use crate::expr::{Expr, LitValue};
use crate::hir::{Hir, SCHEMA_VERSION};
use crate::json::{
    as_bool, as_str, as_string, as_u32, as_vec, kind_tag, unknown_variant, wrong_type, Emitter,
    Fields, JsonError,
};
use crate::module::{
    ContAssign, Direction, Instance, Level, Library, Module, Net, NetKind, Parameter, Port,
    Process, SensitivityItem, SensitivityKind, Variable,
};
use crate::provenance::{Provenance, SourceLang, SourceLocation};
use crate::stmt::{CaseItem, Edge, Stmt};
use crate::types::{RecordField, Ty};

// ---------------------------------------------------------------------------
// Small building blocks
// ---------------------------------------------------------------------------

/// `"name":"value"`.
fn string_member(e: &mut Emitter, name: &str, value: &str) {
    e.key(name);
    e.string(value);
}

/// `"name":123`.
fn uint_member(e: &mut Emitter, name: &str, value: u32) {
    e.key(name);
    e.int(i64::from(value));
}

/// `"name":<node>`.
///
/// The writer comes before the value so that a `&Box<Expr>` coerces to the
/// `&Expr` the writer takes.
fn member<T>(e: &mut Emitter, name: &str, write: fn(&mut Emitter, &T), value: &T) {
    e.key(name);
    write(e, value);
}

/// `"name":<node>`, or nothing at all for `None`.
fn optional_member<T>(e: &mut Emitter, name: &str, value: Option<&T>, write: fn(&mut Emitter, &T)) {
    if let Some(value) = value {
        member(e, name, write, value);
    }
}

/// `"name":[...]`.
fn list_member<T>(e: &mut Emitter, name: &str, items: &[T], write: fn(&mut Emitter, &T)) {
    e.key(name);
    write_list(e, items, write);
}

fn write_list<T>(e: &mut Emitter, items: &[T], write: fn(&mut Emitter, &T)) {
    e.begin_array();
    for item in items {
        e.item();
        write(e, item);
    }
    e.end_array();
}

/// `"name":{...}` with the keys in sorted order.
fn map_member<T>(
    e: &mut Emitter,
    name: &str,
    map: &HashMap<String, T>,
    write: fn(&mut Emitter, &T),
) {
    let mut entries: Vec<(&String, &T)> = map.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    e.key(name);
    e.begin_object();
    for (key, value) in entries {
        member(e, key, write, value);
    }
    e.end_object();
}

fn provenance_member(e: &mut Emitter, provenance: &Option<Provenance>) {
    optional_member(e, "provenance", provenance.as_ref(), write_provenance);
}

/// A map, refusing a repeated key instead of silently keeping the last one.
///
/// Like [`as_vec`], it is not pre-sized from the member count: it grows with
/// the members that have been read successfully.
fn read_map<T>(
    v: &JsonValue,
    read: fn(&JsonValue) -> Result<T, JsonError>,
) -> Result<HashMap<String, T>, JsonError> {
    let JsonValue::Object(members) = v else {
        return Err(wrong_type(v, "a map"));
    };
    let mut map = HashMap::new();
    for (key, value) in members {
        if map.insert(key.clone(), read(value)?).is_some() {
            return Err(JsonError::new("duplicate key in a map"));
        }
    }
    Ok(map)
}

fn read_boxed_expr(v: &JsonValue) -> Result<Box<Expr>, JsonError> {
    read_expr(v).map(Box::new)
}

fn read_exprs(v: &JsonValue) -> Result<Vec<Expr>, JsonError> {
    as_vec(v, read_expr)
}

fn read_stmts(v: &JsonValue) -> Result<Vec<Stmt>, JsonError> {
    as_vec(v, read_stmt)
}

/// A string-valued enumeration: the writer and reader share one table.
macro_rules! string_enum {
    ($ty:ident, $write:ident, $read:ident, { $($variant:ident => $text:literal),+ $(,)? }) => {
        fn $write(e: &mut Emitter, value: &$ty) {
            e.string(match value {
                $($ty::$variant => $text),+
            });
        }

        fn $read(v: &JsonValue) -> Result<$ty, JsonError> {
            match as_str(v)? {
                $($text => Ok($ty::$variant),)+
                other => Err(unknown_variant(other, stringify!($ty))),
            }
        }
    };
}

string_enum!(Direction, write_direction, read_direction, {
    In => "in", Out => "out", Inout => "inout",
});
string_enum!(NetKind, write_net_kind, read_net_kind, {
    Signal => "signal", Wire => "wire", Reg => "reg", Tri => "tri", Wand => "wand",
    Wor => "wor", Supply0 => "supply0", Supply1 => "supply1",
    ResolvedSignal => "resolved_signal",
});
string_enum!(Level, write_level, read_level, {
    Behavioral => "behavioral", Structural => "structural", Unknown => "unknown",
});
string_enum!(SensitivityKind, write_sensitivity_kind, read_sensitivity_kind, {
    Posedge => "posedge", Negedge => "negedge", Change => "change", All => "all",
});
string_enum!(SourceLang, write_source_lang, read_source_lang, {
    Verilog => "verilog", Vhdl => "vhdl", RubyDsl => "ruby_dsl", Unknown => "unknown",
});

// ---------------------------------------------------------------------------
// Provenance
// ---------------------------------------------------------------------------

fn write_location(e: &mut Emitter, l: &SourceLocation) {
    e.begin_object();
    string_member(e, "file", &l.file);
    uint_member(e, "line", l.line);
    uint_member(e, "column", l.column);
    e.end_object();
}

fn read_location(v: &JsonValue) -> Result<SourceLocation, JsonError> {
    let f = Fields::of(v, ["file", "line", "column"], "struct SourceLocation")?;
    // Built directly, not through `SourceLocation::new`: its 1-based asserts
    // are for front-ends, and a reader must not panic on input.
    Ok(SourceLocation {
        file: as_string(f.require(0)?)?,
        line: as_u32(f.require(1)?)?,
        column: as_u32(f.require(2)?)?,
    })
}

fn write_provenance(e: &mut Emitter, p: &Provenance) {
    e.begin_object();
    member(e, "lang", write_source_lang, &p.lang);
    optional_member(e, "location", p.location.as_ref(), write_location);
    e.end_object();
}

fn read_provenance(v: &JsonValue) -> Result<Provenance, JsonError> {
    let f = Fields::of(v, ["lang", "location"], "struct Provenance")?;
    Ok(Provenance {
        lang: read_source_lang(f.require(0)?)?,
        location: f.optional(1, read_location)?,
    })
}

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

fn write_record_field(e: &mut Emitter, f: &RecordField) {
    e.begin_object();
    string_member(e, "name", &f.name);
    member(e, "ty", write_ty, &f.ty);
    e.end_object();
}

fn read_record_field(v: &JsonValue) -> Result<RecordField, JsonError> {
    let f = Fields::of(v, ["name", "ty"], "struct RecordField")?;
    Ok(RecordField {
        name: as_string(f.require(0)?)?,
        ty: Box::new(read_ty(f.require(1)?)?),
    })
}

fn write_ty(e: &mut Emitter, ty: &Ty) {
    e.begin_object();
    e.key("kind");
    match ty {
        Ty::Bit => e.string("bit"),
        Ty::Vec { width } => {
            e.string("vec");
            uint_member(e, "width", *width);
        }
        Ty::Int => e.string("int"),
        Ty::Bool => e.string("bool"),
        Ty::Real => e.string("real"),
        Ty::Array { size, element } => {
            e.string("array");
            uint_member(e, "size", *size);
            member(e, "element", write_ty, element);
        }
        Ty::Record { fields } => {
            e.string("record");
            list_member(e, "fields", fields, write_record_field);
        }
        Ty::Unknown => e.string("unknown"),
    }
    e.end_object();
}

fn read_ty(v: &JsonValue) -> Result<Ty, JsonError> {
    Ok(match kind_tag(v, "enum Ty")? {
        "bit" => Ty::Bit,
        "vec" => {
            let f = Fields::of(v, ["width"], "variant Ty::Vec")?;
            Ty::Vec {
                width: as_u32(f.require(0)?)?,
            }
        }
        "int" => Ty::Int,
        "bool" => Ty::Bool,
        "real" => Ty::Real,
        "array" => {
            let f = Fields::of(v, ["size", "element"], "variant Ty::Array")?;
            Ty::Array {
                size: as_u32(f.require(0)?)?,
                element: Box::new(read_ty(f.require(1)?)?),
            }
        }
        "record" => {
            let f = Fields::of(v, ["fields"], "variant Ty::Record")?;
            Ty::Record {
                fields: as_vec(f.require(0)?, read_record_field)?,
            }
        }
        "unknown" => Ty::Unknown,
        other => return Err(unknown_variant(other, "a Ty kind")),
    })
}

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

/// A literal is written bare; which JSON type it is says which variant it is.
fn write_lit(e: &mut Emitter, value: &LitValue) {
    match value {
        LitValue::Int(n) => e.int(*n),
        LitValue::Bool(b) => e.boolean(*b),
        LitValue::Float(x) => e.float(*x),
        LitValue::Str(s) => e.string(s),
        LitValue::Bits(bits) => write_list(e, bits, |e, b| e.int(i64::from(*b))),
    }
}

/// The order of preference is the old untagged enum's: `Int`, `Bool`, `Float`,
/// `Str`, `Bits`. So an integer above `i64::MAX`, up to `u64::MAX`, becomes a
/// `Float`. One outside `i64::MIN..=u64::MAX` never gets here: the parser
/// refuses it (the `serde` reader made a `Float` of it).
fn read_lit(v: &JsonValue) -> Result<LitValue, JsonError> {
    let no_match = || {
        wrong_type(
            v,
            "a literal value (integer, boolean, float, string or bits)",
        )
    };
    Ok(match v {
        JsonValue::Number(JsonNumber::Integer(n)) => LitValue::Int(*n),
        JsonValue::Number(JsonNumber::UInteger(n)) => match i64::try_from(*n) {
            Ok(n) => LitValue::Int(n),
            Err(_) => LitValue::Float(*n as f64),
        },
        JsonValue::Number(JsonNumber::Float(x)) => LitValue::Float(*x),
        JsonValue::Bool(b) => LitValue::Bool(*b),
        JsonValue::String(s) => LitValue::Str(s.clone()),
        JsonValue::Array(_) => LitValue::Bits(as_vec(v, |bit| {
            bit.as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .ok_or_else(no_match)
        })?),
        JsonValue::Null | JsonValue::Object(_) => return Err(no_match()),
    })
}

fn write_expr(e: &mut Emitter, expr: &Expr) {
    e.begin_object();
    e.key("kind");
    let provenance = match expr {
        Expr::Lit {
            value,
            ty,
            provenance,
        } => {
            e.string("lit");
            member(e, "value", write_lit, value);
            member(e, "type", write_ty, ty);
            provenance
        }
        Expr::NetRef { name, provenance } => {
            e.string("net_ref");
            string_member(e, "name", name);
            provenance
        }
        Expr::VarRef { name, provenance } => {
            e.string("var_ref");
            string_member(e, "name", name);
            provenance
        }
        Expr::PortRef { name, provenance } => {
            e.string("port_ref");
            string_member(e, "name", name);
            provenance
        }
        Expr::Slice {
            base,
            msb,
            lsb,
            provenance,
        } => {
            e.string("slice");
            member(e, "base", write_expr, base);
            uint_member(e, "msb", *msb);
            uint_member(e, "lsb", *lsb);
            provenance
        }
        Expr::Concat { parts, provenance } => {
            e.string("concat");
            list_member(e, "parts", parts, write_expr);
            provenance
        }
        Expr::Replication {
            count,
            body,
            provenance,
        } => {
            e.string("replication");
            member(e, "count", write_expr, count);
            member(e, "body", write_expr, body);
            provenance
        }
        Expr::Unary {
            op,
            operand,
            provenance,
        } => {
            e.string("unary");
            string_member(e, "op", op);
            member(e, "operand", write_expr, operand);
            provenance
        }
        Expr::Binary {
            op,
            lhs,
            rhs,
            provenance,
        } => {
            e.string("binary");
            string_member(e, "op", op);
            member(e, "lhs", write_expr, lhs);
            member(e, "rhs", write_expr, rhs);
            provenance
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            provenance,
        } => {
            e.string("ternary");
            member(e, "cond", write_expr, cond);
            member(e, "then_expr", write_expr, then_expr);
            member(e, "else_expr", write_expr, else_expr);
            provenance
        }
        Expr::FunCall {
            name,
            args,
            provenance,
        } => {
            e.string("fun_call");
            string_member(e, "name", name);
            list_member(e, "args", args, write_expr);
            provenance
        }
        Expr::SystemCall {
            name,
            args,
            provenance,
        } => {
            e.string("system_call");
            string_member(e, "name", name);
            list_member(e, "args", args, write_expr);
            provenance
        }
        Expr::Attr {
            base,
            name,
            args,
            provenance,
        } => {
            e.string("attr");
            member(e, "base", write_expr, base);
            string_member(e, "name", name);
            list_member(e, "args", args, write_expr);
            provenance
        }
    };
    provenance_member(e, provenance);
    e.end_object();
}

#[inline(never)]
fn read_expr_lit(v: &JsonValue) -> Result<Expr, JsonError> {
    let what = "enum Expr";
    Ok({
        let f = Fields::of(v, ["value", "type", "provenance"], what)?;
        Expr::Lit {
            value: read_lit(f.require(0)?)?,
            ty: read_ty(f.require(1)?)?,
            provenance: f.optional(2, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_expr_ref(v: &JsonValue, kind: &str) -> Result<Expr, JsonError> {
    let what = "enum Expr";
    Ok({
        let f = Fields::of(v, ["name", "provenance"], what)?;
        let name = as_string(f.require(0)?)?;
        let provenance = f.optional(1, read_provenance)?;
        match kind {
            "net_ref" => Expr::NetRef { name, provenance },
            "var_ref" => Expr::VarRef { name, provenance },
            _ => Expr::PortRef { name, provenance },
        }
    })
}

#[inline(never)]
fn read_expr_slice(v: &JsonValue) -> Result<Expr, JsonError> {
    let what = "enum Expr";
    Ok({
        let f = Fields::of(v, ["base", "msb", "lsb", "provenance"], what)?;
        Expr::Slice {
            base: read_boxed_expr(f.require(0)?)?,
            msb: as_u32(f.require(1)?)?,
            lsb: as_u32(f.require(2)?)?,
            provenance: f.optional(3, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_expr_concat(v: &JsonValue) -> Result<Expr, JsonError> {
    let what = "enum Expr";
    Ok({
        let f = Fields::of(v, ["parts", "provenance"], what)?;
        Expr::Concat {
            parts: read_exprs(f.require(0)?)?,
            provenance: f.optional(1, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_expr_replication(v: &JsonValue) -> Result<Expr, JsonError> {
    let what = "enum Expr";
    Ok({
        let f = Fields::of(v, ["count", "body", "provenance"], what)?;
        Expr::Replication {
            count: read_boxed_expr(f.require(0)?)?,
            body: read_boxed_expr(f.require(1)?)?,
            provenance: f.optional(2, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_expr_unary(v: &JsonValue) -> Result<Expr, JsonError> {
    let what = "enum Expr";
    Ok({
        let f = Fields::of(v, ["op", "operand", "provenance"], what)?;
        Expr::Unary {
            op: as_string(f.require(0)?)?,
            operand: read_boxed_expr(f.require(1)?)?,
            provenance: f.optional(2, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_expr_binary(v: &JsonValue) -> Result<Expr, JsonError> {
    let what = "enum Expr";
    Ok({
        let f = Fields::of(v, ["op", "lhs", "rhs", "provenance"], what)?;
        Expr::Binary {
            op: as_string(f.require(0)?)?,
            lhs: read_boxed_expr(f.require(1)?)?,
            rhs: read_boxed_expr(f.require(2)?)?,
            provenance: f.optional(3, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_expr_ternary(v: &JsonValue) -> Result<Expr, JsonError> {
    let what = "enum Expr";
    Ok({
        let f = Fields::of(v, ["cond", "then_expr", "else_expr", "provenance"], what)?;
        Expr::Ternary {
            cond: read_boxed_expr(f.require(0)?)?,
            then_expr: read_boxed_expr(f.require(1)?)?,
            else_expr: read_boxed_expr(f.require(2)?)?,
            provenance: f.optional(3, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_expr_fun_call_or_system_call(v: &JsonValue, kind: &str) -> Result<Expr, JsonError> {
    let what = "enum Expr";
    Ok({
        let f = Fields::of(v, ["name", "args", "provenance"], what)?;
        let name = as_string(f.require(0)?)?;
        let args = f.defaulted(1, Vec::new, read_exprs)?;
        let provenance = f.optional(2, read_provenance)?;
        if kind == "fun_call" {
            Expr::FunCall {
                name,
                args,
                provenance,
            }
        } else {
            Expr::SystemCall {
                name,
                args,
                provenance,
            }
        }
    })
}

#[inline(never)]
fn read_expr_attr(v: &JsonValue) -> Result<Expr, JsonError> {
    let what = "enum Expr";
    Ok({
        let f = Fields::of(v, ["base", "name", "args", "provenance"], what)?;
        Expr::Attr {
            base: read_boxed_expr(f.require(0)?)?,
            name: as_string(f.require(1)?)?,
            args: f.defaulted(2, Vec::new, read_exprs)?,
            provenance: f.optional(3, read_provenance)?,
        }
    })
}

fn read_expr(v: &JsonValue) -> Result<Expr, JsonError> {
    let what = "enum Expr";
    match kind_tag(v, what)? {
        "lit" => read_expr_lit(v),
        kind @ ("net_ref" | "var_ref" | "port_ref") => read_expr_ref(v, kind),
        "slice" => read_expr_slice(v),
        "concat" => read_expr_concat(v),
        "replication" => read_expr_replication(v),
        "unary" => read_expr_unary(v),
        "binary" => read_expr_binary(v),
        "ternary" => read_expr_ternary(v),
        kind @ ("fun_call" | "system_call") => read_expr_fun_call_or_system_call(v, kind),
        "attr" => read_expr_attr(v),
        other => Err(unknown_variant(other, "an Expr kind")),
    }
}

// ---------------------------------------------------------------------------
// Statements
// ---------------------------------------------------------------------------

fn write_case_item(e: &mut Emitter, item: &CaseItem) {
    e.begin_object();
    list_member(e, "choices", &item.choices, write_expr);
    list_member(e, "body", &item.body, write_stmt);
    e.end_object();
}

fn read_case_item(v: &JsonValue) -> Result<CaseItem, JsonError> {
    let f = Fields::of(v, ["choices", "body"], "struct CaseItem")?;
    Ok(CaseItem {
        choices: read_exprs(f.require(0)?)?,
        body: read_stmts(f.require(1)?)?,
    })
}

fn write_edge(e: &mut Emitter, edge: &Edge) {
    e.begin_object();
    string_member(e, "edge", &edge.edge);
    member(e, "expr", write_expr, &edge.expr);
    e.end_object();
}

fn read_edge(v: &JsonValue) -> Result<Edge, JsonError> {
    let f = Fields::of(v, ["edge", "expr"], "struct Edge")?;
    Ok(Edge {
        edge: as_string(f.require(0)?)?,
        expr: read_expr(f.require(1)?)?,
    })
}

fn write_stmt(e: &mut Emitter, stmt: &Stmt) {
    e.begin_object();
    e.key("kind");
    let provenance = match stmt {
        Stmt::Blocking {
            target,
            rhs,
            delay,
            provenance,
        } => {
            e.string("blocking");
            member(e, "target", write_expr, target);
            member(e, "rhs", write_expr, rhs);
            optional_member(e, "delay", delay.as_deref(), write_expr);
            provenance
        }
        Stmt::Nonblocking {
            target,
            rhs,
            delay,
            provenance,
        } => {
            e.string("nonblocking");
            member(e, "target", write_expr, target);
            member(e, "rhs", write_expr, rhs);
            optional_member(e, "delay", delay.as_deref(), write_expr);
            provenance
        }
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            provenance,
        } => {
            e.string("if");
            member(e, "cond", write_expr, cond);
            list_member(e, "then_branch", then_branch, write_stmt);
            if !else_branch.is_empty() {
                list_member(e, "else_branch", else_branch, write_stmt);
            }
            provenance
        }
        Stmt::Case {
            expr,
            case_kind,
            items,
            default,
            provenance,
        } => {
            e.string("case");
            member(e, "expr", write_expr, expr);
            string_member(e, "case_kind", case_kind);
            list_member(e, "items", items, write_case_item);
            if let Some(default) = default {
                list_member(e, "default", default, write_stmt);
            }
            provenance
        }
        Stmt::For {
            init,
            cond,
            step,
            body,
            provenance,
        } => {
            e.string("for");
            member(e, "init", write_stmt, init);
            member(e, "cond", write_expr, cond);
            member(e, "step", write_stmt, step);
            list_member(e, "body", body, write_stmt);
            provenance
        }
        Stmt::While {
            cond,
            body,
            provenance,
        } => {
            e.string("while");
            member(e, "cond", write_expr, cond);
            list_member(e, "body", body, write_stmt);
            provenance
        }
        Stmt::Repeat {
            count,
            body,
            provenance,
        } => {
            e.string("repeat");
            member(e, "count", write_expr, count);
            list_member(e, "body", body, write_stmt);
            provenance
        }
        Stmt::Forever { body, provenance } => {
            e.string("forever");
            list_member(e, "body", body, write_stmt);
            provenance
        }
        Stmt::Wait {
            on,
            until,
            for_,
            provenance,
        } => {
            e.string("wait");
            list_member(e, "on", on, write_expr);
            optional_member(e, "until", until.as_deref(), write_expr);
            optional_member(e, "for", for_.as_deref(), write_expr);
            provenance
        }
        Stmt::Delay {
            amount,
            body,
            provenance,
        } => {
            e.string("delay");
            member(e, "amount", write_expr, amount);
            list_member(e, "body", body, write_stmt);
            provenance
        }
        Stmt::Event {
            events,
            body,
            provenance,
        } => {
            e.string("event");
            list_member(e, "events", events, write_edge);
            list_member(e, "body", body, write_stmt);
            provenance
        }
        Stmt::Assert {
            cond,
            message,
            severity,
            provenance,
        } => {
            e.string("assert");
            member(e, "cond", write_expr, cond);
            optional_member(e, "message", message.as_deref(), write_expr);
            string_member(e, "severity", severity);
            provenance
        }
        Stmt::Report {
            message,
            severity,
            provenance,
        } => {
            e.string("report");
            member(e, "message", write_expr, message);
            string_member(e, "severity", severity);
            provenance
        }
        Stmt::Disable { target, provenance } => {
            e.string("disable");
            string_member(e, "target", target);
            provenance
        }
        Stmt::Return { value, provenance } => {
            e.string("return");
            optional_member(e, "value", value.as_deref(), write_expr);
            provenance
        }
        Stmt::Null { provenance } => {
            e.string("null");
            provenance
        }
        Stmt::ExprStmt { expr, provenance } => {
            e.string("expr_stmt");
            member(e, "expr", write_expr, expr);
            provenance
        }
    };
    provenance_member(e, provenance);
    e.end_object();
}

fn read_boxed_stmt(v: &JsonValue) -> Result<Box<Stmt>, JsonError> {
    read_stmt(v).map(Box::new)
}

#[inline(never)]
fn read_stmt_blocking_or_nonblocking(v: &JsonValue, kind: &str) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["target", "rhs", "delay", "provenance"], what)?;
        let target = read_expr(f.require(0)?)?;
        let rhs = read_expr(f.require(1)?)?;
        let delay = f.optional(2, read_boxed_expr)?;
        let provenance = f.optional(3, read_provenance)?;
        if kind == "blocking" {
            Stmt::Blocking {
                target,
                rhs,
                delay,
                provenance,
            }
        } else {
            Stmt::Nonblocking {
                target,
                rhs,
                delay,
                provenance,
            }
        }
    })
}

#[inline(never)]
fn read_stmt_if(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(
            v,
            ["cond", "then_branch", "else_branch", "provenance"],
            what,
        )?;
        Stmt::If {
            cond: read_expr(f.require(0)?)?,
            then_branch: read_stmts(f.require(1)?)?,
            else_branch: f.defaulted(2, Vec::new, read_stmts)?,
            provenance: f.optional(3, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_case(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(
            v,
            ["expr", "case_kind", "items", "default", "provenance"],
            what,
        )?;
        Stmt::Case {
            expr: read_expr(f.require(0)?)?,
            case_kind: f.defaulted(1, String::new, as_string)?,
            items: as_vec(f.require(2)?, read_case_item)?,
            default: f.optional(3, read_stmts)?,
            provenance: f.optional(4, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_for(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["init", "cond", "step", "body", "provenance"], what)?;
        Stmt::For {
            init: read_boxed_stmt(f.require(0)?)?,
            cond: read_expr(f.require(1)?)?,
            step: read_boxed_stmt(f.require(2)?)?,
            body: read_stmts(f.require(3)?)?,
            provenance: f.optional(4, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_while(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["cond", "body", "provenance"], what)?;
        Stmt::While {
            cond: read_expr(f.require(0)?)?,
            body: read_stmts(f.require(1)?)?,
            provenance: f.optional(2, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_repeat(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["count", "body", "provenance"], what)?;
        Stmt::Repeat {
            count: read_expr(f.require(0)?)?,
            body: read_stmts(f.require(1)?)?,
            provenance: f.optional(2, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_forever(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["body", "provenance"], what)?;
        Stmt::Forever {
            body: read_stmts(f.require(0)?)?,
            provenance: f.optional(1, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_wait(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["on", "until", "for", "provenance"], what)?;
        Stmt::Wait {
            on: f.defaulted(0, Vec::new, read_exprs)?,
            until: f.optional(1, read_boxed_expr)?,
            for_: f.optional(2, read_boxed_expr)?,
            provenance: f.optional(3, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_delay(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["amount", "body", "provenance"], what)?;
        Stmt::Delay {
            amount: read_expr(f.require(0)?)?,
            body: read_stmts(f.require(1)?)?,
            provenance: f.optional(2, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_event(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["events", "body", "provenance"], what)?;
        Stmt::Event {
            events: as_vec(f.require(0)?, read_edge)?,
            body: read_stmts(f.require(1)?)?,
            provenance: f.optional(2, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_assert(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["cond", "message", "severity", "provenance"], what)?;
        Stmt::Assert {
            cond: read_expr(f.require(0)?)?,
            message: f.optional(1, read_boxed_expr)?,
            severity: f.defaulted(2, || "error".to_string(), as_string)?,
            provenance: f.optional(3, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_report(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["message", "severity", "provenance"], what)?;
        Stmt::Report {
            message: read_expr(f.require(0)?)?,
            severity: f.defaulted(1, || "note".to_string(), as_string)?,
            provenance: f.optional(2, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_disable(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["target", "provenance"], what)?;
        Stmt::Disable {
            target: as_string(f.require(0)?)?,
            provenance: f.optional(1, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_return(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["value", "provenance"], what)?;
        Stmt::Return {
            value: f.optional(0, read_boxed_expr)?,
            provenance: f.optional(1, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_null(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["provenance"], what)?;
        Stmt::Null {
            provenance: f.optional(0, read_provenance)?,
        }
    })
}

#[inline(never)]
fn read_stmt_expr_stmt(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    Ok({
        let f = Fields::of(v, ["expr", "provenance"], what)?;
        Stmt::ExprStmt {
            expr: read_expr(f.require(0)?)?,
            provenance: f.optional(1, read_provenance)?,
        }
    })
}

fn read_stmt(v: &JsonValue) -> Result<Stmt, JsonError> {
    let what = "enum Stmt";
    match kind_tag(v, what)? {
        kind @ ("blocking" | "nonblocking") => read_stmt_blocking_or_nonblocking(v, kind),
        "if" => read_stmt_if(v),
        "case" => read_stmt_case(v),
        "for" => read_stmt_for(v),
        "while" => read_stmt_while(v),
        "repeat" => read_stmt_repeat(v),
        "forever" => read_stmt_forever(v),
        "wait" => read_stmt_wait(v),
        "delay" => read_stmt_delay(v),
        "event" => read_stmt_event(v),
        "assert" => read_stmt_assert(v),
        "report" => read_stmt_report(v),
        "disable" => read_stmt_disable(v),
        "return" => read_stmt_return(v),
        "null" => read_stmt_null(v),
        "expr_stmt" => read_stmt_expr_stmt(v),
        other => Err(unknown_variant(other, "a Stmt kind")),
    }
}

// ---------------------------------------------------------------------------
// Module contents
// ---------------------------------------------------------------------------

fn write_port(e: &mut Emitter, p: &Port) {
    e.begin_object();
    string_member(e, "name", &p.name);
    member(e, "type", write_ty, &p.ty);
    member(e, "direction", write_direction, &p.direction);
    provenance_member(e, &p.provenance);
    e.end_object();
}

fn read_port(v: &JsonValue) -> Result<Port, JsonError> {
    let f = Fields::of(
        v,
        ["name", "type", "direction", "provenance"],
        "struct Port",
    )?;
    Ok(Port {
        name: as_string(f.require(0)?)?,
        ty: read_ty(f.require(1)?)?,
        direction: read_direction(f.require(2)?)?,
        provenance: f.optional(3, read_provenance)?,
    })
}

fn write_net(e: &mut Emitter, n: &Net) {
    e.begin_object();
    string_member(e, "name", &n.name);
    member(e, "type", write_ty, &n.ty);
    member(e, "kind", write_net_kind, &n.kind);
    optional_member(e, "initial", n.initial.as_ref(), write_expr);
    provenance_member(e, &n.provenance);
    e.end_object();
}

fn read_net(v: &JsonValue) -> Result<Net, JsonError> {
    let f = Fields::of(
        v,
        ["name", "type", "kind", "initial", "provenance"],
        "struct Net",
    )?;
    Ok(Net {
        name: as_string(f.require(0)?)?,
        ty: read_ty(f.require(1)?)?,
        kind: f.defaulted(2, NetKind::default, read_net_kind)?,
        initial: f.optional(3, read_expr)?,
        provenance: f.optional(4, read_provenance)?,
    })
}

fn write_variable(e: &mut Emitter, var: &Variable) {
    e.begin_object();
    string_member(e, "name", &var.name);
    member(e, "type", write_ty, &var.ty);
    optional_member(e, "initial", var.initial.as_ref(), write_expr);
    provenance_member(e, &var.provenance);
    e.end_object();
}

fn read_variable(v: &JsonValue) -> Result<Variable, JsonError> {
    let f = Fields::of(
        v,
        ["name", "type", "initial", "provenance"],
        "struct Variable",
    )?;
    Ok(Variable {
        name: as_string(f.require(0)?)?,
        ty: read_ty(f.require(1)?)?,
        initial: f.optional(2, read_expr)?,
        provenance: f.optional(3, read_provenance)?,
    })
}

fn write_parameter(e: &mut Emitter, p: &Parameter) {
    e.begin_object();
    string_member(e, "name", &p.name);
    member(e, "type", write_ty, &p.ty);
    member(e, "default", write_expr, &p.default);
    provenance_member(e, &p.provenance);
    e.end_object();
}

fn read_parameter(v: &JsonValue) -> Result<Parameter, JsonError> {
    let f = Fields::of(
        v,
        ["name", "type", "default", "provenance"],
        "struct Parameter",
    )?;
    Ok(Parameter {
        name: as_string(f.require(0)?)?,
        ty: read_ty(f.require(1)?)?,
        default: read_expr(f.require(2)?)?,
        provenance: f.optional(3, read_provenance)?,
    })
}

fn write_instance(e: &mut Emitter, i: &Instance) {
    e.begin_object();
    string_member(e, "name", &i.name);
    string_member(e, "module", &i.module);
    map_member(e, "connections", &i.connections, write_expr);
    map_member(e, "parameters", &i.parameters, write_expr);
    provenance_member(e, &i.provenance);
    e.end_object();
}

fn read_expr_map(v: &JsonValue) -> Result<HashMap<String, Expr>, JsonError> {
    read_map(v, read_expr)
}

fn read_instance(v: &JsonValue) -> Result<Instance, JsonError> {
    let f = Fields::of(
        v,
        ["name", "module", "connections", "parameters", "provenance"],
        "struct Instance",
    )?;
    Ok(Instance {
        name: as_string(f.require(0)?)?,
        module: as_string(f.require(1)?)?,
        connections: f.defaulted(2, HashMap::new, read_expr_map)?,
        parameters: f.defaulted(3, HashMap::new, read_expr_map)?,
        provenance: f.optional(4, read_provenance)?,
    })
}

fn write_cont_assign(e: &mut Emitter, a: &ContAssign) {
    e.begin_object();
    member(e, "target", write_expr, &a.target);
    member(e, "rhs", write_expr, &a.rhs);
    provenance_member(e, &a.provenance);
    e.end_object();
}

fn read_cont_assign(v: &JsonValue) -> Result<ContAssign, JsonError> {
    let f = Fields::of(v, ["target", "rhs", "provenance"], "struct ContAssign")?;
    Ok(ContAssign {
        target: read_expr(f.require(0)?)?,
        rhs: read_expr(f.require(1)?)?,
        provenance: f.optional(2, read_provenance)?,
    })
}

fn write_sensitivity(e: &mut Emitter, s: &SensitivityItem) {
    e.begin_object();
    member(e, "kind", write_sensitivity_kind, &s.kind);
    member(e, "expr", write_expr, &s.expr);
    e.end_object();
}

fn read_sensitivity(v: &JsonValue) -> Result<SensitivityItem, JsonError> {
    let f = Fields::of(v, ["kind", "expr"], "struct SensitivityItem")?;
    Ok(SensitivityItem {
        kind: read_sensitivity_kind(f.require(0)?)?,
        expr: read_expr(f.require(1)?)?,
    })
}

fn write_process(e: &mut Emitter, p: &Process) {
    e.begin_object();
    list_member(e, "sensitivity", &p.sensitivity, write_sensitivity);
    list_member(e, "variables", &p.variables, write_variable);
    list_member(e, "body", &p.body, write_stmt);
    e.key("is_initial");
    e.boolean(p.is_initial);
    provenance_member(e, &p.provenance);
    e.end_object();
}

fn read_process(v: &JsonValue) -> Result<Process, JsonError> {
    let f = Fields::of(
        v,
        [
            "sensitivity",
            "variables",
            "body",
            "is_initial",
            "provenance",
        ],
        "struct Process",
    )?;
    Ok(Process {
        sensitivity: f.defaulted(0, Vec::new, |v| as_vec(v, read_sensitivity))?,
        variables: f.defaulted(1, Vec::new, |v| as_vec(v, read_variable))?,
        body: read_stmts(f.require(2)?)?,
        is_initial: as_bool(f.require(3)?)?,
        provenance: f.optional(4, read_provenance)?,
    })
}

// ---------------------------------------------------------------------------
// Module, Library, Hir
// ---------------------------------------------------------------------------

fn write_module(e: &mut Emitter, m: &Module) {
    e.begin_object();
    string_member(e, "name", &m.name);
    list_member(e, "ports", &m.ports, write_port);
    list_member(e, "nets", &m.nets, write_net);
    list_member(e, "parameters", &m.parameters, write_parameter);
    list_member(e, "instances", &m.instances, write_instance);
    list_member(e, "cont_assigns", &m.cont_assigns, write_cont_assign);
    list_member(e, "processes", &m.processes, write_process);
    member(e, "level", write_level, &m.level);
    provenance_member(e, &m.provenance);
    e.end_object();
}

fn read_module(v: &JsonValue) -> Result<Module, JsonError> {
    let f = Fields::of(
        v,
        [
            "name",
            "ports",
            "nets",
            "parameters",
            "instances",
            "cont_assigns",
            "processes",
            "level",
            "provenance",
        ],
        "struct Module",
    )?;
    Ok(Module {
        name: as_string(f.require(0)?)?,
        ports: f.defaulted(1, Vec::new, |v| as_vec(v, read_port))?,
        nets: f.defaulted(2, Vec::new, |v| as_vec(v, read_net))?,
        parameters: f.defaulted(3, Vec::new, |v| as_vec(v, read_parameter))?,
        instances: f.defaulted(4, Vec::new, |v| as_vec(v, read_instance))?,
        cont_assigns: f.defaulted(5, Vec::new, |v| as_vec(v, read_cont_assign))?,
        processes: f.defaulted(6, Vec::new, |v| as_vec(v, read_process))?,
        level: f.defaulted(7, Level::default, read_level)?,
        provenance: f.optional(8, read_provenance)?,
    })
}

fn read_module_map(v: &JsonValue) -> Result<HashMap<String, Module>, JsonError> {
    read_map(v, read_module)
}

fn write_library(e: &mut Emitter, l: &Library) {
    e.begin_object();
    string_member(e, "name", &l.name);
    map_member(e, "modules", &l.modules, write_module);
    e.end_object();
}

fn read_library(v: &JsonValue) -> Result<Library, JsonError> {
    let f = Fields::of(v, ["name", "modules"], "struct Library")?;
    Ok(Library {
        name: as_string(f.require(0)?)?,
        modules: read_module_map(f.require(1)?)?,
    })
}

pub(crate) fn write_hir(e: &mut Emitter, hir: &Hir) {
    e.begin_object();
    string_member(e, "format", &hir.format);
    string_member(e, "version", &hir.version);
    string_member(e, "top", &hir.top);
    map_member(e, "modules", &hir.modules, write_module);
    map_member(e, "libraries", &hir.libraries, write_library);
    provenance_member(e, &hir.provenance);
    e.end_object();
}

/// Rebuild the document. `format` and `version` are returned as read; the
/// caller checks them.
pub(crate) fn read_hir(v: &JsonValue) -> Result<Hir, JsonError> {
    let f = Fields::of(
        v,
        [
            "format",
            "version",
            "top",
            "modules",
            "libraries",
            "provenance",
        ],
        "struct Hir",
    )?;
    Ok(Hir {
        format: f.defaulted(0, || "HIR".to_string(), as_string)?,
        version: f.defaulted(1, || SCHEMA_VERSION.to_string(), as_string)?,
        top: as_string(f.require(2)?)?,
        modules: f.defaulted(3, HashMap::new, read_module_map)?,
        libraries: f.defaulted(4, HashMap::new, |v| read_map(v, read_library))?,
        provenance: f.optional(5, read_provenance)?,
    })
}
