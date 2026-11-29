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
                let cp =
                    u32::from_str_radix(&hex, 16).map_err(|_| OracleError::Rule("bad escape"))?;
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
    let mut trailer = Vec::new();
    nodes(&tree, "trailer", &mut trailer);
    let trailer_tokens = tokens(
        trailer
            .first()
            .ok_or(OracleError::Rule("missing trailer"))?,
    );
    let mut record_nodes = Vec::new();
    nodes(&tree, "record", &mut record_nodes);
    if integer(&trailer_tokens[1])? != record_nodes.len() {
        return Err(OracleError::Rule("record count mismatch"));
    }
    let ascii = matches!(class, Class::Reviewed | Class::Claim);
    let mut name_nodes = Vec::new();
    nodes(&tree, "name_rec", &mut name_nodes);
    let mut names = vec![String::new()]; // VER32 predefines anonymous name index 0.
    for n in name_nodes {
        let v = tokens(n);
        if v[0] == "nnum" {
            return Err(OracleError::UnsupportedByOracle("numeric name components"));
        }
        let i = integer(&v[1])?;
        if i != names.len() {
            return Err(OracleError::Rule("name index not dense"));
        }
        let parent = integer(&v[2])?;
        let p = if parent == 0 {
            String::new()
        } else {
            names
                .get(parent - 1)
                .cloned()
                .ok_or(OracleError::Rule("name forward reference"))?
        };
        let component = if v[0] == "nstr" {
            quoted(&v[3])?
        } else {
            v[3].clone()
        };
        if v[0] == "nstr" && !simple_name(&component, ascii) {
            return Err(OracleError::Rule(if ascii {
                "name not ASCII"
            } else {
                "bad name component"
            }));
        }
        names.push(if p.is_empty() {
            component
        } else {
            format!("{p}.{component}")
        });
    }
    let mut level_nodes = Vec::new();
    nodes(&tree, "level_rec", &mut level_nodes);
    if !level_nodes.is_empty() {
        return Err(OracleError::UnsupportedByOracle("universe level records"));
    }
    let mut exprs = vec![Term::Sort0];
    let mut expr_nodes = Vec::new();
    nodes(&tree, "expr_rec", &mut expr_nodes);
    for n in expr_nodes {
        let v = tokens(n);
        let i = integer(&v[1])?;
        if i != exprs.len() {
            return Err(OracleError::Rule("expression index not dense"));
        }
        let term = match v[0].as_str() {
            "esort" if v[2] == "0" => Term::Sort0,
            "econst" if v[3] == "[" && v[4] == "]" => {
                let ix = integer(&v[2])?;
                Term::Ref(
                    names
                        .get(ix)
                        .ok_or(OracleError::Rule("name reference"))?
                        .clone(),
                )
            }
            "evar" | "esort" | "econst" | "eapp" | "elam" | "epi" | "elet" => {
                return Err(OracleError::UnsupportedByOracle(
                    "expression form beyond Sort0 and zero-universe constants",
                ))
            }
            _ => {
                return Err(OracleError::UnsupportedByOracle(
                    "literal or projection expression",
                ))
            }
        };
        exprs.push(term);
    }
    let mut calls = Vec::new();
    let mut decls = Vec::new();
    nodes(&tree, "decl", &mut decls);
    for d in decls {
        let v = tokens(d);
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
        if !simple_name(name.rsplit('.').next().unwrap_or(""), ascii) {
            return Err(OracleError::Rule("bad declaration name"));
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
                if class == Class::Claim && !registered_axiom {
                    return Err(OracleError::Rule("axiom not registered"));
                }
                let ti = integer(&v[4])?;
                (
                    exprs
                        .get(ti)
                        .cloned()
                        .ok_or(OracleError::Rule("type expression"))?,
                    Kind::Axiom,
                )
            }
            "def" | "theorem" | "opaque" => {
                let ti = integer(&v[4])?;
                let vi = integer(&v[5])?;
                let ty = exprs
                    .get(ti)
                    .cloned()
                    .ok_or(OracleError::Rule("type expression"))?;
                let value = exprs
                    .get(vi)
                    .cloned()
                    .ok_or(OracleError::Rule("value expression"))?;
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
        calls.push(Call { name, ty, kind });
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
        let ty = to_expr(&c.ty, &mut env.store);
        let d = match &c.kind {
            Kind::Axiom => Declaration::axiom(n, vec![], ty),
            Kind::Def { value, hint } => {
                let v = to_expr(value, &mut env.store);
                let h = match hint {
                    Hint::Abbrev => ReducibilityHints::Abbrev,
                    Hint::Opaque => ReducibilityHints::Opaque,
                    Hint::Regular(k) => ReducibilityHints::Regular(*k),
                };
                Declaration::definition(n, vec![], ty, v, h)
            }
            Kind::Theorem { value } => {
                Declaration::theorem(n, vec![], ty, to_expr(value, &mut env.store))
            }
            Kind::Opaque { value } => {
                Declaration::opaque(n, vec![], ty, to_expr(value, &mut env.store))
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
    let src=format!("{H}nstr 1 0 \"P\"\nnstr 2 0 \"p\"\nnstr 3 0 \"proof\"\nnstr 4 0 \"Alias\"\nesort 1 0\neconst 2 1 []\neconst 3 2 []\naxiom 1 [] 1\naxiom 2 [] 2\ntheorem 3 [] 2 3\ndef 4 [] 2 3 @abbrev\nend 11\n");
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
            ],
            levels: vec![LevelIr::Zero],
            expressions: vec![
                Term::Sort0,
                Term::Sort0,
                Term::Ref("P".into()),
                Term::Ref("p".into()),
            ],
        },
        calls: vec![
            Call {
                name: "P".into(),
                ty: Term::Sort0,
                kind: Kind::Axiom,
            },
            Call {
                name: "p".into(),
                ty: Term::Ref("P".into()),
                kind: Kind::Axiom,
            },
            Call {
                name: "proof".into(),
                ty: Term::Ref("P".into()),
                kind: Kind::Theorem {
                    value: Term::Ref("p".into()),
                },
            },
            Call {
                name: "Alias".into(),
                ty: Term::Ref("P".into()),
                kind: Kind::Def {
                    value: Term::Ref("p".into()),
                    hint: Hint::Abbrev,
                },
            },
        ],
    };
    assert_eq!(got, want);
    assert_eq!(replay(&got).unwrap().len(), 4);
}
#[test]
fn all_classes_have_explicit_name_rules() {
    let unicode = format!("{H}nstr 1 0 \"\\u{{3bb}}\"\nend 1\n");
    assert!(translate(&unicode, Class::Library, false).is_ok());
    assert!(translate(&unicode, Class::ProofSide, false).is_ok());
    assert_eq!(
        translate(&unicode, Class::Reviewed, false),
        Err(OracleError::Rule("name not ASCII"))
    );
    assert_eq!(
        translate(&unicode, Class::Claim, false),
        Err(OracleError::Rule("name not ASCII"))
    );
    let ascii = format!("{H}nstr 1 0 \"P\"\nesort 1 0\naxiom 1 [] 1\nend 3\n");
    assert!(translate(&ascii, Class::Library, false).is_ok());
    assert!(translate(&ascii, Class::Reviewed, false).is_ok());
    assert_eq!(
        translate(&ascii, Class::Claim, false),
        Err(OracleError::Rule("axiom not registered"))
    );
    assert!(translate(&ascii, Class::Claim, true).is_ok());
    assert_eq!(
        translate(&ascii, Class::ProofSide, true),
        Err(OracleError::Rule("axiom forbidden in ProofSide"))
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
    let bad = format!("{H}nstr 1 0 \"x\"\nesort 1 0\neconst 2 1 []\ntheorem 1 [] 1 2\nend 4\n");
    let plan = translate(&bad, Class::Library, false).unwrap();
    assert!(replay(&plan).is_err());
}
