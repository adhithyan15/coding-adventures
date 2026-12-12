//! PIF-007a preparation oracle. This is deliberately a partial, independent
//! grammar-to-core translation; it is not a reader differential or trust gate.
use coding_adventures_pif_grammar::parse;
use lean_kernel::{
    env::{Declaration, Environment, ReducibilityHints},
    expr::ExprStore,
    level::Level,
    name::Name,
};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Term {
    Sort0,
    Ref(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Axiom,
    Def { value: Term, hint: Hint },
    Theorem { value: Term },
    Opaque { value: Term },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hint {
    Abbrev,
    Opaque,
    Regular(u32),
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Call {
    name: String,
    level_params: Vec<String>,
    ty: Term,
    kind: Kind,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Tables {
    names: Vec<String>,
    levels: Vec<LevelIr>,
    expressions: Vec<Term>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum LevelIr {
    Zero,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Plan {
    profile: String,
    tables: Tables,
    calls: Vec<Call>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum OracleError {
    Parse(String),
    UnsupportedByOracle(&'static str),
    Rule(&'static str),
}
type Result<T> = std::result::Result<T, OracleError>;

fn tokens(n: &GrammarASTNode) -> Vec<String> {
    let mut out = Vec::new();
    for c in &n.children {
        match c {
            ASTNodeOrToken::Token(t) => out.push(t.value.trim().to_owned()),
            ASTNodeOrToken::Node(k) => out.extend(tokens(k)),
        }
    }
    out
}
fn nodes<'a>(n: &'a GrammarASTNode, rule: &str, out: &mut Vec<&'a GrammarASTNode>) {
    if n.rule_name == rule {
        out.push(n);
    }
    for c in &n.children {
        if let ASTNodeOrToken::Node(k) = c {
            nodes(k, rule, out);
        }
    }
}
fn integer(s: &str) -> Result<usize> {
    s.parse()
        .map_err(|_| OracleError::Rule("number out of range"))
}
fn number32(s: &str) -> Result<u32> {
    u32::try_from(integer(s)?).map_err(|_| OracleError::Rule("number out of range"))
}
fn quoted(s: &str) -> Result<String> {
    let body = s
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .ok_or(OracleError::Rule("bad string"))?;
    let mut out = String::new();
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('"') => out.push('"'),
            Some('\\') => out.push('\\'),
            Some('u') if chars.next() == Some('{') => {
                let mut hex = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(h) => hex.push(h),
                        None => return Err(OracleError::Rule("bad escape")),
                    }
                }
                if hex.is_empty()
                    || hex.len() > 6
                    || (hex.len() > 1 && hex.starts_with('0'))
                    || !hex
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    return Err(OracleError::Rule("noncanonical escape"));
                }
                let cp =
                    u32::from_str_radix(&hex, 16).map_err(|_| OracleError::Rule("bad escape"))?;
                if cp == 0 || (0x21..=0x7e).contains(&cp) {
                    return Err(OracleError::Rule("noncanonical escape"));
                }
                out.push(char::from_u32(cp).ok_or(OracleError::Rule("bad scalar"))?);
            }
            _ => return Err(OracleError::Rule("bad escape")),
        }
    }
    Ok(out)
}
fn simple_name(s: &str, ascii: bool) -> bool {
    !s.is_empty()
        && !s.contains('.')
        && !s.chars().any(forbidden_name_char)
        && (!ascii || {
            let mut cs = s.chars();
            cs.next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && cs.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '\'')
        })
}
fn ascii_name(s: &str) -> bool {
    s.split('.').all(|part| simple_name(part, true))
}
fn expr_at(exprs: &[Term], id: usize) -> Result<Term> {
    if id == 0 {
        return Err(OracleError::Rule("expression index zero is reserved"));
    }
    exprs
        .get(id - 1)
        .cloned()
        .ok_or(OracleError::Rule("expression forward reference"))
}
fn forbidden_name_char(c: char) -> bool {
    let n = c as u32;
    c.is_control()
        || (0x200b..=0x200f).contains(&n)
        || (0x202a..=0x202e).contains(&n)
        || (0x2060..=0x2064).contains(&n)
        || (0x2066..=0x206f).contains(&n)
        || n == 0xfeff
        || (0xe000..=0xf8ff).contains(&n)
        || (0xf0000..=0xffffd).contains(&n)
        || (0x100000..=0x10fffd).contains(&n)
}

/// Translate only the explicitly supported core subset from the grammar AST.
fn translate(src: &str, class: Class, registered_axiom: bool) -> Result<Plan> {
    let tree = parse(src).map_err(OracleError::Parse)?;
    let mut header = Vec::new();
    nodes(&tree, "header", &mut header);
    let hs: Vec<String> = tokens(header.first().ok_or(OracleError::Rule("missing header"))?)
        .into_iter()
        .filter(|t| t != "\\n")
        .collect();
    if hs.len() < 7 || hs[0] != "pif" || hs[1] != "1" || hs[2] != "logic" || hs[3] != "1" {
        return Err(OracleError::Rule("header version"));
    }
    let _producer = quoted(&hs[6])?;
    if hs.iter().any(|x| x == "import") {
        return Err(OracleError::UnsupportedByOracle(
            "imports are outside this preparation subset",
        ));
    }
    let profile = hs.get(5).cloned().ok_or(OracleError::Rule("profile"))?;
    let features_at = hs
        .iter()
        .position(|x| x == "features")
        .ok_or(OracleError::Rule("features"))?;
    if features_at + 1 != hs.len() {
        return Err(OracleError::UnsupportedByOracle("nonempty features"));
    }
    let ascii = matches!(class, Class::Reviewed | Class::Claim);
    let mut names = vec![String::new()]; // VER32 predefines anonymous name index 0.
    let mut exprs = Vec::<Term>::new();
    let mut calls = Vec::new();
    let mut records = Vec::new();
    nodes(&tree, "record", &mut records);
    for record in &records {
        let payload = record
            .children
            .iter()
            .find_map(|child| match child {
                ASTNodeOrToken::Node(n)
                    if ["name_rec", "level_rec", "expr_rec", "decl"]
                        .contains(&n.rule_name.as_str()) =>
                {
                    Some(n)
                }
                _ => None,
            })
            .ok_or(OracleError::Rule("record AST shape"))?;
        let v = tokens(payload);
        if payload.rule_name == "name_rec" {
            if v[0] == "nnum" {
                return Err(OracleError::UnsupportedByOracle("numeric name components"));
            }
            let i = integer(&v[1])?;
            if i != names.len() {
                return Err(OracleError::Rule("name index not dense"));
            }
            let parent = integer(&v[2])?;
            let prefix = names
                .get(parent)
                .cloned()
                .ok_or(OracleError::Rule("name parent is not prior"))?;
            let component = quoted(&v[3])?;
            if !simple_name(&component, false) {
                return Err(OracleError::Rule("bad name component"));
            }
            names.push(if prefix.is_empty() {
                component
            } else {
                format!("{prefix}.{component}")
            });
            continue;
        }
        if payload.rule_name == "level_rec" {
            return Err(OracleError::UnsupportedByOracle("universe level records"));
        }
        if payload.rule_name == "expr_rec" {
            let i = integer(&v[1])?;
            if i != exprs.len() + 1 {
                return Err(OracleError::Rule("expression index not dense"));
            }
            let term = match v[0].as_str() {
                "esort" if v[2] == "0" => Term::Sort0,
                "econst" if v[3] == "[" && v[4] == "]" => {
                    let ix = integer(&v[2])?;
                    let n = names
                        .get(ix)
                        .ok_or(OracleError::Rule("constant name is not prior"))?;
                    Term::Ref(n.clone())
                }
                "evar" | "esort" | "econst" | "eapp" | "elam" | "epi" | "elet" => {
                    return Err(OracleError::UnsupportedByOracle(
                        "expression form beyond Sort0 and zero-universe constants",
                    ));
                }
                _ => {
                    return Err(OracleError::UnsupportedByOracle(
                        "literal or projection expression",
                    ))
                }
            };
            exprs.push(term);
            continue;
        }
        if payload.rule_name != "decl" {
            return Err(OracleError::Rule("unsupported AST node"));
        }
        if v.is_empty() {
            continue;
        }
        if v[0] == "inductive" {
            return Err(OracleError::UnsupportedByOracle("inductives"));
        }
        if v[0] == "prim" || v[0] == "quot" {
            return Err(OracleError::UnsupportedByOracle(
                "primitive or quotient declaration",
            ));
        }
        if v[0] == "goal" {
            if class == Class::ProofSide {
                return Err(OracleError::Rule("goal forbidden in ProofSide"));
            }
            return Err(OracleError::UnsupportedByOracle(
                "goal validation is outside this preparation subset",
            ));
        }
        let idx = integer(&v[1])?;
        let name = names
            .get(idx)
            .ok_or(OracleError::Rule("declaration name"))?
            .clone();
        if name.is_empty() {
            return Err(OracleError::Rule("anonymous declaration name"));
        }
        if ascii && !ascii_name(&name) {
            return Err(OracleError::Rule("name not ASCII"));
        }
        if v.get(2).map(String::as_str) != Some("[") || v.get(3).map(String::as_str) != Some("]") {
            return Err(OracleError::UnsupportedByOracle(
                "universe-polymorphic declarations",
            ));
        }
        let (ty, kind) = match v[0].as_str() {
            "axiom" => {
                if class == Class::ProofSide {
                    return Err(OracleError::Rule("axiom forbidden in ProofSide"));
                }
                if class == Class::Claim && !claim_axiom_name(&name) {
                    return Err(OracleError::Rule("axiom name not allowed"));
                }
                if class == Class::Claim && !registered_axiom {
                    return Err(OracleError::Rule("axiom not registered"));
                }
                let ti = integer(&v[4])?;
                (expr_at(&exprs, ti)?, Kind::Axiom)
            }
            "def" | "theorem" | "opaque" => {
                let ti = integer(&v[4])?;
                let vi = integer(&v[5])?;
                let ty = expr_at(&exprs, ti)?;
                let value = expr_at(&exprs, vi)?;
                let kind = match v[0].as_str() {
                    "def" => {
                        let h = if v[6] == "@abbrev" {
                            Hint::Abbrev
                        } else if v[6] == "@opaque" {
                            Hint::Opaque
                        } else {
                            Hint::Regular(number32(&v[7])?)
                        };
                        Kind::Def { value, hint: h }
                    }
                    "theorem" => Kind::Theorem { value },
                    _ => Kind::Opaque { value },
                };
                (ty, kind)
            }
            _ => {
                return Err(OracleError::UnsupportedByOracle(
                    "declaration outside core subset",
                ))
            }
        };
        calls.push(Call {
            name,
            level_params: Vec::new(),
            ty,
            kind,
        });
    }
    let mut trailer = Vec::new();
    nodes(&tree, "trailer", &mut trailer);
    let trailer_tokens = tokens(
        trailer
            .first()
            .ok_or(OracleError::Rule("missing trailer"))?,
    );
    if integer(&trailer_tokens[1])? != records.len() {
        return Err(OracleError::Rule("record count mismatch"));
    }
    Ok(Plan {
        profile,
        tables: Tables {
            names,
            levels: vec![LevelIr::Zero],
            expressions: exprs,
        },
        calls,
    })
}

fn claim_axiom_name(name: &str) -> bool {
    let parts: Vec<&str> = name.split('.').collect();
    (parts.len() >= 3 && parts[0] == "Warrant" && parts[1] == "Assume")
        || (parts.len() >= 3 && parts[0] == "Src")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Library,
    Reviewed,
    ProofSide,
    Claim,
}
fn to_expr(t: &Term, store: &mut ExprStore) -> lean_kernel::expr::Expr {
    match t {
        Term::Sort0 => store.sort(&Level::zero()),
        Term::Ref(n) => store.constant(&Name::from_dotted(n), &[]),
    }
}
fn replay(plan: &Plan) -> std::result::Result<Environment, (usize, String)> {
    let mut env = Environment::new();
    for (i, c) in plan.calls.iter().enumerate() {
        let n = Name::from_dotted(&c.name);
        let level_params = c
            .level_params
            .iter()
            .map(|p| Name::from_dotted(p))
            .collect();
        let ty = to_expr(&c.ty, &mut env.store);
        let d = match &c.kind {
            Kind::Axiom => Declaration::axiom(n, level_params, ty),
            Kind::Def { value, hint } => {
                let v = to_expr(value, &mut env.store);
                let h = match hint {
                    Hint::Abbrev => ReducibilityHints::Abbrev,
                    Hint::Opaque => ReducibilityHints::Opaque,
                    Hint::Regular(k) => ReducibilityHints::Regular(*k),
                };
                Declaration::definition(n, level_params, ty, v, h)
            }
            Kind::Theorem { value } => {
                Declaration::theorem(n, level_params, ty, to_expr(value, &mut env.store))
            }
            Kind::Opaque { value } => {
                Declaration::opaque(n, level_params, ty, to_expr(value, &mut env.store))
            }
        };
        if let Err(e) = env.add_declaration(d) {
            return Err((i, e.to_string()));
        }
    }
    Ok(env)
}

const H: &str = "pif 1\nlogic 1\nprofile native \"prep\"\nfeatures\n";
#[test]
fn hand_written_ordered_core_ir_golden_and_public_replay() {
    let src = format!("{H}nstr 1 0 \"P\"\nnstr 2 0 \"p\"\nnstr 3 0 \"proof\"\nnstr 4 0 \"Alias\"\nnstr 5 0 \"Alias2\"\nnstr 6 0 \"Hidden\"\nesort 1 0\neconst 2 1 []\neconst 3 2 []\neconst 4 3 []\naxiom 1 [] 1\naxiom 2 [] 2\ntheorem 3 [] 2 3\ndef 4 [] 2 3 @regular 7\ndef 5 [] 2 4 @opaque\nopaque 6 [] 2 3\nend 16\n");
    let got = translate(&src, Class::Library, false).unwrap();
    let want = Plan {
        profile: "native".into(),
        tables: Tables {
            names: vec![
                String::new(),
                "P".into(),
                "p".into(),
                "proof".into(),
                "Alias".into(),
                "Alias2".into(),
                "Hidden".into(),
            ],
            levels: vec![LevelIr::Zero],
            expressions: vec![
                Term::Sort0,
                Term::Ref("P".into()),
                Term::Ref("p".into()),
                Term::Ref("proof".into()),
            ],
        },
        calls: vec![
            Call {
                name: "P".into(),
                level_params: vec![],
                ty: Term::Sort0,
                kind: Kind::Axiom,
            },
            Call {
                name: "p".into(),
                level_params: vec![],
                ty: Term::Ref("P".into()),
                kind: Kind::Axiom,
            },
            Call {
                name: "proof".into(),
                level_params: vec![],
                ty: Term::Ref("P".into()),
                kind: Kind::Theorem {
                    value: Term::Ref("p".into()),
                },
            },
            Call {
                name: "Alias".into(),
                level_params: vec![],
                ty: Term::Ref("P".into()),
                kind: Kind::Def {
                    value: Term::Ref("p".into()),
                    hint: Hint::Regular(7),
                },
            },
            Call {
                name: "Alias2".into(),
                level_params: vec![],
                ty: Term::Ref("P".into()),
                kind: Kind::Def {
                    value: Term::Ref("proof".into()),
                    hint: Hint::Opaque,
                },
            },
            Call {
                name: "Hidden".into(),
                level_params: vec![],
                ty: Term::Ref("P".into()),
                kind: Kind::Opaque {
                    value: Term::Ref("p".into()),
                },
            },
        ],
    };
    assert_eq!(got, want);
    assert_eq!(replay(&got).unwrap().len(), 6);
}
#[test]
fn all_classes_have_explicit_name_rules() {
    let unicode = format!("{H}nstr 1 0 \"\\u{{3bb}}\"\nend 1\n");
    assert!(translate(&unicode, Class::Library, false).is_ok());
    assert!(translate(&unicode, Class::ProofSide, false).is_ok());
    assert!(translate(&unicode, Class::Reviewed, false).is_ok());
    assert!(translate(&unicode, Class::Claim, false).is_ok());
    let unicode_decl =
        format!("{H}nstr 1 0 \"\\u{{3bb}}\"\nesort 1 0\ndef 1 [] 1 1 @abbrev\nend 3\n");
    assert!(translate(&unicode_decl, Class::Library, false).is_ok());
    assert!(translate(&unicode_decl, Class::ProofSide, false).is_ok());
    assert_eq!(
        translate(&unicode_decl, Class::Reviewed, false),
        Err(OracleError::Rule("name not ASCII"))
    );
    assert_eq!(
        translate(&unicode_decl, Class::Claim, false),
        Err(OracleError::Rule("name not ASCII"))
    );
    let unicode_parent = format!(
        "{H}nstr 1 0 \"\\u{{3bb}}\"\nnstr 2 1 \"ascii\"\nesort 1 0\ndef 2 [] 1 1 @abbrev\nend 4\n"
    );
    assert_eq!(
        translate(&unicode_parent, Class::Reviewed, false),
        Err(OracleError::Rule("name not ASCII"))
    );
    let ascii = format!("{H}nstr 1 0 \"P\"\nesort 1 0\naxiom 1 [] 1\nend 3\n");
    assert!(translate(&ascii, Class::Library, false).is_ok());
    assert!(translate(&ascii, Class::Reviewed, false).is_ok());
    assert_eq!(
        translate(&ascii, Class::Claim, false),
        Err(OracleError::Rule("axiom name not allowed"))
    );
    assert_eq!(
        translate(&ascii, Class::Claim, true),
        Err(OracleError::Rule("axiom name not allowed"))
    );
    assert_eq!(
        translate(&ascii, Class::ProofSide, true),
        Err(OracleError::Rule("axiom forbidden in ProofSide"))
    );
    let assume = format!("{H}nstr 1 0 \"Warrant\"\nnstr 2 1 \"Assume\"\nnstr 3 2 \"g\"\nesort 1 0\naxiom 3 [] 1\nend 5\n");
    assert_eq!(
        translate(&assume, Class::Claim, false),
        Err(OracleError::Rule("axiom not registered"))
    );
    assert!(translate(&assume, Class::Claim, true).is_ok());
    let source_axiom = format!("{H}nstr 1 0 \"Src\"\nnstr 2 1 \"native\"\nnstr 3 2 \"A\"\nesort 1 0\naxiom 3 [] 1\nend 5\n");
    assert!(translate(&source_axiom, Class::Claim, true).is_ok());
    let source_rocq = format!(
        "{H}nstr 1 0 \"Src\"\nnstr 2 1 \"rocq\"\nnstr 3 2 \"A\"\nesort 1 0\naxiom 3 [] 1\nend 5\n"
    );
    let header_rocq = H.replace("profile native", "profile rocq");
    let source_rocq_header_rocq = source_rocq.replacen(H, &header_rocq, 1);
    assert!(translate(&source_rocq, Class::Claim, true).is_ok());
    assert!(translate(&source_rocq_header_rocq, Class::Claim, true).is_ok());
    assert_eq!(
        translate(&source_rocq, Class::Claim, false),
        Err(OracleError::Rule("axiom not registered"))
    );
    assert_eq!(
        translate(&source_rocq_header_rocq, Class::Claim, false),
        Err(OracleError::Rule("axiom not registered"))
    );
    let malformed_src =
        format!("{H}nstr 1 0 \"Src\"\nnstr 2 1 \"A\"\nesort 1 0\naxiom 2 [] 1\nend 4\n");
    assert_eq!(
        translate(&malformed_src, Class::Claim, true),
        Err(OracleError::Rule("axiom name not allowed"))
    );
}
#[test]
fn unsupported_is_a_coverage_gap_and_bad_typed_plan_is_replayed() {
    let unsupported = "pif 1\nlogic 1\nprofile native \"prep\"\nfeatures lits\nend 0\n";
    assert!(matches!(
        translate(unsupported, Class::Library, false),
        Err(OracleError::UnsupportedByOracle(_))
    ));
    let universe = format!("{H}lparam 1 1\nend 1\n");
    assert!(matches!(
        translate(&universe, Class::Library, false),
        Err(OracleError::UnsupportedByOracle(_))
    ));
    let goal = format!(
        "{H}nstr 1 0 \"thm\"\nesort 1 0\ngoal \"c1\" 1 sha256:{}\nend 3\n",
        "0".repeat(64)
    );
    assert!(matches!(
        translate(&goal, Class::Claim, false),
        Err(OracleError::UnsupportedByOracle(_))
    ));
    assert_eq!(
        translate(&goal, Class::ProofSide, false),
        Err(OracleError::Rule("goal forbidden in ProofSide"))
    );
    let inductive = format!("{H}nstr 1 0 \"Bool\"\nesort 1 0\neconst 2 1 []\ninductive [] 0 1\nitype 1 2 1\nictor 2 2\nend 6\n");
    assert!(matches!(
        translate(&inductive, Class::Library, false),
        Err(OracleError::UnsupportedByOracle("inductives"))
    ));
    let zero_ref = format!("{H}nstr 1 0 \"P\"\nesort 1 0\naxiom 1 [] 0\nend 3\n");
    assert_eq!(
        translate(&zero_ref, Class::Library, false),
        Err(OracleError::Rule("expression index zero is reserved"))
    );
    let parent_self = format!("{H}nstr 1 1 \"child\"\nend 1\n");
    assert_eq!(
        translate(&parent_self, Class::Library, false),
        Err(OracleError::Rule("name parent is not prior"))
    );
    let parent_prior = format!("{H}nstr 1 0 \"P\"\nnstr 2 1 \"child\"\nend 2\n");
    assert_eq!(
        translate(&parent_prior, Class::Library, false)
            .unwrap()
            .tables
            .names,
        vec![String::new(), "P".into(), "P.child".into()]
    );
    let forward_const = format!("{H}econst 1 1 []\nnstr 1 0 \"P\"\nend 2\n");
    assert_eq!(
        translate(&forward_const, Class::Library, false),
        Err(OracleError::Rule("constant name is not prior"))
    );
    let forward_expr = format!("{H}nstr 1 0 \"P\"\naxiom 1 [] 1\nesort 1 0\nend 3\n");
    assert_eq!(
        translate(&forward_expr, Class::Library, false),
        Err(OracleError::Rule("expression forward reference"))
    );
    for bad_string in ["\\u{41}", "\\u{22}", "\\u{5c}"] {
        let bad = format!("{H}nstr 1 0 \"{bad_string}\"\nend 1\n");
        assert_eq!(
            translate(&bad, Class::Library, false),
            Err(OracleError::Rule("noncanonical escape"))
        );
    }
    for lexically_invalid in ["\\u{003bb}", "\\u{3BB}"] {
        let bad = format!("{H}nstr 1 0 \"{lexically_invalid}\"\nend 1\n");
        assert!(matches!(
            translate(&bad, Class::Library, false),
            Err(OracleError::Parse(_))
        ));
    }
    let bad_producer = "pif 1\nlogic 1\nprofile native \"\\u{41}\"\nfeatures\nend 0\n";
    assert_eq!(
        translate(bad_producer, Class::Library, false),
        Err(OracleError::Rule("noncanonical escape"))
    );
    let ill_typed = format!("{H}nstr 1 0 \"P\"\nnstr 2 0 \"p\"\nnstr 3 0 \"bad\"\nesort 1 0\neconst 2 1 []\naxiom 1 [] 1\naxiom 2 [] 2\ntheorem 3 [] 2 1\nend 8\n");
    let plan = translate(&ill_typed, Class::Library, false).unwrap();
    let (index, reason) = match replay(&plan) {
        Err(failure) => failure,
        Ok(_) => panic!("expected kernel refusal after two valid axioms"),
    };
    assert_eq!(
        index, 2,
        "two calls must be accepted before the failed theorem"
    );
    assert!(
        reason.contains("TypeMismatch"),
        "unexpected kernel refusal: {reason}"
    );
}
