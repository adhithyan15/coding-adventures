#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # The text substitution writes is bounded (#22352, UI34 §5.1.1)
//!
//! The tree budget counts nodes. This file attacks what the nodes *carry*:
//! substitution copies a bound value into every reader, and pastes a bound
//! expression's text into every occurrence, so text can grow without the
//! tree growing at all.
//!
//! | CWE      | attack                                               | test |
//! |----------|------------------------------------------------------|------|
//! | CWE-400  | each link reads its slot 10× in one expression: ×10 per link | `an_exponential_*` |
//! | CWE-770  | one large string fanned out to many readers          | `a_large_value_*`  |
//! | CWE-674  | each link wraps the expression in more brackets      | `expression_nesting_*` |
//! | CWE-770  | a 309-digit number, charged 8 bytes, read 1,000 times | `a_long_number_*`, `a_number_is_*` |
//!
//! The charge is defined in UI34 §5.1.1: for each mount, the callee's own
//! layout (every node's tag, part name, prop names and prop values) plus
//! what binding adds to it. With one mount at the consumer's root and no
//! folding, the output tree *is* that substituted callee, so the charge can
//! be computed from the output alone: [`tree_bytes`]. That makes the exact
//! boundaries checkable without trusting the resolver's own arithmetic.
//!
//! Hostile cases run on a 1 MB thread: the point is that they are refused
//! before anything large is built.

use std::fs;
use std::path::Path;

use mosaic_package_resolver::{
    BudgetExceeded, BudgetLimit, LayoutPackageResolver, LayoutResolveError, ResolveBudget,
};
use moslayout_compiler::{LayoutDef, LayoutNode, LayoutPropValue};
use tempfile::TempDir;

const PKG: &str = "mosaic-pkg-bytes";
const ONE_MEGABYTE: usize = 1 << 20;

/// Write `PKG` with `components`: (name, `.mil`, `.mll`).
fn write_package(root: &Path, components: &[(String, String, String)]) {
    let pkg = root.join(PKG);
    fs::create_dir_all(pkg.join("src")).unwrap();
    let exports = components
        .iter()
        .map(|(name, _, _)| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    fs::write(
        pkg.join("mosaic-package.toml"),
        format!(
            "[package]\nname = \"{PKG}\"\nversion = \"0.1.0\"\ndescription = \"t\"\n\
             license = \"MIT\"\n\n[components]\nexports = [{exports}]\n\n\
             [dependencies]\n\n[kernel]\nversion = \"1\"\n"
        ),
    )
    .unwrap();
    for (name, mil, mll) in components {
        fs::write(pkg.join(format!("src/{name}.mil")), mil).unwrap();
        fs::write(pkg.join(format!("src/{name}.mll")), mll).unwrap();
    }
}

/// Resolve `consumer` against `components` under `budget`, on a 1 MB stack.
fn resolve(
    components: Vec<(String, String, String)>,
    consumer: String,
    budget: ResolveBudget,
) -> Result<LayoutDef, LayoutResolveError> {
    let tmp = TempDir::new().unwrap();
    write_package(tmp.path(), &components);
    let root = tmp.path().to_path_buf();
    std::thread::Builder::new()
        .stack_size(ONE_MEGABYTE)
        .spawn(move || {
            let ast = moslayout_compiler::parse_layout(&consumer).expect("consumer parses");
            let mut layout = moslayout_compiler::analyze(&ast).expect("consumer analyzes");
            LayoutPackageResolver::new(vec![root])
                .with_budget(budget)
                .resolve(&mut layout)
                .map(|()| layout)
        })
        .unwrap()
        .join()
        .expect("resolution must not panic")
}

fn with_bytes(max_bytes: usize) -> ResolveBudget {
    ResolveBudget {
        max_bytes,
        ..ResolveBudget::DEFAULT
    }
}

fn exceeded(result: Result<LayoutDef, LayoutResolveError>) -> BudgetExceeded {
    match result {
        Err(LayoutResolveError::BudgetExceeded(e)) => *e,
        other => panic!("expected BudgetExceeded, got {other:?}"),
    }
}

/// The text a value carries, as UI34 §5.1.1 counts it.
fn value_bytes(value: &LayoutPropValue) -> usize {
    match value {
        LayoutPropValue::String(s)
        | LayoutPropValue::Expr(s)
        | LayoutPropValue::Keyword(s)
        | LayoutPropValue::SlotRef(s)
        | LayoutPropValue::EmitRef(s) => s.len(),
        // The text emitters write for it (#22377): `Display`, in full decimal.
        LayoutPropValue::Number(number) => number.to_string().len(),
    }
}

/// The bytes of every node of `root`: tag, part name, prop names, values.
fn tree_bytes(root: &LayoutNode) -> usize {
    let mut total = 0;
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        total += node.tag.len() + node.part_name.as_ref().map_or(0, String::len);
        for prop in &node.props {
            total += prop.name.len() + value_bytes(&prop.value);
        }
        stack.extend(node.children.iter());
    }
    total
}

/// How deep a recursive-descent parser nests to read `expr`: open
/// brackets plus pending prefix `!`s, outside string literals. Written
/// separately from the resolver's measure, character by character: a `!`
/// (not `!=`) opens a level that closes when its operand does, a bracket
/// one that closes at its match.
fn nesting(expr: &str) -> usize {
    let chars: Vec<char> = expr.chars().collect();
    // Each open level: true for a bracket, false for a prefix `!`.
    let mut open: Vec<bool> = Vec::new();
    let mut deepest = 0;
    let close_prefixes = |open: &mut Vec<bool>| {
        while open.last() == Some(&false) {
            open.pop();
        }
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            close_prefixes(&mut open);
        } else if c == '(' || c == '[' {
            open.push(true);
            deepest = deepest.max(open.len());
        } else if c == ')' || c == ']' {
            while open.pop() == Some(false) {}
            close_prefixes(&mut open);
        } else if c == '!' && chars.get(i + 1) != Some(&'=') {
            open.push(false);
            deepest = deepest.max(open.len());
        } else if c.is_alphanumeric() {
            while i + 1 < chars.len()
                && (chars[i + 1].is_alphanumeric() || "-_".contains(chars[i + 1]))
            {
                i += 1;
            }
            // `slot` of `slot: x` is not an operand: `x` is.
            let word_end = i + 1;
            let rest: String = chars[word_end..].iter().collect();
            if !rest.trim_start().starts_with(':') {
                close_prefixes(&mut open);
            }
        }
        i += 1;
    }
    deepest
}

fn component(name: &str, mil: &str, mll: &str) -> (String, String, String) {
    (name.to_string(), mil.to_string(), mll.to_string())
}

fn consumer(call: &str) -> String {
    format!("layout Demo {{ pkg::{PKG}::{call} }}")
}

/// `C0 → … → C(links-1)`: each link passes `x` on as an expression reading
/// it `reads` times; the last shows it.
fn multiplying_chain(links: usize, reads: usize) -> Vec<(String, String, String)> {
    let mil = |i: usize| format!("component C{i} {{ slot x : text ; }}");
    let read = vec!["slot: x"; reads].join(" || ");
    (0..links)
        .map(|i| {
            let mll = if i + 1 < links {
                format!("layout C{i} {{ C{} ( x: ( {read} ) ) }}", i + 1)
            } else {
                format!("layout C{i} {{ Text ( content: slot: x ) }}")
            };
            (format!("C{i}"), mil(i), mll)
        })
        .collect()
}

// =====================================================================
// The definition, at its exact boundary
// =====================================================================

/// A `slot:` reader takes the bound value: the charge is the callee's own
/// text plus what the value adds over the name it replaces.
#[test]
fn a_bound_string_is_charged_exactly_at_the_boundary() {
    let components = || {
        vec![component(
            "Shout",
            "component Shout { slot x : text ; }",
            "layout Shout { Column [ body ] { Text ( content: slot: x ) Text ( content: slot: x ) } }",
        )]
    };
    let call = consumer("Shout ( x: \"abcdefghij\" )");
    let out = resolve(components(), call.clone(), ResolveBudget::DEFAULT).unwrap();
    let exact = tree_bytes(&out.root);
    // Column(6) + body(4) + 2 × (Text(4) + content(7) + "abcdefghij"(10)).
    assert_eq!(exact, 6 + 4 + 2 * (4 + 7 + 10));
    assert!(resolve(components(), call.clone(), with_bytes(exact)).is_ok());
    let error = exceeded(resolve(components(), call, with_bytes(exact - 1)));
    assert_eq!((error.limit, error.max), (BudgetLimit::Bytes, exact - 1));
    assert_eq!(error.mount_chain, [(PKG.to_string(), "Shout".to_string())]);
}

/// An expression takes the bound value's text at every occurrence.
#[test]
fn a_bound_expression_is_charged_exactly_at_the_boundary() {
    let components = || {
        vec![component(
            "Echo",
            "component Echo { slot x : text ; }",
            "layout Echo { Text ( content: ( slot: x || slot: x || slot: x ) ) }",
        )]
    };
    let call = consumer("Echo ( x: slot: abcdefghij )");
    let out = resolve(components(), call.clone(), ResolveBudget::DEFAULT).unwrap();
    let LayoutPropValue::Expr(text) = &out.root.props[0].value else {
        panic!("expected an expression, got {:?}", out.root.props[0].value);
    };
    assert_eq!(text.matches("abcdefghij").count(), 3, "{text}");
    let exact = tree_bytes(&out.root);
    assert!(resolve(components(), call.clone(), with_bytes(exact)).is_ok());
    let error = exceeded(resolve(components(), call, with_bytes(exact - 1)));
    assert_eq!((error.limit, error.max), (BudgetLimit::Bytes, exact - 1));
}

/// A callee is charged its own size before it is copied, even with nothing
/// bound: a mount pays for the whole callee.
#[test]
fn a_callee_is_charged_its_own_size_before_it_is_copied() {
    let leaves = "Text ( content: \"0123456789\" ) ".repeat(50);
    let components = || {
        vec![component(
            "Wide",
            "component Wide { }",
            &format!("layout Wide {{ Column {{ {leaves}}} }}"),
        )]
    };
    let out = resolve(components(), consumer("Wide"), ResolveBudget::DEFAULT).unwrap();
    let exact = tree_bytes(&out.root);
    assert_eq!(exact, 6 + 50 * (4 + 7 + 10));
    assert!(resolve(components(), consumer("Wide"), with_bytes(exact)).is_ok());
    let error = exceeded(resolve(
        components(),
        consumer("Wide"),
        with_bytes(exact - 1),
    ));
    assert_eq!(error.limit, BudgetLimit::Bytes);
}

/// Every mount is charged, so mounting a callee twice costs twice.
#[test]
fn every_mount_is_charged() {
    let components = || {
        vec![
            component(
                "Leaf",
                "component Leaf { }",
                "layout Leaf { Text ( content: \"0123456789\" ) }",
            ),
            component(
                "Pair",
                "component Pair { }",
                "layout Pair { Row { Leaf Leaf } }",
            ),
        ]
    };
    let out = resolve(components(), consumer("Pair"), ResolveBudget::DEFAULT).unwrap();
    // Row(3), and two Leaf call sites (4 each), each replaced by a Text(21).
    // The charge counts what each mount writes: Pair's Row and its two call
    // sites, each call site then qualified as `pkg::<PKG>::Leaf` (#22373),
    // then each Leaf: 3 + 4 + 4 + 2 × (7 + PKG) + 21 + 21.
    let exact = 3 + 4 + 4 + 2 * ("pkg::".len() + PKG.len() + "::".len()) + 21 + 21;
    assert_eq!(tree_bytes(&out.root), 3 + 21 + 21);
    assert!(resolve(components(), consumer("Pair"), with_bytes(exact)).is_ok());
    let error = exceeded(resolve(
        components(),
        consumer("Pair"),
        with_bytes(exact - 1),
    ));
    assert_eq!(error.limit, BudgetLimit::Bytes);
}

/// Resolve `call` against `components()`, and check that the charge is
/// exactly the output's own text: it resolves at that many bytes and is
/// refused at one fewer. True of one mount at the consumer's root whose
/// result nothing folds and whose callee is no larger than its output.
fn assert_exact_boundary(
    components: impl Fn() -> Vec<(String, String, String)>,
    call: &str,
) -> LayoutDef {
    let out = resolve(components(), consumer(call), ResolveBudget::DEFAULT).unwrap();
    let exact = tree_bytes(&out.root);
    if let Err(error) = resolve(components(), consumer(call), with_bytes(exact)) {
        panic!("{call}: {exact} bytes must fit: {error:?}");
    }
    let error = exceeded(resolve(components(), consumer(call), with_bytes(exact - 1)));
    assert_eq!(
        (error.limit, error.max),
        (BudgetLimit::Bytes, exact - 1),
        "{call}"
    );
    out
}

fn shout() -> Vec<(String, String, String)> {
    vec![component(
        "Shout",
        "component Shout { slot x : text ; }",
        "layout Shout { Column [ body ] { Text ( content: slot: x ) Text ( content: slot: x ) } }",
    )]
}

fn echo() -> Vec<(String, String, String)> {
    vec![component(
        "Echo",
        "component Echo { slot x : text ; }",
        "layout Echo { Text ( content: ( slot: x || slot: x || slot: x ) ) }",
    )]
}

/// Every kind of value, copied into a prop and pasted into an expression,
/// is charged what it really adds.
#[test]
fn every_kind_of_bound_value_is_charged_exactly() {
    // A number is charged the text it prints as (see below).
    let out = assert_exact_boundary(
        || {
            vec![component(
                "Count",
                "component Count { slot n : number ; }",
                "layout Count { Column { Text ( content: slot: n ) Text ( content: slot: n ) } }",
            )]
        },
        "Count ( n: 7 )",
    );
    assert_eq!(
        out.root.children[0].props[0].value,
        LayoutPropValue::Number(7.0)
    );
    // A string pasted into an expression is quoted and escaped there.
    let out = assert_exact_boundary(echo, r#"Echo ( x: "q\"q\\q" )"#);
    let LayoutPropValue::Expr(text) = &out.root.props[0].value else {
        panic!("expected an expression");
    };
    assert_eq!(text.matches(r#""q\"q\\q""#).count(), 3, "{text}");
    // An expression pasted into one is bracketed there.
    let out = assert_exact_boundary(echo, "Echo ( x: ( slot: p || slot: q ) )");
    let LayoutPropValue::Expr(text) = &out.root.props[0].value else {
        panic!("expected an expression");
    };
    assert_eq!(text.matches("slot : p || slot : q").count(), 3, "{text}");
    // A `one-of` value becomes a keyword in an enum position: here three
    // bytes in place of a one-byte slot name. (The bindings below all grow
    // the callee, so its output, not its own size, sets the boundary.)
    let out = assert_exact_boundary(
        || {
            vec![component(
                "Grid",
                "component Grid { slot d : one-of ltr rtl ; }",
                "layout Grid { HostTable ( dir: slot: d ) { HostTableBody { \
                 Row { Box ( table-cell-role: data ) { Text ( content: \"x\" ) } } } } }",
            )]
        },
        "Grid ( d: rtl )",
    );
    assert_eq!(
        out.root.props[0].value,
        LayoutPropValue::Keyword("rtl".into())
    );
    // An emit the caller does not bind is dropped, and so is its charge
    // (the label outgrows what is dropped).
    let out = assert_exact_boundary(
        || {
            vec![component(
                "Go",
                "component Go { slot label : text ; emit onPress ; }",
                "layout Go { HostButton ( label: slot: label , onPress: emit: onPress ) }",
            )]
        },
        r#"Go ( label: "a label longer than the emit dropped" )"#,
    );
    assert_eq!(out.root.props.len(), 1, "{:?}", out.root.props);
}

fn count() -> Vec<(String, String, String)> {
    vec![component(
        "Count",
        "component Count { slot n : number ; }",
        "layout Count { Column { Text ( content: slot: n ) Text ( content: slot: n ) } }",
    )]
}

/// A number is charged the text emitters print for it, not the 8 bytes it
/// is stored in (#22377, CWE-770). Emitters print an `f64` with `Display`,
/// in full decimal: `1e308` is 309 digits and the smallest subnormal 326
/// characters, so counting 8 let the output pass `max_bytes` about 40×.
#[test]
fn a_number_is_charged_the_text_it_prints() {
    for (literal, printed) in [
        (format!("1{}", "0".repeat(308)), 309),
        (format!("0.{}5", "0".repeat(323)), 326),
        ("7".to_string(), 1),
    ] {
        let out = assert_exact_boundary(count, &format!("Count ( n: {literal} )"));
        let value = &out.root.children[0].props[0].value;
        assert_eq!(value_bytes(value), printed, "{literal}: {value:?}");
        // Column(6) + 2 × (Text(4) + content(7) + the number).
        assert_eq!(tree_bytes(&out.root), 6 + 2 * (4 + 7 + printed));
    }
}

/// Many readers of one long number: refused under a budget that the old
/// 8-byte count fit with room to spare.
#[test]
fn a_long_number_fanned_out_is_refused() {
    let readers = "Text ( content: slot: n ) ".repeat(1_000);
    let components = || {
        vec![component(
            "Count",
            "component Count { slot n : number ; }",
            &format!("layout Count {{ Column {{ {readers}}} }}"),
        )]
    };
    let call = format!("Count ( n: 1{} )", "0".repeat(308));
    // The old count: 6 + 1,000 × (4 + 7 + 8) = 19,006 bytes.
    let budget = with_bytes(6 + 1_000 * (4 + 7 + 8) + 1_000);
    let error = exceeded(resolve(components(), consumer(&call), budget));
    assert_eq!(error.limit, BudgetLimit::Bytes);
    let out = resolve(components(), consumer(&call), ResolveBudget::DEFAULT).unwrap();
    assert_eq!(tree_bytes(&out.root), 6 + 1_000 * (4 + 7 + 309));
}

/// Folding never writes more than was charged. A constant expression folds
/// to a value printed in fewer bytes than its text: here a number that
/// rounds up a digit (`99999999999999999` prints as `100000000000000000`),
/// which the expression's brackets alone more than pay for.
#[test]
fn a_folded_value_is_within_its_charge() {
    let components = |expr: &str| {
        let mll = format!("layout Fold {{ Text ( content: {expr} ) }}");
        move || vec![component("Fold", "component Fold { }", &mll)]
    };
    let rounded = LayoutPropValue::Number(1e17);
    for (expr, folded) in [
        ("( true && 99999999999999999 )", rounded.clone()),
        ("( false || 99999999999999999 )", rounded),
        (
            "( 99999999999999999 == 99999999999999999 )",
            LayoutPropValue::Keyword("true".into()),
        ),
        ("( true && \"ab\" )", LayoutPropValue::String("ab".into())),
    ] {
        let charged = 4 + 7 + expr.len();
        let make = components(expr);
        let out = resolve(make(), consumer("Fold"), with_bytes(charged)).unwrap();
        assert_eq!(out.root.props[0].value, folded, "{expr}");
        assert!(tree_bytes(&out.root) < charged, "{expr}: {:?}", out.root);
        let error = exceeded(resolve(make(), consumer("Fold"), with_bytes(charged - 1)));
        assert_eq!(error.limit, BudgetLimit::Bytes, "{expr}");
    }
}

/// The caller's part name replaces the callee's root part. A longer one is
/// charged, even when nothing is bound, so no binding check would see it.
#[test]
fn the_callers_part_name_is_charged() {
    let plain = || {
        vec![component(
            "Plain",
            "component Plain { }",
            "layout Plain { Column [ p ] { Text ( content: \"t\" ) } }",
        )]
    };
    let out = assert_exact_boundary(plain, "Plain [ a-much-longer-part-name ]");
    assert_eq!(
        out.root.part_name.as_deref(),
        Some("a-much-longer-part-name")
    );
}

/// A callee is charged its own size before it is copied, so a callee whose
/// long root part the caller replaces with a short one is charged at its
/// own size, which is larger than its output.
#[test]
fn a_callee_is_charged_before_the_caller_renames_its_root() {
    let long = || {
        vec![component(
            "Long",
            "component Long { }",
            "layout Long { Column [ a-very-long-root-part-name ] { Text ( content: \"t\" ) } }",
        )]
    };
    // Column, the part, Text, content, "t".
    let callee = 6 + "a-very-long-root-part-name".len() + 4 + 7 + 1;
    let out = resolve(long(), consumer("Long [ p ]"), with_bytes(callee)).unwrap();
    assert!(tree_bytes(&out.root) < callee);
    let error = exceeded(resolve(
        long(),
        consumer("Long [ p ]"),
        with_bytes(callee - 1),
    ));
    assert_eq!(error.limit, BudgetLimit::Bytes);
}

/// The limit is for the whole resolution: what each mount writes is charged
/// against what earlier mounts left, binding included.
#[test]
fn mounts_share_one_byte_budget() {
    let call = r#"Shout ( x: "abcdefghij" )"#;
    let pair = format!("layout Demo {{ Row {{ pkg::{PKG}::{call} pkg::{PKG}::{call} }} }}");
    // Each Shout writes Column(6) + body(4) + 2 × (Text(4) + content(7) + 10),
    // and the second renames its part `body` to `body-m2` (#22373).
    let exact = 2 * 52 + "-m2".len();
    assert!(resolve(shout(), pair.clone(), with_bytes(exact)).is_ok());
    let error = exceeded(resolve(shout(), pair, with_bytes(exact - 1)));
    assert_eq!(error.limit, BudgetLimit::Bytes);
}

/// Brackets inside a string literal are text, not nesting: a bound string
/// full of them resolves under a tight depth limit.
#[test]
fn brackets_in_a_string_are_not_nesting() {
    let tight = ResolveBudget {
        max_depth: 3,
        ..ResolveBudget::DEFAULT
    };
    let call = consumer(&format!(r#"Echo ( x: "{}" )"#, "([".repeat(20)));
    let out = resolve(echo(), call, tight).unwrap();
    let LayoutPropValue::Expr(text) = &out.root.props[0].value else {
        panic!("expected an expression");
    };
    assert_eq!(nesting(text), 1, "{text}");
}

// =====================================================================
// The review's shapes
// =====================================================================

/// Six links each reading `x` ten times built 15 MB (seven: 152 MB and
/// 2.9 GB of memory) in a tree of seven nodes. Refused at the default.
#[test]
fn an_exponential_expression_chain_is_refused_before_it_is_built() {
    let error = exceeded(resolve(
        multiplying_chain(7, 10),
        consumer("C0 ( x: slot: v )"),
        ResolveBudget::DEFAULT,
    ));
    assert_eq!(error.limit, BudgetLimit::Bytes);
    assert_eq!(error.max, ResolveBudget::DEFAULT.max_bytes);
    // Refused at a link, not after the whole chain was built.
    assert!(error.mount_chain.len() <= 7, "{:?}", error.mount_chain);
}

/// The same chain, short enough to fit, resolves: the limit is not a ban
/// on reading a slot more than once.
#[test]
fn a_short_multiplying_chain_still_resolves() {
    let out = resolve(
        multiplying_chain(3, 10),
        consumer("C0 ( x: slot: v )"),
        ResolveBudget::DEFAULT,
    )
    .unwrap();
    let LayoutPropValue::Expr(text) = &out.root.props[0].value else {
        panic!("expected an expression");
    };
    // Link 1 pastes "a" 10 times; link 2 pastes that 10 times.
    assert_eq!(text.matches('v').count(), 100, "{text}");
}

/// One 100 KB string read by 100 leaves: 10 MB from a 100 KB input.
#[test]
fn a_large_value_fanned_out_to_many_readers_is_refused() {
    let readers = "Text ( content: slot: x ) ".repeat(100);
    let components = vec![component(
        "Fan",
        "component Fan { slot x : text ; }",
        &format!("layout Fan {{ Column {{ {readers}}} }}"),
    )];
    let call = consumer(&format!("Fan ( x: \"{}\" )", "v".repeat(100_000)));
    let error = exceeded(resolve(components, call, ResolveBudget::DEFAULT));
    assert_eq!(error.limit, BudgetLimit::Bytes);
}

// =====================================================================
// Expression nesting
// =====================================================================

/// `links` components, each passing `x` on as `( <prefix> slot: x )`:
/// substitution pastes `x` in brackets, so each link nests it one bracket
/// and one level per prefix `!` deeper.
fn nesting_chain(links: usize, prefix: &str) -> Vec<(String, String, String)> {
    (0..links)
        .map(|i| {
            let mll = if i + 1 < links {
                format!("layout C{i} {{ C{} ( x: ( {prefix} slot: x ) ) }}", i + 1)
            } else {
                format!("layout C{i} {{ Text ( content: ( {prefix} slot: x ) ) }}")
            };
            (
                format!("C{i}"),
                format!("component C{i} {{ slot x : bool ; }}"),
                mll,
            )
        })
        .collect()
}

/// Substitution wraps each bound expression in brackets, so a chain nests
/// one level deeper per link, and each link may add prefix operators too;
/// the XAML backend's recursive lowering overflows 1 MB between 800 and
/// 1,600 brackets. A built expression is held to `max_depth`, at its exact
/// boundary, counting brackets and prefix operators alike.
#[test]
fn expression_nesting_built_by_substitution_is_held_to_the_depth_limit() {
    for prefix in ["", "!", "! ! ! !"] {
        let links = 12;
        let at = |max_depth| ResolveBudget {
            max_depth,
            ..ResolveBudget::DEFAULT
        };
        let call = || consumer("C0 ( x: slot: v )");
        let out = resolve(nesting_chain(links, prefix), call(), at(1_000)).unwrap();
        let LayoutPropValue::Expr(text) = &out.root.props[0].value else {
            panic!("expected an expression");
        };
        let built = nesting(text);
        let per_link = 1 + prefix.matches('!').count();
        assert!(built >= links * per_link, "{prefix:?}: {built}: {text}");
        assert!(resolve(nesting_chain(links, prefix), call(), at(built)).is_ok());
        let error = exceeded(resolve(nesting_chain(links, prefix), call(), at(built - 1)));
        assert_eq!(
            (error.limit, error.max),
            (BudgetLimit::Depth, built - 1),
            "{prefix:?}"
        );
    }
}

/// An expression a file writes itself is never refused for its own
/// nesting: the parser bounds that. Only nesting substitution adds counts.
#[test]
fn authored_expression_nesting_is_not_refused() {
    let deep = format!("{}slot: x{}", "( ".repeat(6), " )".repeat(6));
    let components = vec![component(
        "Deep",
        "component Deep { slot x : bool ; }",
        &format!("layout Deep {{ Text ( content: {deep} ) }}"),
    )];
    let tight = ResolveBudget {
        max_depth: 3,
        ..ResolveBudget::DEFAULT
    };
    let out = resolve(components, consumer("Deep ( x: slot: v )"), tight).unwrap();
    let LayoutPropValue::Expr(text) = &out.root.props[0].value else {
        panic!("expected an expression");
    };
    assert_eq!(nesting(text), 6, "{text}");
}
