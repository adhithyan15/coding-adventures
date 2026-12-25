#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # Choosing a fresh loop name (#22375, UI34 § "Hygiene")
//!
//! A callee `For` whose binding would capture a consumer name is renamed to
//! `<name>-in<n>`, with the smallest `n` whose camelCase spelling is not
//! taken. Searching from `n = 1` on every rename stepped past every
//! `<name>-in<k>` already taken: K loops binding `row-in1 … row-inK` and B
//! capturing loops binding `row` cost O(B × (K + B)) per mount, 148 s for
//! one mount at K = B = 12,000.
//!
//! | CWE     | attack                                                   | test |
//! |---------|----------------------------------------------------------|------|
//! | CWE-407 | 4,000 loops binding `row-inK`, 4,000 capturing `row`     | `renaming_b_loops_*` |
//! | CWE-407 | the same, the 4,000 binders spelled 4,000 different ways | `spellings_of_one_name_*` |
//! | CWE-407 | one loop binding `row` 4,000 times (refused, #22424)      | `a_loop_binding_*` |
//!
//! Each timing is against the same layout with a consumer value that
//! captures nothing, so it is about the renames alone. The equivalence
//! tests pin the names the smallest-`n` rule chose before #22375.

use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use mosaic_package_resolver::{LayoutPackageResolver, LayoutResolveError, ResolveBudget};
use moslayout_compiler::{LayoutDef, LayoutNode, LayoutPropValue};
use tempfile::TempDir;

const PKG: &str = "mosaic-pkg-loops";
const ONE_MEGABYTE: usize = 1 << 20;

/// Held by each test for its whole run, so no test runs beside a
/// measurement.
static TIMING: Mutex<()> = Mutex::new(());

fn write_card(root: &Path, mll: &str) {
    let pkg = root.join(PKG);
    fs::create_dir_all(pkg.join("src")).unwrap();
    fs::write(
        pkg.join("mosaic-package.toml"),
        format!(
            "[package]\nname = \"{PKG}\"\nversion = \"0.1.0\"\ndescription = \"t\"\n\
             license = \"MIT\"\n\n[components]\nexports = [\"Card\"]\n\n\
             [dependencies]\n\n[kernel]\nversion = \"1\"\n"
        ),
    )
    .unwrap();
    fs::write(
        pkg.join("src/Card.mil"),
        "component Card { slot title : text ; slot rows : list<text> ; }",
    )
    .unwrap();
    fs::write(pkg.join("src/Card.mll"), mll).unwrap();
}

/// Resolve `pkg::…::Card ( title: <title> , rows: slot: items )` against a
/// Card whose layout is a `Column` of `loops`.
fn resolve(loops: &str, title: &str) -> Result<LayoutDef, LayoutResolveError> {
    let tmp = TempDir::new().unwrap();
    write_card(
        tmp.path(),
        &format!("layout Card {{ Column {{\n{loops}}} }}"),
    );
    let root = tmp.path().to_path_buf();
    let consumer =
        format!("layout Demo {{ pkg::{PKG}::Card ( title: {title} , rows: slot: items ) }}");
    std::thread::Builder::new()
        .stack_size(ONE_MEGABYTE)
        .spawn(move || {
            let ast = moslayout_compiler::parse_layout(&consumer).expect("consumer parses");
            let mut layout = moslayout_compiler::analyze(&ast).expect("consumer analyzes");
            LayoutPackageResolver::new(vec![root])
                .with_budget(ResolveBudget::DEFAULT)
                .resolve(&mut layout)
                .map(|()| layout)
        })
        .unwrap()
        .join()
        .expect("resolution must not panic")
}

/// A loop binding `binder` that takes the name and captures nothing.
fn taken(binder: &str) -> String {
    format!("For ( each: slot: rows , as: {binder} ) {{ Box }}\n")
}

/// A loop binding `binder` whose body reads `title`: it captures whatever
/// consumer name `title` is bound to, when that is `binder` in camelCase.
fn capturing(binder: &str) -> String {
    format!("For ( each: slot: rows , as: {binder} ) {{ Text ( content: title ) }}\n")
}

/// Every `For`'s `as:` and `index:` bindings, in document order.
fn binders(layout: &LayoutDef) -> Vec<String> {
    fn walk(node: &LayoutNode, out: &mut Vec<String>) {
        if node.tag == "For" {
            for prop in &node.props {
                if let ("as" | "index", LayoutPropValue::Keyword(name)) =
                    (prop.name.as_str(), &prop.value)
                {
                    out.push(name.clone());
                }
            }
        }
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(&layout.root, &mut out);
    out
}

/// What renaming binders one at a time produced for the repeated binder.
const PINNED_REPEATED: [&str; 2] = ["row-in1", "row-in2"];
const PINNED_REPEATED_USE: &str = r#"Expr("( row-in1 == \"a\" )")"#;
/// ... and for the nested rebinding: the inner `i` keeps its name.
const PINNED_NESTED: [&str; 3] = ["row-in1", "i-in1", "i"];
const PINNED_NESTED_USE: &str = r#"Expr("( row-in1 == i )")"#;

/// Resolve `loops` with `title` capturing (`captured`) and with a string
/// that captures nothing, and require the first to cost at most 2× plus
/// 1.5 s the second. Both parse and bind the same layout; only the renames
/// separate them.
fn assert_renames_are_cheap(name: &str, loops: &str, captured: &str) {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let started = Instant::now();
    resolve(loops, "\"x\"").expect("resolves without a capture");
    let plain = started.elapsed();
    let started = Instant::now();
    let out = resolve(loops, captured).expect("resolves with every capture renamed");
    let renamed = started.elapsed();
    assert!(
        !binders(&out)
            .iter()
            .any(|binder| binder.as_str() == captured || to_camel(binder) == captured),
        "{name}: a capturing binder survived"
    );
    let bound = plain * 2 + Duration::from_millis(1_500);
    assert!(
        renamed <= bound,
        "{name}: renaming took {renamed:?}; the same layout without a capture took \
         {plain:?} (bound {bound:?})"
    );
}

/// kebab-case to camelCase, as the resolver compares names.
fn to_camel(name: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for c in name.chars() {
        if c == '-' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Choosing `n` does not rescan the names already taken
// ---------------------------------------------------------------------------

/// K = 4,000 loops binding `row-in1 … row-in4000`, then B = 4,000 loops
/// binding `row` that capture the consumer's `row`. Each rename stepped
/// past all 4,000 taken names and every earlier rename: 16 million steps.
#[test]
fn renaming_b_loops_past_k_taken_names_is_linear() {
    let mut loops: String = (1..=4_000).map(|k| taken(&format!("row-in{k}"))).collect();
    loops.extend((0..4_000).map(|_| capturing("row")));
    assert_renames_are_cheap("row", &loops, "row");
}

/// The 4,000 capturing loops bind 4,000 different spellings of one
/// camelCase name: `a-b-c-…-m` with each of its 12 hyphens kept or turned
/// into a capital. They all compare equal, so they must share one counter;
/// a counter per spelling would scan the 4,000 taken names for each.
#[test]
fn spellings_of_one_name_share_one_counter() {
    let letters: Vec<char> = ('a'..='m').collect();
    let spelling = |mask: usize| {
        let mut name = letters[0].to_string();
        for (index, letter) in letters[1..].iter().enumerate() {
            if mask & (1 << index) == 0 {
                name.push('-');
                name.push(*letter);
            } else {
                name.extend(letter.to_uppercase());
            }
        }
        name
    };
    let kebab = spelling(0);
    let camel = spelling((1 << 12) - 1);
    assert_eq!(to_camel(&kebab), camel);
    let mut loops: String = (1..=4_000)
        .map(|k| taken(&format!("{kebab}-in{k}")))
        .collect();
    loops.extend((0..4_000).map(|mask| capturing(&spelling(mask))));
    assert_renames_are_cheap("spellings", &loops, &camel);
}

// ---------------------------------------------------------------------------
// The names chosen are the ones the smallest-`n` rule chose
// ---------------------------------------------------------------------------

/// Taken names with a gap (`row-in1`, `row-in3`): the three renames fill
/// the gap first, then go past the taken names, in document order.
#[test]
fn renames_take_the_smallest_free_n_in_order() {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let loops = [
        taken("row-in1"),
        capturing("row"),
        taken("row-in3"),
        capturing("row"),
        capturing("row"),
    ]
    .concat();
    let out = resolve(&loops, "row").expect("resolves");
    assert_eq!(
        binders(&out),
        ["row-in1", "row-in2", "row-in3", "row-in4", "row-in5"]
    );
}

/// Two spellings of one name share the taken names: `rowA` cannot take
/// `rowA-in2`, because `row-a-in2` is spelled the same in camelCase.
#[test]
fn spellings_of_one_name_never_collide() {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let loops = [
        taken("row-a-in1"),
        capturing("row-a"),
        capturing("rowA"),
        capturing("row-a"),
    ]
    .concat();
    let out = resolve(&loops, "rowA").expect("resolves");
    assert_eq!(
        binders(&out),
        ["row-a-in1", "row-a-in2", "rowA-in3", "row-a-in4"]
    );
}

/// Each name keeps its own counter: renaming `row` past `row-in2` does not
/// move `col`'s, which starts at 1. The consumer value brings in both.
#[test]
fn each_name_counts_from_its_own_smallest_free_n() {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let loops = [
        taken("row-in1"),
        taken("row-in2"),
        capturing("row"),
        capturing("col"),
        capturing("row"),
        capturing("col"),
    ]
    .concat();
    let out = resolve(&loops, "( row == col )").expect("resolves");
    assert_eq!(
        binders(&out),
        ["row-in1", "row-in2", "row-in3", "col-in1", "row-in4", "col-in2"]
    );
}

// ---------------------------------------------------------------------------
// One walk of a loop's body, however many of its binders are renamed
// ---------------------------------------------------------------------------

/// One `For` that binds `row` 4,000 times over a body of 4,000 nodes.
/// Each renamed binder walked the whole body, and once renamed, the 4,000
/// names sat in every scope inside the loop: O(P × N), 73 s for one mount
/// at P = N = 20,000 (#22375 review). The analyzer now refuses a repeated
/// `as:` (#22424), so the mount fails at once with one small error.
#[test]
fn a_loop_binding_one_name_many_times_is_refused_at_once() {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let binders = ", as: row".repeat(4_000);
    let body = "Box\n".repeat(4_000);
    let loops =
        format!("For ( each: slot: rows {binders} ) {{ Text ( content: title )\n{body}}}\n");
    let started = Instant::now();
    let error = resolve(&loops, "row").expect_err("a repeated `as:` is refused");
    let elapsed = started.elapsed();
    let LayoutResolveError::NestedCompileError { detail, .. } = &error else {
        panic!("{error:?}")
    };
    assert!(
        detail.contains("`as:` more than once (4000 times)"),
        "{detail}"
    );
    assert!(format!("{error}").len() < 4_096);
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
}

/// One name bound as both `as:` and `index:` (the one repeat a loop may
/// still hold): each binder takes a fresh name of its own, and the body's
/// uses take the first one, as renaming the binders one by one did.
#[test]
fn a_repeated_binder_s_uses_take_the_first_fresh_name() {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let loops = r#"For ( each: slot: rows , as: row , index: row ) {
  Text ( content: title ) HostButton [ use ] ( label: "u" , selected: ( row == "a" ) ) }
"#;
    let out = resolve(loops, "row").expect("resolves");
    assert_eq!(
        (binders(&out), used(&out)),
        (
            PINNED_REPEATED.map(String::from).to_vec(),
            PINNED_REPEATED_USE.to_string()
        )
    );
}

/// Two binders of one loop are renamed in one walk. A nested loop that
/// binds one of them again ends that rename for its own body only; the
/// other name is still renamed there, in its body and in its `each:`, and
/// both are renamed again after it.
#[test]
fn a_nested_rebinding_shadows_only_its_own_name() {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let loops = r#"For ( each: slot: rows , as: row , index: i ) {
  Text ( content: title )
  For ( each: ( row ) , as: i ) { HostButton [ use ] ( label: "u" , selected: ( row == i ) ) }
  HostButton [ after ] ( label: "v" , selected: ( i == row ) ) }
"#;
    let out = resolve(loops, "( row == i )").expect("resolves");
    assert!(
        format!("{:?}", out.root).contains(r#"Expr("( row-in1 )")"#),
        "the nested loop's `each:` reads the renamed `row`"
    );
    assert!(
        format!("{:?}", out.root).contains(r#"Expr("( i-in1 == row-in1 )")"#),
        "a sibling after the nested loop sees both names renamed again"
    );
    assert_eq!(
        (binders(&out), used(&out)),
        (
            PINNED_NESTED.map(String::from).to_vec(),
            PINNED_NESTED_USE.to_string()
        )
    );
}

/// The `selected` of the part named `use`.
fn used(layout: &LayoutDef) -> String {
    fn walk(node: &LayoutNode) -> Option<String> {
        if node.part_name.as_deref() == Some("use") {
            let selected = node.props.iter().find(|prop| prop.name == "selected");
            return Some(format!("{:?}", selected.expect("selected").value));
        }
        node.children.iter().find_map(walk)
    }
    walk(&layout.root).expect("a part named `use`")
}

/// A body of 50,000 nodes under 60 nested loops, each binding `as:` and
/// `index:` (the most a loop may bind, #22424), against the same body
/// under one loop. Every node used to copy the 120-name scope, in each of
/// the walks that keep one; now only a loop copies it.
#[test]
fn a_deep_loop_nest_does_not_copy_its_scope_at_every_node() {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let nest = |depth: usize| {
        let open: String = (0..depth)
            .map(|level| format!("For ( each: slot: rows , as: r{level} , index: i{level} ) {{\n"))
            .collect();
        let body = "Box\n".repeat(50_000);
        format!("{open}{body}{}", "}\n".repeat(depth))
    };
    let time = |depth: usize| {
        let loops = nest(depth);
        let started = Instant::now();
        resolve(&loops, "\"x\"").expect("resolves");
        started.elapsed()
    };
    let shallow = time(1);
    let deep = time(60);
    let bound = shallow * 2 + Duration::from_millis(1_500);
    assert!(
        deep <= bound,
        "60 nested loops took {deep:?}; one took {shallow:?} (bound {bound:?})"
    );
}

/// 59 nested loops around 30,000 sibling loops, each reading the outermost
/// binder, against one loop around the same siblings. Copying the scope
/// at every loop, and walking each loop's body once per enclosing loop,
/// cost O(depth² × loops): 13 s for one mount at 61 levels (#22375
/// re-review). One set per walk, changed in place, makes each visit O(1)
/// in the scope. (59, not 61: at 64 levels a debug build's parse of the
/// callee overflows this test's 1 MB stack, on the old code as on the new;
/// #22433.)
#[test]
fn sibling_loops_under_a_deep_nest_do_not_copy_the_scope() {
    let _alone = TIMING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let nest = |depth: usize| {
        let open: String = (0..depth)
            .map(|level| format!("For(each:slot:rows,as:r{level},index:i{level}){{\n"))
            .collect();
        let siblings = "For(each:r0,as:q){Box}\n".repeat(30_000);
        format!("{open}{siblings}{}", "}\n".repeat(depth))
    };
    let time = |depth: usize| {
        let loops = nest(depth);
        let started = Instant::now();
        resolve(&loops, "\"x\"").expect("resolves");
        started.elapsed()
    };
    let shallow = time(1);
    let deep = time(59);
    let bound = shallow * 2 + Duration::from_millis(1_500);
    assert!(
        deep <= bound,
        "59 nested loops took {deep:?}; one took {shallow:?} (bound {bound:?})"
    );
}
