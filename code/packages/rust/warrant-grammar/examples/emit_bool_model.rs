//! A small forward backend for the Boolean subset in source-showcase/CONTRACT.md.
//!
//! The normal Warrant frontend owns syntax and typing. This example walks its
//! checked AST and spells the supported operators in each target's source
//! language. The generated function needs no Warrant evaluator at runtime.

use std::{env, error::Error, fs::File, io::Read, process::ExitCode};

use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::{
    checker::check_warrant,
    layout::{capture_layout, LayoutLimits},
    parser::{
        parse_document, BinaryOp, Declaration, Expression, Literal, ParserLimits, Profile,
        TypeExpr, UnaryOp, Version,
    },
    source::{SourceDocument, SourceLimits},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lane {
    Rust,
    Go,
    Python,
    TypeScript,
    C,
    Cpp,
}

impl Lane {
    fn parse(name: &str) -> Result<Self, &'static str> {
        match name {
            "rust" => Ok(Self::Rust),
            "go" => Ok(Self::Go),
            "python" => Ok(Self::Python),
            "typescript" => Ok(Self::TypeScript),
            "c" => Ok(Self::C),
            "cpp" => Ok(Self::Cpp),
            _ => Err("expected rust, go, python, typescript, c, or cpp"),
        }
    }

    fn name(self, name: &str, public: bool) -> String {
        match self {
            Self::Go | Self::TypeScript => {
                let mut result = String::new();
                for (index, word) in name.split('_').enumerate() {
                    if index > 0 || (public && self == Self::Go) {
                        result.push(word.as_bytes()[0].to_ascii_uppercase() as char);
                        result.push_str(&word[1..]);
                    } else {
                        result.push_str(word);
                    }
                }
                result
            }
            _ => name.to_owned(),
        }
    }

    fn function(self, name: &str, params: &[&str], expr: &str) -> String {
        let function = self.name(name, true);
        let parameters = params
            .iter()
            .map(|param| {
                let name = self.name(param, false);
                match self {
                    Self::Rust => format!("{name}: bool"),
                    Self::Go => name,
                    Self::Python => format!("{name}: bool"),
                    Self::TypeScript => format!("{name}: boolean"),
                    Self::C | Self::Cpp => format!("bool {name}"),
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        match self {
            Self::Rust => format!("pub fn {function}({parameters}) -> bool {{\n    {expr}\n}}\n"),
            Self::Go => format!("package warrantmodel\n\nfunc {function}({parameters} bool) bool {{\n\treturn {expr}\n}}\n"),
            Self::Python => format!("def {function}({parameters}) -> bool:\n    return {expr}\n"),
            Self::TypeScript => format!("export function {function}({parameters}): boolean {{\n  return {expr};\n}}\n"),
            Self::C => format!("#include <stdbool.h>\n\nbool {function}({parameters}) {{\n    return {expr};\n}}\n"),
            Self::Cpp => format!("bool {function}({parameters}) {{\n    return {expr};\n}}\n"),
        }
    }
}

fn portable_name(name: &str) -> bool {
    // Multiword alphabetic names map injectively to snake/camel case. C++
    // still has a few multiword keywords, so reject their spellings in every
    // lane to keep the admitted subset independent of the selected backend.
    name.contains('_')
        && name
            .split('_')
            .all(|word| !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_lowercase()))
        && !matches!(
            name,
            "and_eq"
                | "not_eq"
                | "or_eq"
                | "xor_eq"
                | "wchar_t"
                | "co_await"
                | "co_return"
                | "co_yield"
                | "const_cast"
                | "dynamic_cast"
                | "reinterpret_cast"
                | "static_cast"
                | "static_assert"
                | "thread_local"
                | "macro_rules"
        )
}

fn expression<'a>(
    expr: &Expression<'a>,
    params: &[&'a str],
    used: &mut [bool],
    lane: Lane,
    nested: bool,
) -> Result<String, &'static str> {
    match expr {
        Expression::Grouped { inner, .. } => expression(inner, params, used, lane, nested),
        Expression::Literal {
            lit: Literal::Bool(value),
            ..
        } => Ok(match (lane, value) {
            (Lane::Python, true) => "True",
            (Lane::Python, false) => "False",
            (_, true) => "true",
            (_, false) => "false",
        }
        .to_owned()),
        Expression::Reference {
            name,
            widths,
            args: None,
            ..
        } if widths.is_empty() => {
            if let [name] = name.segments.as_slice() {
                if let Some(index) = params.iter().position(|param| param == name) {
                    used[index] = true;
                    return Ok(lane.name(name, false));
                }
            }
            Err("only parameter references are supported")
        }
        Expression::Unary {
            op: UnaryOp::Not,
            operand,
            ..
        } => {
            let operator = if lane == Lane::Python { "not " } else { "!" };
            let result = format!(
                "{operator}{}",
                expression(operand, params, used, lane, true)?
            );
            Ok(if nested && lane == Lane::Python {
                format!("({result})")
            } else {
                result
            })
        }
        Expression::Binary {
            op, left, right, ..
        } => {
            let operator = match (lane, op) {
                (Lane::Python, BinaryOp::And) => "and",
                (Lane::Python, BinaryOp::Or) => "or",
                (_, BinaryOp::And) => "&&",
                (_, BinaryOp::Or) => "||",
                _ => return Err("only and/or binary operators are supported"),
            };
            let left = expression(left, params, used, lane, true)?;
            let right = expression(right, params, used, lane, true)?;
            let result = format!("{left} {operator} {right}");
            Ok(if nested {
                format!("({result})")
            } else {
                result
            })
        }
        _ => Err("expected a Boolean literal, parameter, or not/and/or expression"),
    }
}

fn emit(source: &[u8], lane: Lane) -> Result<String, Box<dyn Error>> {
    let doc = SourceDocument::admit(source, SourceLimits::default())?;
    let layout = capture_layout(&doc, LayoutLimits::default())?;
    // Binary chains are assembled iteratively by the parser. Bound the node
    // budget as well as parse nesting before the checker walks their AST.
    let limits = ParserLimits {
        max_nodes: 256,
        max_depth: 32,
        ..ParserLimits::default()
    };
    let file = parse_document(&layout, &doc, limits)?;
    check_warrant(&file)?;
    let [Declaration::Model(model)] = file.declarations.as_slice() else {
        return Err("expected exactly one model declaration".into());
    };
    if file.profile != Profile::Algorithm || file.version != Version::V1 {
        return Err("expected a Warrant v1 algorithm profile".into());
    }
    if !portable_name(model.name)
        || !(1..=8).contains(&model.params.len())
        || !matches!(model.target_type, TypeExpr::Named { name: "Bool", .. })
        || !model.params.iter().all(|param| {
            portable_name(param.name)
                && matches!(param.param_type, TypeExpr::Named { name: "Bool", .. })
                && param.refinement.is_none()
                && !param.inout
        })
    {
        return Err(
            "expected portable names and a Bool signature with one to eight parameters".into(),
        );
    }
    let params: Vec<_> = model.params.iter().map(|param| param.name).collect();
    let mut used = vec![false; params.len()];
    let body = model.body.as_ref().ok_or("expected a model body")?;
    let expr = expression(body, &params, &mut used, lane, false)?;
    if used.contains(&false) {
        return Err("every parameter must appear in the model body".into());
    }
    let comment = if lane == Lane::Python { "#" } else { "//" };
    let digest = sha256_hex(source);
    Ok(format!(
        "{comment} Generated by Warrant emit_bool_model from {}.{} (SHA-256: {digest}).\n{}",
        file.name,
        model.name,
        lane.function(model.name, &params, &expr)
    ))
}

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [path, target] = args.as_slice() else {
        return Err("usage: emit_bool_model <definition.warrant> <lane>".into());
    };
    let lane = Lane::parse(target.to_str().ok_or("expected a UTF-8 lane name")?)?;
    let mut source = Vec::new();
    let byte_limit = SourceLimits::default().max_source_bytes as u64;
    File::open(path)?
        .take(byte_limit + 1)
        .read_to_end(&mut source)?;
    print!("{}", emit(&source, lane)?);
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("emit_bool_model: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(body: &str) -> String {
        format!("warrant example v1 profile algorithm\n  model combine_votes(first_vote: Bool, second_vote: Bool) -> Bool = {body}\n")
    }

    #[test]
    fn the_model_drives_source_and_language_spelling() {
        let and = model("first_vote and not second_vote");
        let or = model("first_vote or second_vote");
        let go = emit(and.as_bytes(), Lane::Go).unwrap();
        let python = emit(and.as_bytes(), Lane::Python).unwrap();
        assert!(go.contains("func CombineVotes(firstVote, secondVote bool) bool"));
        assert!(go.contains("return firstVote && !secondVote"));
        assert!(python.contains("return first_vote and (not second_vote)"));
        assert!(emit(or.as_bytes(), Lane::Go)
            .unwrap()
            .contains("return firstVote || secondVote"));
    }

    #[test]
    fn refuses_deep_flat_binary_chains_before_checking() {
        // A flat chain `a and a and ... and b` is a left-leaning tree: each
        // `and` sits one level above the previous one, so 301 terms make a
        // tree about 300 levels deep. The parser measures that depth (W0001)
        // and refuses it against this tool's `max_depth: 32`, before the
        // checker or the emitter ever walks the tree.
        let body = format!(
            "first_vote{} and second_vote",
            " and first_vote".repeat(300)
        );
        let error = emit(model(&body).as_bytes(), Lane::Rust).unwrap_err();
        assert!(
            error.to_string().contains("recursion depth limit exceeded"),
            "{error}"
        );
    }

    #[test]
    fn refuses_wide_shallow_trees_by_node_quota_before_checking() {
        // The depth limit alone would let a *wide* tree through: a balanced
        // tree of 2^k leaves is only about 2k levels deep (one `and` plus one
        // pair of parentheses per level). With k = 9 that is 512 leaves and
        // roughly 1,500 nodes, but only ~18 levels -- under `max_depth: 32`
        // and far over `max_nodes: 256`. So this input reaches, and is
        // refused by, the node quota.
        fn balanced(levels: u32) -> String {
            if levels == 0 {
                "first_vote".to_string()
            } else {
                let half = balanced(levels - 1);
                format!("({half} and {half})")
            }
        }
        let error = emit(model(&balanced(9)).as_bytes(), Lane::Rust).unwrap_err();
        assert!(
            error.to_string().contains("ast node quota exceeded"),
            "{error}"
        );
    }

    #[test]
    fn refuses_type_errors_and_unsupported_constructs() {
        for body in [
            "first_vote and 1",
            "first_vote == second_vote",
            "first_vote",
        ] {
            assert!(emit(model(body).as_bytes(), Lane::Rust).is_err(), "{body}");
        }
        assert!(!portable_name("static_cast"));
        assert!(!portable_name("first__vote"));
    }
}
