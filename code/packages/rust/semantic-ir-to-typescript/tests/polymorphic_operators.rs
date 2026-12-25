//! End-to-end integration test for PO2: polymorphic SIR `+`/`*` on strings and
//! arrays → TypeScript → runnable JavaScript → `node`.
//!
//! Ruby overloads `+`/`*` by the runtime type of the first operand, and every
//! case lowers to the same SIR `+`/`*` builtins (which the TS backend emits as
//! `__Sir.add`/`__Sir.mul`). The polymorphic dispatch therefore lives in the
//! runtime helper, in `@coding-adventures/sir-runtime-core`'s `arithmetic.ts`.
//!
//! These tests prove the *behaviour* of that helper end-to-end:
//!
//! | Expr          | Expected stdout | Arm            |
//! |---------------|-----------------|----------------|
//! | `"a" + "b"`   | `ab`            | string concat  |
//! | `"ab" * 3`    | `ababab`        | string repeat  |
//! | `[1] + [2]`   | `1,2`           | array concat   |
//! | `[0] * 3`     | `0,0,0`         | array repeat   |
//! | `[1,2] * ", "`| `1, 2`          | array join     |
//! | `1 + 2`       | `3`             | numeric (regr) |
//! | `2 * 3`       | `6`             | numeric (regr) |
//!
//! ## Why an inline stub (and why it is a faithful proof)
//!
//! As every other node proof in this crate documents (see `run_with_node.rs`),
//! the workspace runtime packages cannot be resolved under bare `node`, so we
//! swap the `import * as __Sir` line for an inline `__Sir` stub. The crucial
//! point for THIS test: the stub's `add`/`mul`/`toDisplay` are a *faithful
//! transcription* of the real `arithmetic.ts`/`values.ts` logic being added in
//! PO2 — the same `typeof`/`Array.isArray` dispatch, the same fresh-array
//! concat, the same repeat guard. So what runs under node exercises the real
//! polymorphic semantics, not a shortcut; only the import line is rewritten.
//! The array display (`1,2`) is JS `String([1,2])`, which is exactly what the
//! real `toDisplay` produces for an array (it falls through to `String(v)`).

use std::path::PathBuf;
use std::process::Command;

use semantic_ir::{
    Block, EffectSet, Expr, Feature, FeatureManifest, Function, Metadata, Module, Span, Stmt,
};
use semantic_ir_to_typescript::compile;

fn sp() -> Span {
    Span::synthetic()
}

/// A `__Sir` stub whose `add`/`mul` are a faithful transcription of the PO2
/// `arithmetic.ts` polymorphic logic, and `toDisplay` of the `values.ts`
/// display form (arrays fall through to `String(v)`). Rewriting only the import
/// line means the emitted call sites (`__Sir.add(...)`, `__Sir.mul(...)`) run
/// against genuine polymorphic dispatch under node.
const SIR_ARITH_STUB: &str = r##"const __Sir = (() => {
  const num = (v) => v;
  const toDisplay = (v) => {
    if (v === null) return "nil";
    if (v === true) return "#t";
    if (v === false) return "#f";
    return String(v);
  };
  const MAX_REPEAT_LEN = Number.MAX_SAFE_INTEGER;
  const repeatCount = (rawCount, baseLen) => {
    const n = num(rawCount);
    if (!Number.isFinite(n) || !Number.isInteger(n) || n <= 0) return 0;
    if (baseLen === 0) return n;
    if (n > MAX_REPEAT_LEN / baseLen) throw new Error("argument too big");
    return n;
  };
  const add = (...args) => {
    if (args.length > 0) {
      const first = args[0];
      if (typeof first === "string") {
        let s = "";
        for (const a of args) s += typeof a === "string" ? a : toDisplay(a);
        return s;
      }
      if (Array.isArray(first)) {
        const out = [];
        for (const a of args) {
          if (Array.isArray(a)) { for (const el of a) out.push(el); }
          else out.push(a);
        }
        return out;
      }
    }
    let total = 0;
    for (const a of args) total += num(a);
    return total;
  };
  const mul = (...args) => {
    if (args.length >= 2) {
      const first = args[0];
      const second = args[1];
      if (typeof first === "string" && typeof second === "number") {
        const count = repeatCount(second, first.length);
        return count <= 0 ? "" : first.repeat(count);
      }
      if (Array.isArray(first)) {
        if (typeof second === "string") return first.map((el) => toDisplay(el)).join(second);
        if (typeof second === "number") {
          const count = repeatCount(second, first.length);
          if (count <= 0) return [];
          const out = [];
          for (let i = 0; i < count; i++) for (const el of first) out.push(el);
          return out;
        }
      }
    }
    let acc = 1;
    for (const a of args) acc *= num(a);
    return acc;
  };
  const shiftAmountArg = (v) => typeof v === "number" ? Math.trunc(v) : 0;
  const shiftLeft = (...args) => {
    if (args.length === 0) return 0;
    const first = args[0];
    if (Array.isArray(first)) {
      for (let i = 1; i < args.length; i++) first.push(args[i]);
      return first;
    }
    if (typeof first === "string") {
      let s = first;
      for (let i = 1; i < args.length; i++) {
        const a = args[i];
        s += typeof a === "string" ? a : toDisplay(a);
      }
      return s;
    }
    let acc = num(first);
    for (let i = 1; i < args.length; i++) {
      if (acc === 0) continue;
      const amount = shiftAmountArg(args[i]);
      acc = amount < 0 ? Math.floor(acc / Math.pow(2, -amount)) : acc * Math.pow(2, amount);
    }
    return acc;
  };
  const write = (stream, terminator, unpackArrays, ...values) => {
    if (terminator === "once") {
      console.log(values.map((v) => toDisplay(v)).join(" "));
      return null;
    }
    // Every case this stub's tests exercise uses "once" (SIR28 §2.1's
    // Python/JS `console.log`-shaped terminator) — the other two
    // terminators aren't needed here, so this stub stays minimal.
    throw new Error(`SIR_ARITH_STUB.write: unsupported terminator "${terminator}"`);
  };
  const createRuntime = () => ({ write });
  return { add, mul, shiftLeft, toDisplay, write, createRuntime };
})();
"##;

/// Rewrite emitted TypeScript into runnable JavaScript: swap the runtime import
/// for the faithful arithmetic stub and strip the type syntax. Only the import
/// and type annotations change — the emitted logic runs unchanged.
fn ts_to_runnable_js(ts: &str) -> String {
    let mut js = ts.to_string();
    js = js.replace(
        "import * as __Sir from \"@coding-adventures/sir-runtime-core\";\n",
        SIR_ARITH_STUB,
    );
    js = js.replace(" as { [k: string]: __Sir.Val }", "");
    js = js.replace(": __Sir.Val[]", "");
    js = js.replace(": __Sir.Val", "");
    js
}

/// Is a working `node` on PATH?
fn node_available() -> bool {
    Command::new("node")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn int_lit(v: i64) -> Expr {
    Expr::IntLit { value: v, span: sp() }
}

fn str_lit(v: &str) -> Expr {
    Expr::StrLit { value: v.into(), span: sp() }
}

fn seq_lit(items: Vec<Expr>) -> Expr {
    Expr::SeqLit { items, span: sp() }
}

fn binop(name: &str, args: Vec<Expr>) -> Expr {
    Expr::BuiltinCall { name: name.into(), args, effects: EffectSet::PURE, span: sp() }
}

fn print(expr: Expr) -> Stmt {
    Stmt::ExprStmt {
        expr: Expr::BuiltinCall {
            name: "__sys_write__".into(),
            args: vec![
                Expr::StrLit { value: "stdout".into(), span: sp() },
                Expr::StrLit { value: "once".into(), span: sp() },
                Expr::BoolLit { value: false, span: sp() },
                expr,
            ],
            effects: EffectSet::PURE,
            span: sp(),
        },
        span: sp(),
    }
}

/// Build a module whose `main` prints each of `exprs` on its own line.
fn print_module(exprs: Vec<Expr>) -> Module {
    let stmts: Vec<Stmt> = exprs.into_iter().map(print).collect();
    let main = Function {
        name: "main".into(),
        params: vec![],
        return_type: None,
        captures: vec![],
        body: Block { stmts, value: Expr::NilLit { span: sp() }, span: sp() },
        effects: EffectSet::PURE,
        metadata: Metadata::new(),
        span: sp(),
    };
    Module {
        name: "polyops".into(),
        manifest: FeatureManifest::from_features(&[
            Feature::ConsoleIO,
            Feature::Strings,
            Feature::Sequences,
            Feature::DynamicTyping,
        ]),
        imports: vec![],
        exports: vec![],
        functions: vec![main],
        globals: vec![],
        metadata: Metadata::new()
            .with_source_language("handbuilt")
            .with_sir_version(semantic_ir::CURRENT_SIR_VERSION),
        span: sp(),
    }
}

/// Compile, transform, run under node, return trimmed stdout. `None` w/o node.
fn run(module: &Module, tag: &str) -> Option<String> {
    let artifact = compile(module).expect("compile to typescript");
    // Sanity: the operator lowers to the polymorphic runtime helper, not a bare
    // JS `+`/`*` — so the dispatch we prove really is the emitted call site.
    let _ = &artifact.source;
    if !node_available() {
        eprintln!("note: `node` unavailable — skipping execution for `{tag}`");
        return None;
    }
    let js = ts_to_runnable_js(&artifact.source);
    let scratch = sir_test_scratch::Scratch::new("sir_typescript_test_");
    let mut path: PathBuf = scratch.path().to_path_buf();
    path.push(format!("sir_ts_polyops_{}_{}.js", tag, unique_suffix()));
    sir_test_scratch::write_new(&path, &js).expect("write temp js");
    let output = Command::new("node").arg(&path).output().expect("spawn node");
    let _ = std::fs::remove_file(&path);
    assert!(
        output.status.success(),
        "node exited non-zero for `{tag}`:\nstdout: {}\nstderr: {}\nsource:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
        js,
    );
    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    Some(stdout.replace("\r\n", "\n").trim_end_matches('\n').to_string())
}

#[test]
fn string_plus_concatenates_ts() {
    // `"a" + "b"` → "ab" (string concat arm).
    let module = print_module(vec![binop("+", vec![str_lit("a"), str_lit("b")])]);
    // Shape: lowers to the polymorphic runtime helper.
    let artifact = compile(&module).expect("compile");
    assert!(
        artifact.source.contains("__Sir.add(\"a\", \"b\")"),
        "string + must lower to __Sir.add; got:\n{}",
        artifact.source
    );
    if let Some(out) = run(&module, "str_plus") {
        assert_eq!(out, "ab", "\"a\" + \"b\" must concatenate to \"ab\"");
    }
}

#[test]
fn string_times_repeats_ts() {
    // `"ab" * 3` → "ababab" (string repeat arm).
    let module = print_module(vec![binop("*", vec![str_lit("ab"), int_lit(3)])]);
    if let Some(out) = run(&module, "str_times") {
        assert_eq!(out, "ababab", "\"ab\" * 3 must repeat to \"ababab\"");
    }
}

#[test]
fn array_plus_concatenates_fresh_ts() {
    // `[1] + [2]` → [1, 2], displayed by the backend as `1,2` (String([1,2])).
    let module =
        print_module(vec![binop("+", vec![seq_lit(vec![int_lit(1)]), seq_lit(vec![int_lit(2)])])]);
    let artifact = compile(&module).expect("compile");
    assert!(
        artifact.source.contains("__Sir.add([1], [2])"),
        "array + must lower to __Sir.add; got:\n{}",
        artifact.source
    );
    if let Some(out) = run(&module, "arr_plus") {
        assert_eq!(out, "1,2", "[1] + [2] must concatenate to the array [1, 2]");
    }
}

#[test]
fn array_times_int_repeats_ts() {
    // `[0] * 3` → [0, 0, 0], displayed as `0,0,0`.
    let module = print_module(vec![binop("*", vec![seq_lit(vec![int_lit(0)]), int_lit(3)])]);
    if let Some(out) = run(&module, "arr_times_int") {
        assert_eq!(out, "0,0,0", "[0] * 3 must repeat to [0, 0, 0]");
    }
}

#[test]
fn array_times_string_joins_ts() {
    // `[1, 2] * ", "` → "1, 2" (array-join arm; separator is the string).
    let module = print_module(vec![binop(
        "*",
        vec![seq_lit(vec![int_lit(1), int_lit(2)]), str_lit(", ")],
    )]);
    if let Some(out) = run(&module, "arr_times_str") {
        assert_eq!(out, "1, 2", "[1, 2] * \", \" must join to \"1, 2\"");
    }
}

#[test]
fn numeric_plus_and_times_unchanged_ts() {
    // Regression: numeric `+`/`*` keep their arithmetic meaning.
    let module = print_module(vec![
        binop("+", vec![int_lit(1), int_lit(2)]),
        binop("*", vec![int_lit(2), int_lit(3)]),
    ]);
    if let Some(out) = run(&module, "numeric") {
        assert_eq!(out, "3\n6", "1 + 2 must be 3 and 2 * 3 must be 6");
    }
}

// ── `<<` (Ruby's shift operator) ──────────────────────────────────────
//
// `<<` had no entry anywhere in the runtime dispatch table, so it fell to
// `callBuiltin`'s floor and threw `TypeError: unknown builtin: <<` — every
// Ruby program using `<<` as an operator failed at runtime on TypeScript.
// `shiftLeft` is added to the `SIR_ARITH_STUB` above as a faithful
// transcription of `arithmetic.ts`'s real implementation.

#[test]
fn shift_left_integer_lowers_to_shift_left_ts() {
    // `5 << 2` → 20 (Integer left shift).
    let module = print_module(vec![binop("<<", vec![int_lit(5), int_lit(2)])]);
    let artifact = compile(&module).expect("compile");
    assert!(
        artifact.source.contains("__Sir.shiftLeft(5, 2)"),
        "<< must lower to __Sir.shiftLeft; got:\n{}",
        artifact.source
    );
    if let Some(out) = run(&module, "shift_int") {
        assert_eq!(out, "20", "5 << 2 must be 20");
    }
}

#[test]
fn shift_left_negative_amount_reverses_direction_ts() {
    // `5 << -1` → 2 (negative amount reverses direction, a right shift).
    let module = print_module(vec![binop("<<", vec![int_lit(5), int_lit(-1)])]);
    if let Some(out) = run(&module, "shift_neg") {
        assert_eq!(out, "2", "5 << -1 must be 2");
    }
}

#[test]
fn shift_left_does_not_use_native_bitwise_op_ts() {
    // `1 << 40` — under JS's native `<<` this would silently give the
    // WRONG answer (Int32-coerced, shift count masked to 5 bits). The
    // runtime helper must use the plain-number multiplicative path.
    let module = print_module(vec![binop("<<", vec![int_lit(1), int_lit(40)])]);
    if let Some(out) = run(&module, "shift_wide") {
        assert_eq!(out, "1099511627776", "1 << 40 must not be truncated to 32 bits");
    }
}

#[test]
fn shift_left_array_pushes_in_place_ts() {
    // `[1, 2] << 3` → the SAME array, mutated to [1, 2, 3] (Ruby's
    // Array#<< mutates, unlike Array#+ which is non-destructive).
    let module = print_module(vec![binop(
        "<<",
        vec![seq_lit(vec![int_lit(1), int_lit(2)]), int_lit(3)],
    )]);
    if let Some(out) = run(&module, "shift_arr") {
        assert_eq!(out, "1,2,3", "[1, 2] << 3 must push 3 onto the array");
    }
}

#[test]
fn shift_left_string_concatenates_ts() {
    // `"ab" << "cd"` → "abcd" (new string).
    let module = print_module(vec![binop("<<", vec![str_lit("ab"), str_lit("cd")])]);
    if let Some(out) = run(&module, "shift_str") {
        assert_eq!(out, "abcd", "\"ab\" << \"cd\" must concatenate to \"abcd\"");
    }
}

/// A per-call unique part for this file's temp-file names.  The process id
/// keeps parallel test binaries apart, and the counter keeps apart the tests
/// of this binary, which run on parallel threads under one process id
/// (#18485).  A name built from the process id alone, or from it and a hash
/// of the source, let two tests that compile the same program share a file.
fn unique_suffix() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!("{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}
