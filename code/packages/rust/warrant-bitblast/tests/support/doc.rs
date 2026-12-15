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
    parse_hardware_document, Declaration, ParserLimits, WarrantFile,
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

/// A model's blastable signature: parameter names with widths, and the result width.
/// A `Bool` is one bit.  `None` if a type is outside `Bool`/`Bits`.
pub fn signature(checked: &CheckedWarrantModule, model: &str) -> Option<(Vec<(String, u32)>, u32)> {
    let m = checked.models.get(model)?;
    let width = |t: &Type| match t {
        Type::Bool => Some(1),
        Type::Bits(n) => Some(*n),
        _ => None,
    };
    let params = m
        .params
        .iter()
        .map(|(n, t)| Some((n.clone(), width(t)?)))
        .collect::<Option<Vec<_>>>()?;
    Some((params, width(&m.target_type)?))
}

/// Is the model's result a `Bool` (as opposed to a `Bits<1>`)?
pub fn result_is_bool(checked: &CheckedWarrantModule, model: &str) -> bool {
    matches!(checked.models.get(model).map(|m| &m.target_type), Some(Type::Bool))
}

/// The ground evaluator's side of the differential: one object per document, one call
/// per assignment.  It owns nothing the circuit side shares.
pub struct EvalSide<'a> {
    ev: Evaluator<'a>,
    body: &'a coding_adventures_warrant_grammar::parser::Expression<'a>,
    names: Vec<&'a str>,
    kinds: Vec<bool>, // true = Bool parameter
    widths: Vec<u32>,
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
            kinds: info.params.iter().map(|(_, t)| matches!(t, Type::Bool)).collect(),
            widths: info
                .params
                .iter()
                .map(|(_, t)| match t {
                    Type::Bits(n) => *n,
                    _ => 1,
                })
                .collect(),
        }
    }

    /// The model's result on `args` (one integer per parameter), as an integer.
    pub fn call(&mut self, args: &[u32]) -> u32 {
        let mut env: HashMap<&'a str, EvalValue> = HashMap::with_capacity(args.len());
        for (i, a) in args.iter().enumerate() {
            let v = if self.kinds[i] {
                EvalValue::Bool(*a != 0)
            } else {
                EvalValue::Bits { width: self.widths[i], value: *a }
            };
            env.insert(self.names[i], v);
        }
        self.ev.reset_work();
        match self.ev.eval(self.body, &env) {
            Ok(EvalValue::Bits { value, .. }) => value,
            Ok(EvalValue::Bool(b)) => u32::from(b),
            other => panic!("the evaluator returned {other:?} on {args:?}"),
        }
    }
}
