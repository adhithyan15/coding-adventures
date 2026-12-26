//! A `For` binds `each:`, `as:` and `index:` at most once (#22424, UI29 §3.1).
//!
//! The analyzer used to accept `For ( each: slot: rows , as: row , as: row … )`.
//! No emitter gives a repeated binder a meaning, and the inliner paid for
//! each one: a walk of the loop body per renamed binder, then every binder
//! in every scope inside the loop. P binders over N body nodes cost
//! O(P × N): 73 s for one mount at P = N = 20,000.
//!
//! | CWE      | input                                              | test |
//! |----------|----------------------------------------------------|------|
//! | CWE-1050 | `as:` repeated, the same name or 4,000 names       | `a_repeated_as_*`, `four_thousand_*` |
//! | CWE-1050 | `index:` repeated                                  | `a_repeated_index_*` |
//! | CWE-436  | `each:` repeated: which collection is iterated?    | `a_repeated_each_*` |
//! | CWE-407  | 20,000 `as:` over 20,000 nested loops, with an interface | `a_refused_loop_*` |
//!
//! A repeat is reported once per prop, however many times it repeats, so the
//! error stays small. One `as:` with one `index:` is still the whole loop.

use std::time::{Duration, Instant};

use moslayout_compiler::{compile, CompileError, ErrorKind};

fn errors(source: &str) -> Vec<CompileError> {
    match compile(source, None) {
        Ok(_) => Vec::new(),
        Err(errors) => errors,
    }
}

/// The errors that say `prop` is repeated.
fn repeated(errors: &[CompileError], prop: &str) -> usize {
    errors
        .iter()
        .filter(|error| {
            error.kind == ErrorKind::InvalidPrimitiveUsage
                && error.message.contains(&format!("`{prop}` more than once"))
        })
        .count()
}

fn layout(props: &str) -> String {
    format!("layout Grid {{ For ( {props} ) {{ Text ( content: \"x\" ) }} }}")
}

#[test]
fn one_as_and_one_index_still_compile() {
    let source = layout("each: slot: rows , as: row , index: r");
    let errors = errors(&source);
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn a_repeated_as_is_refused() {
    for props in [
        "each: slot: rows , as: row , as: row",
        "each: slot: rows , as: row , as: col",
    ] {
        let errors = errors(&layout(props));
        assert_eq!(repeated(&errors, "as:"), 1, "{props}: {errors:?}");
    }
}

#[test]
fn a_repeated_index_is_refused() {
    let errors = errors(&layout("each: slot: rows , as: row , index: r , index: c"));
    assert_eq!(repeated(&errors, "index:"), 1, "{errors:?}");
}

#[test]
fn a_repeated_each_is_refused() {
    let errors = errors(&layout("each: slot: rows , each: slot: cols , as: row"));
    assert_eq!(repeated(&errors, "each:"), 1, "{errors:?}");
}

/// 4,000 `as:` props: one error, at once. The message names the count, so
/// it says what is wrong without listing the repeats.
#[test]
fn four_thousand_binders_are_one_small_error() {
    let binders: String = (0..4_000).map(|k| format!(" , as: r{k}")).collect();
    let started = Instant::now();
    let errors = errors(&layout(&format!("each: slot: rows{binders}")));
    let elapsed = started.elapsed();
    assert_eq!(repeated(&errors, "as:"), 1, "{errors:?}");
    let message = &errors
        .iter()
        .find(|error| error.message.contains("`as:` more than once"))
        .unwrap()
        .message;
    assert!(message.contains("4000 times"), "{message}");
    assert!(message.len() < 300, "{}", message.len());
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
}

/// The refusal must come at once, not after the other checks pay for the
/// repeats. One `For` binding 20,000 distinct names over 20,000 sibling
/// loops: the bare-name check (which runs when there is an interface)
/// bound every repeat and copied that 20,000-name scope at each inner
/// loop, 18 s before the error came back (#22424 review). Against the
/// same siblings under a loop with one `as:`.
#[test]
fn a_refused_loop_costs_no_more_than_a_legal_one() {
    let interface = mosmodel_compiler::compile("component Grid { slot rows : list<text> ; }")
        .expect("the interface compiles")
        .descriptor_json;
    let siblings = "For(each:slot:rows,as:q){Box}\n".repeat(20_000);
    let time = |binders: usize| {
        let props: String = (0..binders).map(|k| format!(",as:r{k}")).collect();
        let source =
            format!("layout Grid {{ Column {{ For(each:slot:rows{props}) {{\n{siblings}}} }} }}");
        let started = Instant::now();
        let result = compile(&source, Some(&interface));
        (started.elapsed(), result.err().unwrap_or_default())
    };
    let (legal, errors) = time(1);
    assert!(errors.is_empty(), "{errors:?}");
    let (refused, errors) = time(20_000);
    assert_eq!(repeated(&errors, "as:"), 1, "{errors:?}");
    let bound = legal * 2 + Duration::from_millis(1_500);
    assert!(
        refused <= bound,
        "20,000 binders took {refused:?}; one took {legal:?} (bound {bound:?})"
    );
}

/// A nested loop that binds the outer loop's name again shadows it only
/// for its own body: after it, the outer name is still bound, for the
/// bare-name check (`content: row`) and for `each:` (`each: row`). The scope
/// is changed in place, so this pins that a loop takes out only what it
/// added.
#[test]
fn a_rebinding_loop_leaves_the_outer_name_bound_after_it() {
    let interface = mosmodel_compiler::compile("component Grid { slot rows : list<text> ; }")
        .expect("the interface compiles")
        .descriptor_json;
    let source = "layout Grid { Column { For ( each: slot: rows , as: row , index: i ) {
        For ( each: slot: rows , as: row , index: i ) { Text ( content: row ) }
        Text ( content: row )
        Text ( content: i )
        For ( each: row , as: cell ) { Text ( content: cell ) }
    } } }";
    let result = compile(source, Some(&interface));
    assert!(result.is_ok(), "{:?}", result.err());
    // Outside the outer loop, `row` is unbound again.
    let after = "layout Grid { Column {
        For ( each: slot: rows , as: row ) { Text ( content: row ) }
        Text ( content: row )
    } }";
    let errors = compile(after, Some(&interface)).expect_err("`row` is out of scope");
    assert!(
        errors.iter().any(|error| error.kind == ErrorKind::UnboundName),
        "{errors:?}"
    );
}
