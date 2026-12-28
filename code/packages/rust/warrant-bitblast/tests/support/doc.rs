//! Parse, check and run hardware documents from source text, through the real
//! parser and checker (VER04w 13.1: "all as source text").

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use coding_adventures_warrant_grammar::checker::{
    check_hardware, CheckedWarrantModule, Checker, CheckerLimits, Type,
};
use coding_adventures_warrant_grammar::codegen::{CodegenLimits, EvalValue, Evaluator};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_hardware_document, Declaration, ParserLimits, TypeExpr, WarrantFile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

/// The repository root (four levels above `CARGO_MANIFEST_DIR`).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("repository root")
        .to_path_buf()
}

/// A hardware document with one indented line per entry of `lines`.
pub fn hw(lines: &[&str]) -> String {
    let mut s = String::from("warrant t v1 profile hardware\n");
    for l in lines {
        s.push_str("  ");
        s.push_str(l);
        s.push('\n');
    }
    s
}

/// Why a document did not make it to a checked module.
#[derive(Debug)]
pub enum Front {
    /// The parser (or admission, or layout) refused it: the diagnostic code (`W0001`,
    /// `W0811`, ...; `admit` or `layout` for the two stages before the parser) and text.
    Parse(String, String),
    /// The checker refused it: the diagnostic code and text.
    Check(String, String),
}

impl Front {
    /// The diagnostic code of the refusal.
    pub fn code(&self) -> &str {
        match self {
            Front::Parse(c, _) | Front::Check(c, _) => c,
        }
    }
}

/// Parse and check `src` with the hardware entries and hand the pair to `f`.
pub fn with_doc<R>(
    src: &str,
    f: impl for<'a> FnOnce(&WarrantFile<'a>, &CheckedWarrantModule) -> R,
) -> Result<R, Front> {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default())
        .map_err(|e| Front::Parse("admit".into(), format!("{e:?}")))?;
    let layout = capture_layout(&doc, LayoutLimits::default())
        .map_err(|e| Front::Parse("layout".into(), format!("{e:?}")))?;
    let file = parse_hardware_document(&layout, &doc, ParserLimits::default())
        .map_err(|e| Front::Parse(e.code().to_string(), e.to_string()))?;
    let checked = check_hardware(&file).map_err(|e| Front::Check(e.code.to_string(), e.to_string()))?;
    Ok(f(&file, &checked))
}

/// [`with_checked`] with the parser's depth limit at its ceiling (128) and the checker's
/// raised to `max_depth`: the defaults of 64 refuse a nesting of 64, or a call chain of 70
/// models, before the bit-blaster ever sees it.
pub fn with_checked_limits<R>(
    src: &str,
    max_depth: usize,
    f: impl for<'a> FnOnce(&WarrantFile<'a>, &CheckedWarrantModule) -> R,
) -> Result<R, Front> {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default())
        .map_err(|e| Front::Parse("admit".into(), format!("{e:?}")))?;
    let layout = capture_layout(&doc, LayoutLimits::default())
        .map_err(|e| Front::Parse("layout".into(), format!("{e:?}")))?;
    let parser = ParserLimits { max_depth: 128, ..ParserLimits::default() }; // the ceiling
    let file = parse_hardware_document(&layout, &doc, parser)
        .map_err(|e| Front::Parse(e.code().to_string(), e.to_string()))?;
    let limits = CheckerLimits { max_depth, ..CheckerLimits::default() };
    let checked = Checker::new_hardware(&file, limits)
        .check()
        .map_err(|e| Front::Check(e.code.to_string(), e.to_string()))?;
    Ok(f(&file, &checked))
}

/// [`with_doc`] for a document that must be well formed.
pub fn with_checked<R>(
    src: &str,
    f: impl for<'a> FnOnce(&WarrantFile<'a>, &CheckedWarrantModule) -> R,
) -> R {
    with_doc(src, f).unwrap_or_else(|e| panic!("front end refused:\n{src}\n{e:?}"))
}

/// Parse only (no check): how an ill-typed tree reaches the lowering.
pub fn with_parsed<R>(src: &str, f: impl for<'a> FnOnce(&WarrantFile<'a>) -> R) -> R {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_hardware_document(&layout, &doc, ParserLimits::default())
        .unwrap_or_else(|e| panic!("parse: {e}\n{src}"));
    f(&file)
}

/// The test's OWN reading of a flat-able type, written from VER04y 3.2 and 3.6 and
/// sharing no code with the crate under test.  The layout rule it states is the whole
/// rule: declaration order, depth first, the first leaf in the lowest bits.
#[derive(Debug, Clone)]
pub enum Shape {
    Bool,
    Bits(u32),
    Tuple(Vec<Shape>),
    Record(String, Vec<(String, Shape)>),
}

impl Shape {
    pub fn width(&self) -> u32 {
        match self {
            Shape::Bool => 1,
            Shape::Bits(n) => *n,
            Shape::Tuple(items) => items.iter().map(Shape::width).sum(),
            Shape::Record(_, fields) => fields.iter().map(|(_, s)| s.width()).sum(),
        }
    }

    /// `(port name, width)` of every leaf, in layout order.
    pub fn leaves(&self, name: &str, out: &mut Vec<(String, u32)>) {
        match self {
            Shape::Bool | Shape::Bits(_) => out.push((name.to_string(), self.width())),
            Shape::Tuple(items) => {
                for (i, s) in items.iter().enumerate() {
                    s.leaves(&format!("{name}.{i}"), out);
                }
            }
            Shape::Record(_, fields) => {
                for (f, s) in fields {
                    s.leaves(&format!("{name}.{f}"), out);
                }
            }
        }
    }

    /// The evaluator value whose leaves are the next entries of `leaves`.
    fn value(&self, leaves: &mut std::slice::Iter<'_, u32>) -> EvalValue {
        match self {
            Shape::Bool => EvalValue::Bool(*leaves.next().expect("leaf") != 0),
            Shape::Bits(n) => EvalValue::Bits {
                width: *n,
                value: *leaves.next().expect("leaf"),
            },
            Shape::Tuple(items) => {
                EvalValue::Tuple(items.iter().map(|s| s.value(leaves)).collect())
            }
            Shape::Record(name, fields) => EvalValue::Con {
                ty: name.clone(),
                index: 0,
                ctor: name.clone(),
                record: true,
                fields: fields.iter().map(|(_, s)| s.value(leaves)).collect(),
            },
        }
    }

    /// The flat integer of a value of this shape: `(bits, width)`.
    fn flat(&self, v: &EvalValue) -> u32 {
        let (mut out, mut at) = (0u32, 0u32);
        self.flat_into(v, &mut out, &mut at);
        out
    }

    fn flat_into(&self, v: &EvalValue, out: &mut u32, at: &mut u32) {
        match (self, v) {
            (Shape::Bool, EvalValue::Bool(b)) => {
                *out |= u32::from(*b) << *at;
                *at += 1;
            }
            (Shape::Bits(n), EvalValue::Bits { width, value }) if width == n => {
                *out |= value << *at;
                *at += n;
            }
            (Shape::Tuple(items), EvalValue::Tuple(vs)) if items.len() == vs.len() => {
                items.iter().zip(vs).for_each(|(s, v)| s.flat_into(v, out, at));
            }
            (Shape::Record(name, fields), EvalValue::Con { ty, fields: vs, .. })
                if ty == name && fields.len() == vs.len() =>
            {
                fields
                    .iter()
                    .zip(vs)
                    .for_each(|((_, s), v)| s.flat_into(v, out, at));
            }
            other => panic!("the evaluator returned a value of another shape: {other:?}"),
        }
    }
}

fn shape(file: &WarrantFile<'_>, checked: &CheckedWarrantModule, t: &Type) -> Option<Shape> {
    Some(match t {
        Type::Bool => Shape::Bool,
        Type::Bits(n) => Shape::Bits(*n),
        Type::Tuple(ts) => Shape::Tuple(
            ts.iter()
                .map(|t| shape(file, checked, t))
                .collect::<Option<_>>()?,
        ),
        Type::Adt(name) => record(file, checked, name)?,
        _ => return None,
    })
}

fn record(file: &WarrantFile<'_>, checked: &CheckedWarrantModule, name: &str) -> Option<Shape> {
    let decl = file.declarations.iter().find_map(|d| match d {
        Declaration::Record(r) if r.name == name => Some(r),
        _ => None,
    })?;
    let fields = decl
        .fields
        .iter()
        .map(|f| Some((f.name.to_string(), written(file, checked, &f.ty)?)))
        .collect::<Option<_>>()?;
    Some(Shape::Record(name.to_string(), fields))
}

fn written(
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    t: &TypeExpr<'_>,
) -> Option<Shape> {
    Some(match t {
        TypeExpr::Bits { width, .. } => Shape::Bits(*width),
        TypeExpr::Named { name: "Bool", .. } => Shape::Bool,
        TypeExpr::Named { name, .. } => match checked.type_aliases.get(*name) {
            Some(t) => shape(file, checked, t)?,
            None => record(file, checked, name)?,
        },
        TypeExpr::Tuple { elems, .. } => Shape::Tuple(
            elems
                .iter()
                .map(|t| written(file, checked, t))
                .collect::<Option<_>>()?,
        ),
        _ => return None,
    })
}

/// A model's blastable signature: one `(port name, width)` per input leaf, and the
/// total result width.  A `Bool` is one bit.  `None` if a type is not flat-able.
pub fn signature(
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    model: &str,
) -> Option<(Vec<(String, u32)>, u32)> {
    let m = checked.models.get(model)?;
    let mut params = Vec::new();
    for (name, t) in &m.params {
        shape(file, checked, t)?.leaves(name, &mut params);
    }
    Some((params, shape(file, checked, &m.target_type)?.width()))
}

/// Is the model's result a `Bool` (as opposed to a `Bits<1>`)?
pub fn result_is_bool(checked: &CheckedWarrantModule, model: &str) -> bool {
    matches!(
        checked.models.get(model).map(|m| &m.target_type),
        Some(Type::Bool)
    )
}

/// The ground evaluator's side of the differential: one object per document, one call
/// per assignment.  It owns nothing the circuit side shares.
pub struct EvalSide<'a> {
    ev: Evaluator<'a>,
    body: &'a coding_adventures_warrant_grammar::parser::Expression<'a>,
    names: Vec<&'a str>,
    params: Vec<Shape>,
    result: Shape,
}

impl<'a> EvalSide<'a> {
    /// The evaluator for `model` of `file`.
    pub fn new(
        file: &'a WarrantFile<'a>,
        checked: &CheckedWarrantModule,
        model: &str,
    ) -> EvalSide<'a> {
        let decl = file
            .declarations
            .iter()
            .find_map(|d| match d {
                Declaration::Model(m) if m.name == model && m.body.is_some() => Some(m),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no model {model}"));
        let info = &checked.models[model];
        EvalSide {
            ev: Evaluator::new_hardware(file, CodegenLimits::default()),
            body: decl.body.as_ref().expect("body"),
            names: decl.params.iter().map(|p| p.name).collect(),
            params: info
                .params
                .iter()
                .map(|(_, t)| shape(file, checked, t).expect("flat-able parameter"))
                .collect(),
            result: shape(file, checked, &info.target_type).expect("flat-able result"),
        }
    }

    /// The model's result on `args` (one integer per input leaf), as the flat integer
    /// of its leaves.
    pub fn call(&mut self, args: &[u32]) -> u32 {
        let mut env: HashMap<&'a str, EvalValue> = HashMap::with_capacity(self.names.len());
        let mut rest = args.iter();
        for (name, shape) in self.names.iter().zip(&self.params) {
            env.insert(name, shape.value(&mut rest));
        }
        self.ev.reset_work();
        match self.ev.eval(self.body, &env) {
            Ok(v) => self.result.flat(&v),
            Err(e) => panic!("the evaluator refused {args:?}: {e:?}"),
        }
    }
}
