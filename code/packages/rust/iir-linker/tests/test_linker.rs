//! Integration tests for `iir-linker`.
//!
//! These tests exercise the full `link` / `link_strict` / `verify_imports`
//! APIs from the outside, using `interpreter_ir` types exactly as a language
//! frontend or tool would.
//!
//! The tests are organised into sections:
//!
//! - Basic linking (happy path)
//! - Error cases (Unresolved, TypeMismatch, DuplicateExport)
//! - One owner per name (ConflictingExport, DuplicateModuleName,
//!   UnresolvedEntryPoint — issue #18429)
//! - Name collision renaming
//! - Call instruction rewriting
//! - `link_strict` behaviour
//! - `verify_imports` pre-flight
//! - Edge cases (empty modules, no entry point, etc.)

use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use interpreter_ir::module_exports::{IIRExport, IIRImport};
use iir_linker::{link, link_strict, verify_imports, LinkError};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn make_fn(name: &str, params: Vec<(&str, &str)>, ret: &str) -> IIRFunction {
    IIRFunction::new(
        name,
        params.into_iter().map(|(n, t)| (n.into(), t.into())).collect(),
        ret,
        vec![IIRInstr::new("ret_void", None, vec![], "void")],
    )
}

fn make_fn_calling(name: &str, callee: &str) -> IIRFunction {
    IIRFunction::new(
        name,
        vec![],
        "void",
        vec![
            IIRInstr::new(
                "call",
                Some("_r".into()),
                vec![Operand::Var(callee.into())],
                "void",
            ),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    )
}

/// Build a "math" module that exports `add(i64, i64) → i64`.
fn math_module() -> IIRModule {
    let mut m = IIRModule::new("math", "twig");
    m.entry_point = None;
    m.add_or_replace(make_fn("add", vec![("a", "i64"), ("b", "i64")], "i64"));
    m.exports.push(IIRExport::new("add"));
    m
}

/// Build an "app" module whose "main" calls imported "add" from "math".
fn app_module_importing_add() -> IIRModule {
    let mut m = IIRModule::new("app", "twig");
    m.add_or_replace(make_fn_calling("main", "add"));
    m.imports.push(IIRImport::new("math", "add", "any"));
    m
}

// ---------------------------------------------------------------------------
// Basic linking — happy path
// ---------------------------------------------------------------------------

#[test]
fn link_two_modules_succeeds() {
    let merged = link(&[math_module(), app_module_importing_add()]).unwrap();
    assert!(merged.get_function("add").is_some());
    assert!(merged.get_function("main").is_some());
}

#[test]
fn merged_module_has_no_imports() {
    let merged = link(&[math_module(), app_module_importing_add()]).unwrap();
    assert!(merged.imports.is_empty());
}

#[test]
fn merged_module_has_no_exports() {
    let merged = link(&[math_module(), app_module_importing_add()]).unwrap();
    assert!(merged.exports.is_empty());
}

#[test]
fn entry_point_preserved_from_first_module_with_one() {
    let math = math_module(); // entry_point = None
    let mut app = app_module_importing_add();
    app.entry_point = Some("main".into());
    let merged = link(&[math, app]).unwrap();
    assert_eq!(merged.entry_point, Some("main".into()));
}

#[test]
fn link_single_module_no_imports_succeeds() {
    let mut m = IIRModule::new("prog", "twig");
    m.add_or_replace(make_fn("main", vec![], "void"));
    let merged = link(&[m]).unwrap();
    assert_eq!(merged.functions.len(), 1);
}

#[test]
fn link_three_modules_all_merged() {
    let mut io = IIRModule::new("io", "twig");
    io.entry_point = None;
    io.add_or_replace(make_fn("print", vec![("s", "str")], "void"));
    io.exports.push(IIRExport::new("print"));

    let math = math_module();

    let mut app = IIRModule::new("app", "twig");
    app.add_or_replace(make_fn("main", vec![], "void"));
    app.imports.push(IIRImport::new("math", "add", "any"));
    app.imports.push(IIRImport::new("io", "print", "any"));

    let merged = link(&[io, math, app]).unwrap();
    assert!(merged.get_function("print").is_some());
    assert!(merged.get_function("add").is_some());
    assert!(merged.get_function("main").is_some());
}

#[test]
fn exported_alias_resolved_by_importer() {
    // Module "math" exports "internal_sqrt" under the alias "sqrt".
    let mut m = IIRModule::new("math", "twig");
    m.entry_point = None;
    m.add_or_replace(make_fn("internal_sqrt", vec![("x", "f64")], "f64"));
    m.exports.push(IIRExport::new("internal_sqrt").with_alias("sqrt"));

    // App imports "sqrt" (the alias, not "internal_sqrt").
    let mut app = IIRModule::new("app", "twig");
    app.add_or_replace(make_fn("main", vec![], "void"));
    app.imports.push(IIRImport::new("math", "sqrt", "any"));

    let merged = link(&[m, app]).unwrap();
    // The merged function keeps the exported alias name "sqrt".
    assert!(merged.get_function("sqrt").is_some());
}

#[test]
fn local_alias_used_in_call_instructions() {
    // App imports "add" from "math" under the local alias "math_add".
    let mut app = IIRModule::new("app", "twig");
    app.add_or_replace(make_fn_calling("main", "math_add")); // calls "math_add"
    app.imports.push(
        IIRImport::new("math", "add", "any").with_local_alias("math_add"),
    );

    let merged = link(&[math_module(), app]).unwrap();
    // After linking, "math_add" in the call instruction should be rewritten to "add".
    let main_fn = merged.get_function("main").unwrap();
    if let Some(call_instr) = main_fn.instructions.iter().find(|i| i.op == "call") {
        if let Some(Operand::Var(callee)) = call_instr.srcs.first() {
            assert_eq!(callee, "add", "call should target 'add' after rewrite");
        }
    }
}

// ---------------------------------------------------------------------------
// Error cases
// ---------------------------------------------------------------------------

#[test]
fn unresolved_import_returns_error() {
    let mut app = IIRModule::new("app", "twig");
    app.entry_point = None;
    app.imports.push(IIRImport::new("nonexistent_mod", "fn_a", "any"));
    let errs = link(&[app]).unwrap_err();
    assert!(errs.iter().any(|e| matches!(e,
        LinkError::Unresolved { import_module, import_function, .. }
        if import_module == "nonexistent_mod" && import_function == "fn_a"
    )));
}

#[test]
fn multiple_unresolved_imports_all_reported() {
    let mut app = IIRModule::new("app", "twig");
    app.entry_point = None;
    app.imports.push(IIRImport::new("x", "a", "any"));
    app.imports.push(IIRImport::new("x", "b", "any"));
    app.imports.push(IIRImport::new("y", "c", "any"));
    let errs = link(&[app]).unwrap_err();
    assert_eq!(errs.len(), 3);
    assert!(errs.iter().all(|e| matches!(e, LinkError::Unresolved { .. })));
}

#[test]
fn type_mismatch_on_param_types() {
    let math = math_module(); // add(i64, i64) → i64

    let mut app = IIRModule::new("app", "twig");
    app.entry_point = None;
    // Caller expects (f64, f64) but "add" takes (i64, i64).
    app.imports.push(
        IIRImport::new("math", "add", "i64")
            .with_params(vec!["f64".into(), "f64".into()]),
    );

    let errs = link(&[math, app]).unwrap_err();
    assert!(errs.iter().any(|e| matches!(e, LinkError::TypeMismatch { .. })));
}

#[test]
fn type_mismatch_on_return_type() {
    let math = math_module(); // add returns "i64"

    let mut app = IIRModule::new("app", "twig");
    app.entry_point = None;
    // Caller expects return type "f64", exporter returns "i64".
    app.imports.push(IIRImport::new("math", "add", "f64")); // wrong return type

    let errs = link(&[math, app]).unwrap_err();
    assert!(errs.iter().any(|e| matches!(e, LinkError::TypeMismatch { .. })));
}

#[test]
fn type_check_skipped_for_any_return_type() {
    let math = math_module(); // add returns "i64"

    let mut app = IIRModule::new("app", "twig");
    app.entry_point = None;
    // "any" return = don't check.
    app.imports.push(IIRImport::new("math", "add", "any"));

    let result = link(&[math, app]);
    assert!(result.is_ok(), "should not type-check when return type is 'any'");
}

#[test]
fn duplicate_export_detected() {
    let mut m1 = IIRModule::new("math", "twig");
    m1.entry_point = None;
    m1.add_or_replace(make_fn("sqrt", vec![("x", "f64")], "f64"));
    m1.exports.push(IIRExport::new("sqrt"));

    let mut m2 = IIRModule::new("math", "twig"); // Same module name!
    m2.entry_point = None;
    m2.add_or_replace(make_fn("sqrt", vec![("x", "f64")], "f64"));
    m2.exports.push(IIRExport::new("sqrt"));

    // Same-named modules collide on the (module, name) key, so this is a
    // DuplicateExport (and, since #18429, also a DuplicateModuleName).
    let errs = link(&[m1, m2]).unwrap_err();
    assert!(errs.iter().any(|e| matches!(e, LinkError::DuplicateExport { function_name, .. } if function_name == "sqrt")));
    assert!(errs.iter().any(|e| matches!(e, LinkError::DuplicateModuleName { .. })));
}

// ---------------------------------------------------------------------------
// Name collision renaming
// ---------------------------------------------------------------------------

#[test]
fn private_functions_with_same_name_get_renamed() {
    let mut m1 = IIRModule::new("a", "twig");
    m1.entry_point = None;
    m1.add_or_replace(make_fn("helper", vec![], "void"));

    let mut m2 = IIRModule::new("b", "twig");
    m2.entry_point = None;
    m2.add_or_replace(make_fn("helper", vec![], "void"));

    let merged = link(&[m1, m2]).unwrap();
    let names: Vec<&str> = merged.functions.iter().map(|f| f.name.as_str()).collect();
    // First module's "helper" keeps the name; second gets "b::helper".
    assert!(names.contains(&"helper"));
    assert!(names.contains(&"b::helper"));
}

#[test]
fn exported_function_name_takes_priority_in_collision() {
    // Module "lib" exports "format".
    // Module "app" also has a private "format" — it should be renamed.
    let mut lib = IIRModule::new("lib", "twig");
    lib.entry_point = None;
    lib.add_or_replace(make_fn("format", vec![], "str"));
    lib.exports.push(IIRExport::new("format"));

    let mut app = IIRModule::new("app", "twig");
    app.add_or_replace(make_fn("format", vec![], "str")); // private — should be renamed
    app.add_or_replace(make_fn("main", vec![], "void"));
    app.imports.push(IIRImport::new("lib", "format", "any"));

    let merged = link(&[lib, app]).unwrap();
    // "format" exists (from the exported function).
    assert!(merged.get_function("format").is_some());
    // The private "format" from "app" was renamed to "app::format".
    assert!(merged.get_function("app::format").is_some());
}

// ---------------------------------------------------------------------------
// link_strict
// ---------------------------------------------------------------------------

#[test]
fn link_strict_succeeds_on_valid_input() {
    let result = link_strict(&[math_module(), app_module_importing_add()]);
    assert!(result.is_ok());
}

#[test]
fn link_strict_returns_first_error_on_failure() {
    let mut app = IIRModule::new("app", "twig");
    app.entry_point = None;
    app.imports.push(IIRImport::new("x", "a", "any"));
    app.imports.push(IIRImport::new("x", "b", "any"));

    let err = link_strict(&[app]).unwrap_err();
    assert!(matches!(err, LinkError::Unresolved { .. }));
}

// ---------------------------------------------------------------------------
// verify_imports
// ---------------------------------------------------------------------------

#[test]
fn verify_imports_empty_when_all_satisfied() {
    let math = math_module();
    let mut app = IIRModule::new("app", "twig");
    app.entry_point = None;
    app.imports.push(IIRImport::new("math", "add", "any"));

    let errs = verify_imports(&app, &[&math]);
    assert!(errs.is_empty());
}

#[test]
fn verify_imports_reports_unresolved() {
    let mut app = IIRModule::new("app", "twig");
    app.entry_point = None;
    app.imports.push(IIRImport::new("math", "sqrt", "any"));

    let errs = verify_imports(&app, &[]);
    assert_eq!(errs.len(), 1);
    assert!(matches!(&errs[0], LinkError::Unresolved { import_function, .. } if import_function == "sqrt"));
}

#[test]
fn verify_imports_does_not_modify_modules() {
    let math = math_module();
    let mut app = IIRModule::new("app", "twig");
    app.entry_point = None;
    app.imports.push(IIRImport::new("math", "add", "any"));

    let original_import_count = app.imports.len();
    let _ = verify_imports(&app, &[&math]);
    // verify_imports is pure — it does not alter the module.
    assert_eq!(app.imports.len(), original_import_count);
}

// ---------------------------------------------------------------------------
// Edge cases
// ---------------------------------------------------------------------------

#[test]
fn link_empty_slice_returns_empty_module() {
    let merged = link(&[]).unwrap();
    assert!(merged.functions.is_empty());
    assert!(merged.exports.is_empty());
    assert!(merged.imports.is_empty());
}

#[test]
fn link_module_with_no_entry_point_succeeds() {
    let mut m = IIRModule::new("lib", "twig");
    m.entry_point = None;
    m.add_or_replace(make_fn("helper", vec![], "void"));
    m.exports.push(IIRExport::new("helper"));

    let merged = link(&[m]).unwrap();
    assert_eq!(merged.entry_point, None);
}

#[test]
fn link_multiple_modules_all_with_none_entry_point() {
    let mut m1 = IIRModule::new("a", "twig");
    m1.entry_point = None;
    m1.add_or_replace(make_fn("fa", vec![], "void"));

    let mut m2 = IIRModule::new("b", "twig");
    m2.entry_point = None;
    m2.add_or_replace(make_fn("fb", vec![], "void"));

    let merged = link(&[m1, m2]).unwrap();
    assert_eq!(merged.entry_point, None);
}

#[test]
fn imported_function_with_type_annotations_passes_when_matching() {
    let math = math_module(); // add(i64, i64) → i64

    let mut app = IIRModule::new("app", "twig");
    app.entry_point = None;
    app.imports.push(
        IIRImport::new("math", "add", "i64")
            .with_params(vec!["i64".into(), "i64".into()]),
    );

    let result = link(&[math, app]);
    assert!(result.is_ok(), "type-annotated import should succeed: {result:?}");
}

#[test]
fn empty_param_types_with_concrete_return_type_only_checks_return() {
    let math = math_module(); // add returns "i64"

    let mut app = IIRModule::new("app", "twig");
    app.entry_point = None;
    // Empty param_types = don't check params.  Return type "i64" matches.
    app.imports.push(IIRImport::new("math", "add", "i64"));

    let result = link(&[math, app]);
    assert!(result.is_ok(), "return type check should pass: {result:?}");
}

#[test]
fn link_error_display_is_non_empty() {
    let e = LinkError::Unresolved {
        importing_module: "main".into(),
        import_module: "math".into(),
        import_function: "log".into(),
    };
    let s = format!("{e}");
    assert!(!s.is_empty());
    assert!(s.contains("log"));
}

#[test]
fn link_result_module_name_from_first_input() {
    let math = math_module(); // name = "math"
    let app = app_module_importing_add(); // name = "app"
    let merged = link(&[math, app]).unwrap();
    // Name comes from the first module.
    assert_eq!(merged.name, "math");
}

#[test]
fn merged_module_validates_cleanly() {
    let merged = link(&[math_module(), app_module_importing_add()]).unwrap();
    let errors = merged.validate();
    assert!(errors.is_empty(), "merged module should validate cleanly: {errors:?}");
}

#[test]
fn link_iir_linker_struct_api_matches_free_fn() {
    // The IIRLinker struct API must produce the same result as the free function.
    use iir_linker::IIRLinker;
    let linker = IIRLinker::new();
    let via_struct = linker
        .link(&[math_module(), app_module_importing_add()])
        .unwrap();
    let via_free = link(&[math_module(), app_module_importing_add()]).unwrap();

    // Both should have the same function names.
    let names_struct: std::collections::BTreeSet<&str> =
        via_struct.functions.iter().map(|f| f.name.as_str()).collect();
    let names_free: std::collections::BTreeSet<&str> =
        via_free.functions.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names_struct, names_free);
}

// ---------------------------------------------------------------------------
// Issue #18429 — names that could bind to more than one function
// ---------------------------------------------------------------------------
//
// Each test below describes a link that used to "succeed" and then run the
// wrong function.  The linker now refuses all three shapes.

/// A module named `module` that exports one function `public` (backed by a
/// function of the same name).
fn exporter(module: &str, public: &str) -> IIRModule {
    let mut m = IIRModule::new(module, "twig");
    m.entry_point = None;
    m.add_or_replace(make_fn(public, vec![], "void"));
    m.exports.push(IIRExport::new(public));
    m
}

#[test]
fn two_modules_exporting_the_same_name_is_rejected() {
    // Before #18429 both `foo`s kept the bare name and every `call foo`
    // ran `left`'s — even inside `right`.
    let errs = link(&[exporter("left", "foo"), exporter("right", "foo")]).unwrap_err();
    assert!(
        errs.iter().any(|e| matches!(
            e,
            LinkError::ConflictingExport { function_name, first_module, second_module }
                if function_name == "foo" && first_module == "left" && second_module == "right"
        )),
        "got {errs:?}",
    );
}

#[test]
fn an_alias_that_clashes_with_another_modules_export_is_rejected() {
    // The clash is on the *public* name: `left` exports `foo_impl` as `foo`.
    let mut left = IIRModule::new("left", "twig");
    left.entry_point = None;
    left.add_or_replace(make_fn("foo_impl", vec![], "void"));
    left.exports.push(IIRExport::new("foo_impl").with_alias("foo"));

    let errs = link(&[left, exporter("right", "foo")]).unwrap_err();
    assert!(errs.iter().any(|e| matches!(e, LinkError::ConflictingExport { .. })), "got {errs:?}");
}

#[test]
fn distinct_aliases_of_same_named_functions_link() {
    // Both modules have an internal `impl_fn`, exported under different
    // public names — no public name is claimed twice, so this is fine.
    let mut a = IIRModule::new("a", "twig");
    a.entry_point = None;
    a.add_or_replace(make_fn("impl_fn", vec![], "void"));
    a.exports.push(IIRExport::new("impl_fn").with_alias("a_fn"));

    let mut b = IIRModule::new("b", "twig");
    b.entry_point = None;
    b.add_or_replace(make_fn("impl_fn", vec![], "void"));
    b.exports.push(IIRExport::new("impl_fn").with_alias("b_fn"));

    let merged = link(&[a, b]).unwrap();
    assert!(merged.get_function("a_fn").is_some());
    assert!(merged.get_function("b_fn").is_some());
}

#[test]
fn duplicate_names_inside_one_module_still_link() {
    // Twig emits the user's `(define (main) …)` beside its synthesized
    // top-level `main`, and may export `main`.  That is one module claiming
    // its own name — not a cross-module conflict.
    let mut app = IIRModule::new("app", "twig");
    app.functions.push(make_fn("main", vec![], "user"));
    app.functions.push(make_fn("main", vec![], "void"));
    app.exports.push(IIRExport::new("main"));

    let merged = link(&[app]).unwrap();
    assert_eq!(merged.entry_point.as_deref(), Some("main"));
    assert_eq!(merged.get_function("main").unwrap().return_type, "user");
}

#[test]
fn duplicate_module_names_are_rejected() {
    // Two modules called `util`.  Import rewrites are keyed by module name,
    // so `b`'s import of `x` from `lib` would also override `a`'s own `x`.
    let lib = exporter("lib", "x");

    let mut a = IIRModule::new("util", "twig");
    a.entry_point = None;
    a.add_or_replace(make_fn("x", vec![], "void"));
    a.add_or_replace(make_fn_calling("run_a", "x"));

    let mut b = IIRModule::new("util", "twig");
    b.entry_point = None;
    b.imports.push(IIRImport::new("lib", "x", "any"));

    let errs = link(&[lib, a, b]).unwrap_err();
    assert!(
        errs.iter().any(|e| matches!(
            e,
            LinkError::DuplicateModuleName { module_name } if module_name == "util"
        )),
        "got {errs:?}",
    );
}

#[test]
fn duplicate_module_name_is_reported_once_per_name() {
    let mk = |name: &str| {
        let mut m = IIRModule::new(name, "twig");
        m.entry_point = None;
        m
    };
    let errs = link(&[mk("u"), mk("u"), mk("u"), mk("v")]).unwrap_err();
    let dups: Vec<_> = errs
        .iter()
        .filter(|e| matches!(e, LinkError::DuplicateModuleName { .. }))
        .collect();
    assert_eq!(dups.len(), 1, "got {errs:?}");
}

#[test]
fn unresolved_entry_point_is_rejected() {
    // `app` names `start` as its entry point but defines no `start`.
    // `lib` has a *private* `start`; before #18429 the merged module
    // started there.
    let mut lib = IIRModule::new("lib", "twig");
    lib.entry_point = None;
    lib.add_or_replace(make_fn("start", vec![], "void"));

    let mut app = IIRModule::new("app", "twig");
    app.add_or_replace(make_fn("main", vec![], "void"));
    app.entry_point = Some("start".into());

    let errs = link(&[lib, app]).unwrap_err();
    assert!(
        errs.iter().any(|e| matches!(
            e,
            LinkError::UnresolvedEntryPoint { module_name, entry_point }
                if module_name == "app" && entry_point == "start"
        )),
        "got {errs:?}",
    );
}

#[test]
fn entry_point_may_be_an_imported_function() {
    // `app`'s entry point is the local name of an import — that resolves.
    let lib = exporter("lib", "run");

    let mut app = IIRModule::new("app", "twig");
    app.imports.push(IIRImport::new("lib", "run", "any").with_local_alias("start"));
    app.entry_point = Some("start".into());

    let merged = link(&[lib, app]).unwrap();
    assert_eq!(merged.entry_point.as_deref(), Some("run"));
}

#[test]
fn only_the_effective_entry_point_is_checked() {
    // The first module with an entry point wins; a later module's unused
    // entry point is never consulted, so it is not an error.
    let mut app = IIRModule::new("app", "twig");
    app.add_or_replace(make_fn("main", vec![], "void"));

    let mut lib = IIRModule::new("lib", "twig");
    lib.entry_point = Some("nowhere".into());

    let merged = link(&[app, lib]).unwrap();
    assert_eq!(merged.entry_point.as_deref(), Some("main"));
}

// ---------------------------------------------------------------------------
// Issue #18432 — private means private; crafted aliases cannot panic
// ---------------------------------------------------------------------------
//
// A function-name operand (`call` callee, `alloc_closure` body, spawn
// target) may only name a function its own module defines or the local
// name of one of its imports.  Anything else used to stay bare and bind to
// whichever function owned that name after merging — possibly another
// module's *private* function.

/// A library `module` with a private `helper` and an exported `<module>_val`
/// that calls it.
fn library_with_private_helper(module: &str) -> IIRModule {
    let mut m = IIRModule::new(module, "twig");
    m.entry_point = None;
    m.add_or_replace(make_fn("helper", vec![], "any"));
    let public = format!("{module}_val");
    m.add_or_replace(make_fn_calling(&public, "helper"));
    m.exports.push(IIRExport::new(public));
    m
}

#[test]
fn a_call_to_another_modules_private_function_is_rejected() {
    // `lib_a` and `lib_b` each have a private `helper`.  `app` calls
    // `(helper)` without importing anything called `helper`.  Before #18432
    // the call bound to lib_a's helper (the first to claim the bare name).
    let mut app = IIRModule::new("app", "twig");
    app.add_or_replace(make_fn_calling("main", "helper"));

    let errs = link(&[
        library_with_private_helper("lib_a"),
        library_with_private_helper("lib_b"),
        app,
    ])
    .unwrap_err();
    assert_eq!(
        errs,
        vec![LinkError::UndeclaredCall {
            in_module: "app".into(),
            in_function: "main".into(),
            callee: "helper".into(),
        }],
    );
}

#[test]
fn a_closure_over_another_modules_private_function_is_rejected() {
    // Taking a function *value* is a reference too: `alloc_closure` names
    // its body with an `Operand::Str`.
    let mut app = IIRModule::new("app", "twig");
    app.add_or_replace(IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![
            IIRInstr::new(
                "alloc_closure",
                Some("c".into()),
                vec![Operand::Str("helper".into())],
                "closure",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "any"),
        ],
    ));

    let errs = link(&[library_with_private_helper("lib"), app]).unwrap_err();
    assert!(
        errs.iter().any(|e| matches!(
            e,
            LinkError::UndeclaredCall { in_module, callee, .. }
                if in_module == "app" && callee == "helper"
        )),
        "got {errs:?}",
    );
}

#[test]
fn spawn_targets_are_checked_like_calls() {
    let spawn = |op: &str, srcs: Vec<Operand>| {
        IIRFunction::new(
            "main",
            vec![],
            "any",
            vec![
                IIRInstr::new(op, Some("t".into()), srcs, "any"),
                IIRInstr::new("ret", None, vec![Operand::Var("t".into())], "any"),
            ],
        )
    };
    let mut task = IIRModule::new("app", "twig");
    task.add_or_replace(spawn("task_spawn", vec![Operand::Var("helper".into())]));
    let errs = link(&[library_with_private_helper("lib"), task]).unwrap_err();
    assert!(errs.iter().any(|e| matches!(e, LinkError::UndeclaredCall { .. })), "got {errs:?}");

    let mut group = IIRModule::new("app", "twig");
    group.add_or_replace(spawn(
        "group_spawn",
        vec![Operand::Var("g".into()), Operand::Var("helper".into())],
    ));
    let errs = link(&[library_with_private_helper("lib"), group]).unwrap_err();
    assert!(errs.iter().any(|e| matches!(e, LinkError::UndeclaredCall { .. })), "got {errs:?}");
}

#[test]
fn each_undeclared_reference_is_reported_once_per_function() {
    // Two calls to the same missing name in one function are one problem.
    let mut app = IIRModule::new("app", "twig");
    app.add_or_replace(IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![
            IIRInstr::new("call", Some("a".into()), vec![Operand::Var("nope".into())], "any"),
            IIRInstr::new("call", Some("b".into()), vec![Operand::Var("nope".into())], "any"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    ));
    let errs = link(&[app]).unwrap_err();
    assert_eq!(errs.len(), 1, "got {errs:?}");
}

#[test]
fn own_imported_and_aliased_references_still_link() {
    // Every legitimate kind of reference: a module's own function, an
    // import by its public name, and an import under a local alias.
    let mut app = IIRModule::new("app", "twig");
    app.add_or_replace(make_fn("own", vec![], "void"));
    app.add_or_replace(IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![
            IIRInstr::new("call", Some("a".into()), vec![Operand::Var("own".into())], "any"),
            IIRInstr::new("call", Some("b".into()), vec![Operand::Var("lib_val".into())], "any"),
            IIRInstr::new(
                "alloc_closure",
                Some("c".into()),
                vec![Operand::Str("aliased".into())],
                "closure",
            ),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    ));
    app.imports.push(IIRImport::new("lib", "lib_val", "any"));
    app.imports.push(IIRImport::new("lib", "lib_val", "any").with_local_alias("aliased"));

    let merged = link(&[library_with_private_helper("lib"), app]).unwrap();
    let main = merged.get_function("main").unwrap();
    assert_eq!(main.instructions[1].srcs[0], Operand::Var("lib_val".into()));
    assert_eq!(main.instructions[2].srcs[0], Operand::Str("lib_val".into()));
}

#[test]
fn crafted_export_aliases_cannot_panic_the_renamer() {
    // `a` exports one function under the public names `c`, `b::c`, and
    // `b::c$0` … `b::c$9`.  `b`'s private `c` then collides with `c`, its
    // prefixed name `b::c`, and every counter suffix the old bound allowed
    // (total functions + 1 = 4), so the old `assert!` panicked: the bound
    // counted functions, but export aliases claim names too.  The renamer
    // must instead keep counting until it finds a free name.
    let mut a = IIRModule::new("a", "twig");
    a.entry_point = None;
    a.add_or_replace(make_fn("f", vec![], "void"));
    a.exports.push(IIRExport::new("f").with_alias("c"));
    a.exports.push(IIRExport::new("f").with_alias("b::c"));
    for n in 0..10 {
        a.exports.push(IIRExport::new("f").with_alias(format!("b::c${n}")));
    }

    let mut b = IIRModule::new("b", "twig");
    b.entry_point = None;
    b.add_or_replace(make_fn("c", vec![], "user"));
    b.add_or_replace(make_fn_calling("run_b", "c"));

    let merged = link(&[a, b]).expect("crafted aliases must link, not panic");
    let renamed = merged.get_function("b::c$10").expect("b's `c` takes the first free suffix");
    assert_eq!(renamed.return_type, "user");
    // b's own call follows the rename.
    let run_b = merged.get_function("run_b").unwrap();
    assert_eq!(run_b.instructions[0].srcs[0], Operand::Var("b::c$10".into()));
    // No two functions share a name.
    let mut names: Vec<&str> = merged.functions.iter().map(|f| f.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), merged.functions.len());
}

// ---------------------------------------------------------------------------
// LANG83 PR5a follow-up (#18800): the string ceiling survives linking
// ---------------------------------------------------------------------------

/// The linked program runs under the tightest ceiling any of its modules was
/// compiled for; `None` (the registry ceiling) is the loosest. Before, the
/// merged module always had `None`.
#[test]
fn the_merged_module_keeps_the_smallest_string_ceiling() {
    let link_with = |math: Option<u32>, app: Option<u32>| {
        let mut m = math_module();
        m.str_max_bytes = math;
        let mut a = app_module_importing_add();
        a.str_max_bytes = app;
        link(&[m, a]).unwrap().str_max_bytes
    };
    assert_eq!(link_with(None, None), None);
    assert_eq!(link_with(Some(16), None), Some(16));
    assert_eq!(link_with(None, Some(16)), Some(16));
    assert_eq!(link_with(Some(64), Some(16)), Some(16));
    assert_eq!(link_with(Some(16), Some(64)), Some(16));
    assert_eq!(link_with(Some(0), Some(64)), Some(0));
    // A malformed ceiling above STR_MAX_BYTES is kept only when nothing is
    // tighter, so the linked module is still refused by its validation.
    let malformed = interpreter_ir::STR_MAX_BYTES + 1;
    assert_eq!(link_with(Some(malformed), None), Some(malformed));
    assert_eq!(link_with(Some(malformed), Some(16)), Some(16));
    let mut lone = app_module_importing_add();
    lone.imports.clear();
    lone.functions[0] = make_fn("main", vec![], "void");
    lone.str_max_bytes = Some(malformed);
    let merged = link(&[lone]).unwrap();
    assert!(merged.validate().iter().any(|e| e.starts_with("StrMaxBytes")));
}

/// The ceiling also survives a link → serialise → deserialise round trip.
#[test]
fn a_linked_ceiling_survives_the_wire_format() {
    use interpreter_ir::serialise::{deserialise, serialise};
    let mut a = app_module_importing_add();
    a.str_max_bytes = Some(16);
    let merged = link(&[math_module(), a]).unwrap();
    assert_eq!(deserialise(&serialise(&merged).unwrap()).unwrap().str_max_bytes, Some(16));
}
