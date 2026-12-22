//! VER04y slice 3: the checker for `profile machine`.
//!
//! This file has two parts.
//!
//! 1. **The corpus** (`code/specs/fixtures/warrant-profile-machine-check-v1/`): one
//!    document per row of the tables of VER04y 3.2, 3.5, 4.3 and 5.4, each with its
//!    expected outcome on the first line (`-- expect: ok|W0xxx`), the row it pins on
//!    the second (`-- row: ...`) and, where the wording matters, `-- message:`
//!    substrings.  The runner parses with the hardware entry and checks with
//!    `check_hardware`.
//! 2. **What a document cannot say**: the limits of VER04y 9 at the limit and one past
//!    it, the hostile inputs of section 14 that belong to the checker, the checked
//!    structures handed on to later slices, and the rule that **no model body is
//!    evaluated**.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use coding_adventures_warrant_grammar::checker::{
    check_hardware, check_hardware_with_machine_limits, check_warrant, CheckedWarrantModule,
    CheckerError, CheckerErrorKind as K, CheckerLimits, DiagnosticCode as D, MachineLimits, Type,
    MAX_FT_DEPTH, MAX_MACHINES, MAX_PATH_BYTES, MAX_REFINES_CLAIMS,
};
use coding_adventures_warrant_grammar::codegen::{run_hardware_examples, CodegenLimits};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_document, parse_hardware_document, ParserLimits, Profile, WarrantFile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

// ── helpers ─────────────────────────────────────────────────────────────────

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("repository root")
        .join("code/specs/fixtures/warrant-profile-machine-check-v1")
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(corpus_dir().join(format!("{name}.warrant")))
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// Parse with the hardware entry, then hand the file to `f`.
fn with_file<R>(src: &str, f: impl FnOnce(&WarrantFile<'_>) -> R) -> Result<R, String> {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default())
        .map_err(|e| format!("admit: {e:?}"))?;
    let layout =
        capture_layout(&doc, LayoutLimits::default()).map_err(|e| format!("layout: {e:?}"))?;
    match parse_hardware_document(&layout, &doc, ParserLimits::default()) {
        Ok(file) => Ok(f(&file)),
        Err(e) => Err(e.code().to_string()),
    }
}

/// The outcome of parse then check: `Ok(module)` or the code and the message.
// The closure is not redundant: `check_hardware` ties the file's two lifetimes together,
// and the file handed to `with_file` has them independent.
#[allow(clippy::redundant_closure)]
fn outcome(src: &str) -> Result<CheckedWarrantModule, (String, String)> {
    match with_file(src, |file| check_hardware(file)) {
        Ok(Ok(m)) => Ok(m),
        Ok(Err(e)) => Err((e.code.to_string(), e.to_string())),
        Err(code) => Err((code.clone(), format!("parse error {code}"))),
    }
}

fn check_with(src: &str, limits: MachineLimits) -> Result<CheckedWarrantModule, CheckerError> {
    with_file(src, |file| {
        check_hardware_with_machine_limits(file, CheckerLimits::default(), limits)
    })
    .unwrap_or_else(|code| panic!("parse refused: {code}\n{src}"))
}

fn err_of(src: &str) -> CheckerError {
    check_with(src, MachineLimits::default()).expect_err(src)
}

// ── 1. the corpus ───────────────────────────────────────────────────────────

#[test]
#[allow(clippy::redundant_closure)]
fn every_corpus_document_has_its_authored_outcome() {
    let mut names: Vec<String> = std::fs::read_dir(corpus_dir())
        .expect("corpus directory")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".warrant"))
        .collect();
    names.sort();
    let mut failures = Vec::new();
    let mut codes = BTreeSet::new();
    for name in &names {
        let src = std::fs::read_to_string(corpus_dir().join(name)).unwrap();
        let want = src
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("-- expect:"))
            .unwrap_or_else(|| panic!("{name}: first line must be `-- expect:`"))
            .trim()
            .to_string();
        assert!(
            src.lines().nth(1).is_some_and(|l| l.starts_with("-- row:")),
            "{name}: second line must name the row it pins (`-- row:`)"
        );
        let header: Vec<&str> = src.lines().take_while(|l| l.starts_with("--")).collect();
        let messages: Vec<&str> = header
            .iter()
            .filter_map(|l| l.strip_prefix("-- message:"))
            .map(str::trim)
            .collect();
        let phase_want = header
            .iter()
            .find_map(|l| l.strip_prefix("-- phase:"))
            .map(str::trim);
        // The phase the case runs in: a parser refusal cannot satisfy a checker row, nor
        // the reverse.
        let (phase, got, text) = match with_file(&src, |f| check_hardware(f)) {
            Err(code) => ("parse", code.clone(), format!("parse error {code}")),
            Ok(Ok(_)) => ("check", "ok".to_string(), String::new()),
            Ok(Err(e)) => ("check", e.code.to_string(), e.to_string()),
        };
        if want != "ok" {
            match phase_want {
                None => failures.push(format!("{name}: a negative case needs `-- phase:`")),
                Some(p) if p != phase => {
                    failures.push(format!("{name}: phase {phase}, the case says {p}"));
                }
                Some(_) => {}
            }
            if phase == "check" && messages.is_empty() {
                failures.push(format!("{name}: a checker case needs a `-- message:` pin"));
            }
        }
        if got != want {
            failures.push(format!("{name}: expected {want}, got {got} ({text})"));
            continue;
        }
        for m in messages {
            if !text.contains(m) {
                failures.push(format!("{name}: message {text:?} lacks {m:?}"));
            }
        }
        // The gate: an accepted `profile machine` document is refused by every
        // ordinary entry (W0809), exactly as slice 2 pinned.
        if want == "ok" && src.contains("profile machine") {
            let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
            let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
            let e = parse_document(&layout, &doc, ParserLimits::default()).unwrap_err();
            assert_eq!(e.code(), "W0809", "{name}");
        }
        codes.insert(want);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(names.len() >= 180, "corpus too small: {}", names.len());
    let want: BTreeSet<String> = [
        "ok", "W0001", "W0201", "W0202", "W0203", "W0301", "W0810", "W0811", "W0815", "W0816",
        "W0817",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(codes, want, "the corpus must reach every code of the slice");
}

// ── 2. the limits of VER04y 9, at the limit and one past ────────────────────

const HDR: &str = "warrant t v1 profile machine\n";

/// A machine whose state is `state`, declared by `types`; the input is one nibble.
fn state_doc(types: &str, state: &str) -> String {
    format!(
        "{HDR}{types}  record I(x: Bits<4>)\n  model s_init(s: {state}) -> Bool = true\n  model s_step(s: {state}, e: I) -> {state} = s\n  machine M:\n    state {state}\n    inputs I\n    init s_init\n    step s_step\n"
    )
}

/// `record <name>(f0: Bits<16>, ...)` of `n` 16-bit fields.
fn wide(name: &str, n: usize) -> String {
    let fields: Vec<String> = (0..n).map(|i| format!("f{i}: Bits<16>")).collect();
    format!("  record {name}({})\n", fields.join(", "))
}

#[test]
fn the_state_leaf_bit_limit_is_256_by_default_and_1024_at_the_ceiling() {
    // VER04y 9: leaf bits of a state type, default 256, ceiling 1024.
    let exactly = state_doc(&wide("Big", 16), "Big"); // 16 x 16 = 256
    assert!(check_with(&exactly, MachineLimits::default()).is_ok());
    let plus_one = state_doc(
        "  record Big(f0: Bits<16>, f1: Bits<16>, f2: Bits<16>, f3: Bits<16>, f4: Bits<16>, f5: Bits<16>, f6: Bits<16>, f7: Bits<16>, f8: Bits<16>, f9: Bits<16>, f10: Bits<16>, f11: Bits<16>, f12: Bits<16>, f13: Bits<16>, f14: Bits<16>, f15: Bits<16>, extra: Bool)\n",
        "Big",
    );
    let e = err_of(&plus_one);
    assert_eq!(e.code, D::W0817);
    assert!(
        e.to_string()
            .contains("the state type: 257 leaf bits is over the limit of 256"),
        "{e}"
    );
    // The same document passes once the limit is raised, up to the ceiling.
    let raised = MachineLimits {
        max_state_bits: 257,
        ..MachineLimits::default()
    };
    assert!(check_with(&plus_one, raised).is_ok());

    // 1024 = 8 records of 8 x Bits<16>, 128 bits each.
    let mut types = wide("R8", 8);
    types.push_str(&format!(
        "  record Big({})\n",
        (0..8)
            .map(|i| format!("g{i}: R8"))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    assert!(check_with(&state_doc(&types, "Big"), MachineLimits::ceilings()).is_ok());
    assert_eq!(
        err_of(&state_doc(&types, "Big")).code,
        D::W0817,
        "1024 > 256 by default"
    );
    let mut one_more = wide("R8", 8);
    one_more.push_str(&format!(
        "  record Big({}, x: Bool)\n",
        (0..8)
            .map(|i| format!("g{i}: R8"))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    let e = check_with(&state_doc(&one_more, "Big"), MachineLimits::ceilings()).unwrap_err();
    assert_eq!(e.code, D::W0817, "1025 > the ceiling");
    // And no limit can be set above the ceiling.
    let above = MachineLimits {
        max_state_bits: 1025,
        ..MachineLimits::default()
    };
    assert_eq!(check_with(&exactly, above).unwrap_err().code, D::W0602);
}

#[test]
fn the_input_and_output_leaf_bit_limit_is_64_by_default_and_128_at_the_ceiling() {
    // VER04y 9: leaf bits of an input or output type, default 64, ceiling 128.
    for with_out in [false, true] {
        let ctor_ok = |n: usize, extra: bool| {
            let mut fields: Vec<String> = (0..n).map(|i| format!("f{i}: Bits<16>")).collect();
            if extra {
                fields.push("z: Bool".to_string());
            }
            format!("  record Io({})\n", fields.join(", "))
        };
        // `Io(s.a, true)` is not a well-typed constructor call for a wide record, so
        // the out model is built from a zero-argument helper instead.
        let doc = |types: String| {
            let mut d = format!(
                "{HDR}{types}  record S(a: Bits<4>)\n  model s_init(s: S) -> Bool = true\n  model s_step(s: S, e: Io) -> S = s\n"
            );
            if with_out {
                d.push_str("  model s_out(s: S) -> Io = io0()\n");
            }
            d.push_str(
                "  machine M:\n    state S\n    inputs Io\n    init s_init\n    step s_step\n",
            );
            if with_out {
                d.push_str("    out s_out\n");
            }
            d
        };
        let helper = |n: usize, extra: bool| {
            let mut args: Vec<String> = (0..n).map(|_| "bits<16>(0)".to_string()).collect();
            if extra {
                args.push("false".to_string());
            }
            format!("  model io0() -> Io = Io({})\n", args.join(", "))
        };
        let build = |n: usize, extra: bool| {
            let mut types = ctor_ok(n, extra);
            if with_out {
                types.push_str(&helper(n, extra));
            }
            doc(types)
        };
        // 4 x 16 = 64 passes; 65 does not.
        assert!(
            check_with(&build(4, false), MachineLimits::default()).is_ok(),
            "out={with_out}"
        );
        let e = check_with(&build(4, true), MachineLimits::default()).unwrap_err();
        assert_eq!(e.code, D::W0817, "out={with_out}: {e}");
        assert!(
            e.to_string()
                .contains("65 leaf bits is over the limit of 64"),
            "{e}"
        );
        // The ceiling: 8 x 16 = 128 passes when raised; 129 does not.
        assert!(check_with(&build(8, false), MachineLimits::ceilings()).is_ok());
        assert_eq!(
            check_with(&build(8, true), MachineLimits::ceilings())
                .unwrap_err()
                .code,
            D::W0817
        );
        assert_eq!(
            check_with(&build(8, false), MachineLimits::default())
                .unwrap_err()
                .code,
            D::W0817
        );
        let above = MachineLimits {
            max_io_bits: 129,
            ..MachineLimits::default()
        };
        assert_eq!(
            check_with(&build(4, false), above).unwrap_err().code,
            D::W0602
        );
    }
}

/// A claim of `k` clocks over two accumulator machines: the rows `ext`, `done` of
/// every arity and the identity `abs`.
fn steps_doc(k: u32) -> String {
    let mut d = String::from(
        "warrant t v1 profile machine
  record AccState(acc: Bits<4>, cy: Bool)
  record AccIn(add: Bool, b: Bits<4>)
  model acc_init(s: AccState) -> Bool = true
  model acc_step(s: AccState, e: AccIn) -> AccState = s
  machine A:
    state AccState
    inputs AccIn
    init acc_init
    step acc_step
  machine B:
    state AccState
    inputs AccIn
    init acc_init
    step acc_step
  model id_abs(s: AccState) -> AccState = s
",
    );
    for i in 1..=k {
        let ins: Vec<String> = (1..=i).map(|j| format!("i{j}: AccIn")).collect();
        let ins = ins.join(", ");
        d.push_str(&format!("  model ext{i}({ins}) -> AccIn = i1\n"));
        d.push_str(&format!(
            "  model done{i}(a: AccState, {ins}) -> Bool = true\n"
        ));
    }
    d.push_str(&format!(
        "  refines c:\n    impl A\n    spec B\n    abs id_abs\n    steps {k}\n"
    ));
    for i in 1..=k {
        d.push_str(&format!("    ext {i} ext{i}\n    done {i} done{i}\n"));
    }
    d
}

#[test]
fn steps_is_4_by_default_and_8_at_the_ceiling() {
    // VER04y 9: `steps` default 4, ceiling 8; 0 is never allowed.
    for k in 1..=4 {
        assert!(
            check_with(&steps_doc(k), MachineLimits::default()).is_ok(),
            "steps {k}"
        );
    }
    let e = err_of(&steps_doc(5));
    assert_eq!(e.code, D::W0816);
    assert!(e.to_string().contains("`steps 5` is outside 1..=4"), "{e}");
    for k in 5..=8 {
        let m =
            check_with(&steps_doc(k), MachineLimits::ceilings()).expect("raised to the ceiling");
        assert_eq!(m.refinements["c"].steps, k);
    }
    let e = check_with(&steps_doc(9), MachineLimits::ceilings()).unwrap_err();
    assert_eq!(e.code, D::W0816);
    assert!(e.to_string().contains("`steps 9` is outside 1..=8"), "{e}");
    let above = MachineLimits {
        max_steps: 9,
        ..MachineLimits::default()
    };
    assert_eq!(check_with(&steps_doc(1), above).unwrap_err().code, D::W0602);
    assert!(err_of(&steps_doc(0)).to_string().contains("`steps 0`"));
}

#[test]
fn machine_limits_are_validated_before_anything_is_read() {
    let d = MachineLimits::default();
    assert_eq!((d.max_state_bits, d.max_io_bits, d.max_steps), (256, 64, 4));
    let c = MachineLimits::ceilings();
    assert_eq!(
        (c.max_state_bits, c.max_io_bits, c.max_steps),
        (1024, 128, 8)
    );
    assert!(d.validate().is_ok() && c.validate().is_ok());
    for bad in [
        MachineLimits {
            max_state_bits: 0,
            ..d
        },
        MachineLimits {
            max_state_bits: 1025,
            ..d
        },
        MachineLimits {
            max_io_bits: 0,
            ..d
        },
        MachineLimits {
            max_io_bits: 129,
            ..d
        },
        MachineLimits { max_steps: 0, ..d },
        MachineLimits { max_steps: 9, ..d },
    ] {
        let e = bad.validate().unwrap_err();
        assert_eq!(e.code, D::W0602, "{bad:?}");
        // Refused even by a document that holds no machine at all.
        let r = check_with(
            "warrant t v1 profile machine\n  model f(a: Bool) -> Bool = a\n",
            bad,
        );
        assert_eq!(r.unwrap_err().code, D::W0602, "{bad:?}");
    }
}

fn many_machines(n: usize) -> String {
    let mut d = String::from(
        "warrant t v1 profile machine
  record S(a: Bits<4>)
  record I(x: Bits<4>)
  model s_init(s: S) -> Bool = true
  model s_step(s: S, e: I) -> S = s
",
    );
    for i in 0..n {
        d.push_str(&format!(
            "  machine M{i}:\n    state S\n    inputs I\n    init s_init\n    step s_step\n"
        ));
    }
    d
}

#[test]
fn a_document_holds_at_most_64_machines_and_256_claims() {
    assert_eq!(MAX_MACHINES, 64);
    assert_eq!(MAX_REFINES_CLAIMS, 256);
    let m = outcome(&many_machines(64)).expect("64 machines");
    assert_eq!(m.machines.len(), 64);
    let e = outcome(&many_machines(65)).unwrap_err();
    assert_eq!(e.0, "W0602");
    assert!(e.1.contains("more than 64 machines"), "{}", e.1);

    let claims = |n: usize| {
        let mut d = steps_doc(1);
        d = d[..d.find("  refines c:").unwrap()].to_string();
        for i in 0..n {
            d.push_str(&format!(
                "  refines c{i}:\n    impl A\n    spec B\n    abs id_abs\n    steps 1\n"
            ));
        }
        d
    };
    let m = outcome(&claims(256)).expect("256 claims");
    assert_eq!(m.refinements.len(), 256);
    let e = outcome(&claims(257)).unwrap_err();
    assert_eq!(e.0, "W0602");
    assert!(e.1.contains("more than 256 refines claims"), "{}", e.1);
}

#[test]
fn a_machine_name_over_128_bytes_is_the_identifier_budget() {
    // VER04y 4.3 says 256; the v1 identifier rule (E20) is stricter and runs first.
    let ok = "m".repeat(128);
    let over = "m".repeat(129);
    let doc = |n: &str| {
        format!("{HDR}  record S(a: Bits<4>)\n  record I(x: Bits<4>)\n  model s_init(s: S) -> Bool = true\n  model s_step(s: S, e: I) -> S = s\n  machine {n}:\n    state S\n    inputs I\n    init s_init\n    step s_step\n")
    };
    assert!(outcome(&doc(&ok)).is_ok());
    assert_eq!(outcome(&doc(&over)).unwrap_err().0, "W0602");
}

#[test]
fn nesting_depth_is_4_and_the_arities_are_the_parsers() {
    assert_eq!(MAX_FT_DEPTH, 4);
    // 32 fields accepted, 33 refused (the parser's MAX_FIELDS, existing).
    let rec = |n: usize| {
        let fs: Vec<String> = (0..n).map(|i| format!("f{i}: Bool")).collect();
        state_doc(&format!("  record Big({})\n", fs.join(", ")), "Big")
    };
    assert!(outcome(&rec(32)).is_ok());
    assert!(outcome(&rec(33)).is_err());
    // An 8-tuple accepted, a 9-tuple refused.
    let tup = |n: usize| {
        let ts = vec!["Bool"; n].join(", ");
        state_doc(&format!("  model P = ({ts})\n"), "P")
    };
    assert!(outcome(&tup(8)).is_ok());
    assert!(outcome(&tup(9)).is_err());
}

// ── 3. canonical paths and the identifier of a leaf ─────────────────────────

/// A state of one leaf at the end of a path of three names of the given lengths.
fn path_doc(a: usize, b: usize, c: usize) -> String {
    let (a, b, c) = ("a".repeat(a), "b".repeat(b), "c".repeat(c));
    state_doc(
        &format!("  record L3({c}: Bool)\n  record L2({b}: L3)\n  record L1({a}: L2)\n"),
        "L1",
    )
}

#[test]
fn a_canonical_path_and_the_identifier_built_from_it_are_bounded_at_256_bytes() {
    assert_eq!(MAX_PATH_BYTES, 256);
    // The path is `a.b.c`: 3 names and 2 dots.  The adapter's identifier is
    // `f<index>_<path>`, 3 bytes more for leaf 0.
    // path 253: identifier 256 -- at the limit.
    let m = outcome(&path_doc(84, 84, 83)).expect("path 253");
    assert_eq!(m.machines["M"].state_layout[0].path.len(), 253);
    // path 254: the identifier is 257 bytes, one past.
    let e = outcome(&path_doc(84, 84, 84)).unwrap_err();
    assert_eq!(e.0, "W0817");
    assert!(e.1.contains("identifier for leaf"), "{}", e.1);
    // path 257 (127 + 127 + 1 + 2 dots... use 128, 127, 1): over the path limit itself.
    let e = outcome(&path_doc(128, 128, 1)).unwrap_err();
    assert_eq!(e.0, "W0817");
    assert!(
        e.1.contains("canonical leaf path of 259 bytes is over 256"),
        "{}",
        e.1
    );
}

// ── 4. hostile input (VER04y 14, the checker's part) ────────────────────────

#[test]
fn a_shared_dag_of_a_million_leaves_is_refused_by_the_early_exit() {
    // 32 fields, each of a record of 32 fields, four levels: 32^4 leaf bits named by
    // a few lines of source.  W0817 before any layout is built.
    let fields = |ty: &str| {
        (0..32)
            .map(|i| format!("f{i}: {ty}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let types = format!(
        "  record R0({})\n  record R1({})\n  record R2({})\n  record R3({})\n",
        fields("Bool"),
        fields("R0"),
        fields("R1"),
        fields("R2")
    );
    for state in ["R1", "R2", "R3"] {
        let e = err_of(&state_doc(&types, state));
        assert_eq!(e.code, D::W0817, "{state}");
    }
    // Even at the ceilings (R1 is exactly 1024 bits and fits).
    assert!(check_with(&state_doc(&types, "R1"), MachineLimits::ceilings()).is_ok());
    assert_eq!(
        check_with(&state_doc(&types, "R2"), MachineLimits::ceilings())
            .unwrap_err()
            .code,
        D::W0817
    );
}

#[test]
fn a_long_chain_of_nested_records_is_a_diagnostic_not_a_stack_overflow() {
    for n in [6usize, 40, 1000] {
        let mut types = String::from("  record N0(a: Bool)\n");
        for i in 1..n {
            types.push_str(&format!("  record N{i}(a: N{})\n", i - 1));
        }
        let state = format!("N{}", n - 1);
        let code = outcome(&state_doc(&types, &state)).unwrap_err().0;
        // Depth 5 and over is W0817; a chain longer than the checker's own recursion
        // budget is stopped by that budget first (W0602).  Never a panic.
        assert!(code == "W0817" || code == "W0602", "{n}: {code}");
    }
}

#[test]
fn a_record_measured_shallow_first_is_still_refused_when_it_is_used_too_deep() {
    // The measure of a record is memoised by name, and a memoised measure does not
    // know the level it is reached at.  Here `R5` is first measured at level 1 (field
    // `a` of `R1`), then reached again at level 4 through `b: R2 -> R3 -> R4 -> R5`,
    // which makes the root five levels deep.  On a cold walk the depth guard refuses
    // it; the memo hit must refuse it too, or the leaves below level 4 are dropped
    // from the flat layout and the completeness rule of `refines` is checked against
    // a truncated state (a refusal that silently became an accept).
    let types = "  record R5(x: Bits<4>)\n  record R4(a: R5)\n  record R3(a: R4)\n  record R2(a: R3)\n  record R1(a: R5, b: R2)\n";
    let e = outcome(&state_doc(types, "R1")).unwrap_err();
    assert_eq!(e.0, "W0817", "{}", e.1);
    assert!(e.1.contains("nesting deeper than 4 levels"), "{}", e.1);
    // The same nest in the other field order (deep use first) is refused the same way.
    let other = types.replace("record R1(a: R5, b: R2)", "record R1(b: R2, a: R5)");
    assert_eq!(outcome(&state_doc(&other, "R1")).unwrap_err().0, "W0817");
    // At the limit: one level less (`R1(a: R5, b: R3)`, root depth 4) still checks, and
    // its layout holds every leaf, the deep one included.
    let ok = types.replace("record R1(a: R5, b: R2)", "record R1(a: R5, b: R3)");
    let m = outcome(&state_doc(&ok, "R1")).expect("depth 4");
    let paths: Vec<&str> = m.machines["M"]
        .state_layout
        .iter()
        .map(|l| l.path.as_str())
        .collect();
    assert_eq!(paths, ["a.x", "b.a.a.x"]);
}

#[test]
fn a_record_memoised_by_one_machine_is_measured_again_at_another_machines_depth() {
    // The memo is shared by every machine of the document: `R5` checked as machine
    // `A`'s whole state (level 0) must not let machine `B` nest it five deep.
    let src = format!(
        "{HDR}  record R5(x: Bits<4>)\n  record R4(a: R5)\n  record R3(a: R4)\n  record R2(a: R3)\n  record R1(a: R2)\n  record I(x: Bits<4>)\n  model a_init(s: R5) -> Bool = true\n  model a_step(s: R5, e: I) -> R5 = s\n  model b_init(s: R1) -> Bool = true\n  model b_step(s: R1, e: I) -> R1 = s\n  machine A:\n    state R5\n    inputs I\n    init a_init\n    step a_step\n  machine B:\n    state R1\n    inputs I\n    init b_init\n    step b_step\n"
    );
    let e = outcome(&src).unwrap_err();
    assert_eq!(e.0, "W0817", "{}", e.1);
}

#[test]
fn a_huge_control_row_is_refused_not_scanned_for_ever() {
    let paths: Vec<String> = (0..1000).map(|i| format!("nope{i}")).collect();
    let doc = format!(
        "{}  refines big:\n    control {}\n",
        steps_doc(1).split("  refines c:").next().unwrap(),
        paths.join(" ")
    );
    // No impl row: the first rule broken is the missing row, W0816, at once.
    assert_eq!(outcome(&doc).unwrap_err().0, "W0816");
    let with_rows = format!(
        "{}  refines big:\n    impl A\n    spec B\n    abs id_abs\n    steps 1\n    control {}\n",
        steps_doc(1).split("  refines c:").next().unwrap(),
        paths.join(" ")
    );
    let e = outcome(&with_rows).unwrap_err();
    assert_eq!(e.0, "W0816");
    assert!(e.1.contains("names no leaf"), "{}", e.1);
}

#[test]
fn a_cycle_through_abs_is_the_existing_model_cycle_diagnostic() {
    // `abs` may not call a model, so the only cycle a claim can reach is one the
    // model pass already refuses (W0203), before any machine rule is read.
    let base = steps_doc(1);
    let base = base.split("  model id_abs").next().unwrap().to_string();
    let selfcall = format!("{base}  model id_abs(s: AccState) -> AccState = id_abs(s)\n  refines c:\n    impl A\n    spec B\n    abs id_abs\n    steps 1\n");
    assert_eq!(outcome(&selfcall).unwrap_err().0, "W0203");
    let mutual = format!("{base}  model id_abs(s: AccState) -> AccState = other(s)\n  model other(s: AccState) -> AccState = id_abs(s)\n  refines c:\n    impl A\n    spec B\n    abs id_abs\n    steps 1\n");
    assert_eq!(outcome(&mutual).unwrap_err().0, "W0203");
    // And a call of any model from abs is refused as not wiring.
    let call = format!("{base}  model helper(s: AccState) -> AccState = s\n  model id_abs(s: AccState) -> AccState = helper(s)\n  refines c:\n    impl A\n    spec B\n    abs id_abs\n    steps 1\n");
    let e = outcome(&call).unwrap_err();
    assert_eq!(e.0, "W0816");
    assert!(e.1.contains("the call of model `helper`"), "{}", e.1);
}

#[test]
fn a_hand_built_abs_nested_past_the_wire_budget_is_a_diagnostic() {
    // The parser bounds a body's depth, so build one by hand: 300 pairs of parentheses
    // around `s`, with the model pass's depth budget lifted to let it through.  The
    // abstract evaluation has its own bound (256) and says so (W0602).
    use coding_adventures_warrant_grammar::parser::{Declaration, Expression};
    let src = steps_doc(1);
    let handle = std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(move || {
            with_file(&src, |file| {
                let mut file = file.clone();
                for d in &mut file.declarations {
                    if let Declaration::Model(m) = d {
                        if m.name == "id_abs" {
                            let mut body = m.body.take().unwrap();
                            for _ in 0..300 {
                                body = Expression::Grouped {
                                    inner: Box::new(body),
                                    span: (0, 0),
                                };
                            }
                            m.body = Some(body);
                        }
                    }
                }
                let limits = CheckerLimits {
                    max_work: 10_000_000,
                    max_depth: 100_000,
                };
                let r = check_hardware_with_machine_limits(&file, limits, MachineLimits::default());
                // The deep body is dropped on this big stack too.
                r.map(|_| ()).map_err(|e| e.code)
            })
        })
        .unwrap();
    let r = handle.join().expect("no stack overflow").expect("parses");
    assert_eq!(r, Err(D::W0602));
}

// ── 5. nothing is evaluated ────────────────────────────────────────────────

/// A model whose evaluation cannot succeed: it asks for forty lists of 60,000
/// elements, far over the evaluator's work budget.  It type-checks as `Bool`.
fn bomb() -> String {
    let term = "len(range(60000))";
    let sum = vec![term; 40].join(" + ");
    format!("  model bomb() -> Bool = ({sum}) > 0\n")
}

#[test]
fn no_model_body_is_evaluated_by_the_checker() {
    // Every model a machine and a claim name carries the bomb: init, step, inv, out,
    // boundary, ext, done and obs (abs is wiring and holds none).
    let src = format!(
        "warrant t v1 profile machine
  record AccState(acc: Bits<4>, cy: Bool)
  record AccIn(add: Bool, b: Bits<4>)
{b}  model acc_init(s: AccState) -> Bool = bomb()
  model acc_step(s: AccState, e: AccIn) -> AccState = if bomb() then s else s
  model acc_inv(s: AccState) -> Bool = bomb()
  model acc_out(s: AccState) -> AccIn = if bomb() then AccIn(true, s.acc) else AccIn(false, s.acc)
  machine A:
    state AccState
    inputs AccIn
    init acc_init
    step acc_step
    inv acc_inv
    out acc_out
  machine B:
    state AccState
    inputs AccIn
    init acc_init
    step acc_step
  model id_abs(s: AccState) -> AccState = s
  model bnd(s: AccState) -> Bool = bomb()
  model ext1(i1: AccIn) -> AccIn = if bomb() then i1 else i1
  model done1(a: AccState, i1: AccIn) -> Bool = bomb()
  model obs1(a: AccState) -> AccIn = if bomb() then AccIn(true, a.acc) else AccIn(false, a.acc)
  refines c:
    impl A
    spec B
    abs id_abs
    steps 1
    boundary bnd
    inv acc_inv
    ext 1 ext1
    done 1 done1
    obs 1 obs1
",
        b = bomb()
    );
    let start = std::time::Instant::now();
    let m = outcome(&src).expect("a machine whose models cannot be evaluated still checks");
    assert!(
        start.elapsed().as_secs() < 5,
        "the checker must not run the bodies"
    );
    assert!(m.machines.contains_key("A") && m.refinements.contains_key("c"));

    // The same model, evaluated, fails: so a checker that evaluated would not pass.
    let hw = format!(
        "warrant t v1 profile hardware\n{}  example e:\n    bomb()\n",
        bomb()
    );
    let evaluated = with_file(&hw, |file| {
        run_hardware_examples(file, CodegenLimits::default())
    })
    .expect("parses");
    assert!(
        evaluated.is_err(),
        "evaluating the bomb must fail (work budget), not pass: {evaluated:?}"
    );
}

#[test]
fn set_is_checked_but_not_evaluated_before_slice_4() {
    // The evaluator reads `set` in slice 4; until then a document that evaluates it
    // is refused, never quietly passed.
    let hw = "warrant t v1 profile hardware
  record Acc(acc: Bits<4>, cy: Bool)
  example e:
    set<acc>(Acc(bits<4>(1), true), bits<4>(2)) == Acc(bits<4>(2), true)
";
    assert!(with_file(hw, |f| check_hardware(f).is_ok()).unwrap());
    let r = with_file(hw, |f| run_hardware_examples(f, CodegenLimits::default())).unwrap();
    assert!(r.is_err(), "{r:?}");
}

// ── 6. what is handed on to the later slices ────────────────────────────────

#[test]
fn the_accumulator_machine_is_checked_into_layouts() {
    let m = outcome(&fixture("pos-machine-all-six-rows")).unwrap();
    let a = &m.machines["M"];
    assert_eq!((a.init.as_str(), a.step.as_str()), ("s_init", "s_step"));
    assert_eq!(a.inv.as_deref(), Some("s_inv"));
    assert_eq!(a.out_model.as_deref(), Some("s_out"));
    assert_eq!(a.state, Type::Adt("S".into()));
    assert_eq!(a.out, Some(Type::Bits(4)));
    let rows = |l: &[coding_adventures_warrant_grammar::checker::FlatLeaf]| {
        l.iter()
            .map(|x| (x.path.clone(), x.width, x.offset))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        rows(&a.state_layout),
        [("a".to_string(), 4, 0), ("c".to_string(), 1, 4)]
    );
    assert_eq!(rows(&a.input_layout), [("x".to_string(), 4, 0)]);
    // A bare `Bits<4>` out is one leaf with the empty path.
    assert_eq!(rows(&a.out_layout), [(String::new(), 4, 0)]);
}

#[test]
fn nested_records_and_tuples_flatten_depth_first_first_field_lowest() {
    let src = state_doc(
        "  record Acc(acc: Bits<4>, cy: Bool)\n  record Pair(lo: Acc, hi: Acc)\n  record Mix(p: Pair, t: (Bits<2>, (Bool, Bits<3>)))\n",
        "Mix",
    );
    let m = outcome(&src).unwrap();
    let got: Vec<(String, u32, u32)> = m.machines["M"]
        .state_layout
        .iter()
        .map(|l| (l.path.clone(), l.width, l.offset))
        .collect();
    let want: Vec<(String, u32, u32)> = [
        ("p.lo.acc", 4, 0),
        ("p.lo.cy", 1, 4),
        ("p.hi.acc", 4, 5),
        ("p.hi.cy", 1, 9),
        ("t.0", 2, 10),
        ("t.1.0", 1, 12),
        ("t.1.1", 3, 13),
    ]
    .iter()
    .map(|(p, w, o)| (p.to_string(), *w, *o))
    .collect();
    assert_eq!(got, want);
}

#[test]
fn the_two_clock_claim_is_checked_into_its_wiring_and_rows() {
    let m = outcome(&fixture("pos-refines-two-clock")).unwrap();
    let r = &m.refinements["acc_two_clock"];
    assert_eq!(
        (r.impl_machine.as_str(), r.spec_machine.as_str()),
        ("AccCarry2", "AccCarry")
    );
    assert_eq!(r.steps, 2);
    assert_eq!(r.abs, "acc2_abs");
    assert_eq!(r.boundary.as_deref(), Some("not_phase"));
    assert_eq!(r.inv, None);
    assert_eq!(r.control, ["phase", "lo", "c2", "hib"]);
    assert_eq!(r.ext.values().collect::<Vec<_>>(), ["ext1", "ext2"]);
    assert_eq!(r.done[&2], "always2");
    assert_eq!(r.obs[&1], "obs1");
    // abs is `AccState(s.acc, s.cy)`: acc is impl bits 0..3, cy is impl bit 4.
    assert_eq!(r.abs_map, [0, 1, 2, 3, 4]);
}

#[test]
fn a_rotation_by_extract_and_concat_maps_bit_for_bit() {
    let m = outcome(&fixture("pos-abs-rotation-by-concat-extract")).unwrap();
    // concat(extract<1,0>(acc), extract<3,2>(acc)): the low half of the result is
    // acc[3:2], the high half acc[1:0].
    assert_eq!(m.refinements["acc_two_clock"].abs_map, [2, 3, 0, 1, 4]);
}

#[test]
fn the_ingot4_top_claim_sketch_checks_at_120_and_129_bits() {
    let m = outcome(&fixture("pos-ingot4-top-claim-sketch")).unwrap();
    let isa = &m.machines["Ingot4Isa"];
    let uarch = &m.machines["Ingot4Uarch"];
    let bits = |l: &[coding_adventures_warrant_grammar::checker::FlatLeaf]| {
        l.iter().map(|x| x.width).sum::<u32>()
    };
    assert_eq!(isa.state_layout.len(), 24);
    assert_eq!(bits(&isa.state_layout), 120);
    assert_eq!(uarch.state_layout.len(), 26);
    assert_eq!(bits(&uarch.state_layout), 129);
    assert_eq!(bits(&uarch.input_layout), 9);
    assert_eq!(bits(&uarch.out_layout), 15);
    let r = &m.refinements["step"];
    assert_eq!(r.steps, 2);
    assert_eq!(r.control, ["phase", "ir"]);
    assert_eq!(r.abs_map.len(), 120);
    // The stack rotation: spec stack0 (flat 81..92) comes from e1, stack1 from e2,
    // stack2 from e0 (VER04y 11.3).
    let off = |l: &[coding_adventures_warrant_grammar::checker::FlatLeaf], p: &str| {
        l.iter().find(|x| x.path == p).unwrap().offset
    };
    for (spec, imp) in [("stack0", "e1"), ("stack1", "e2"), ("stack2", "e0")] {
        let (s, i) = (off(&isa.state_layout, spec), off(&uarch.state_layout, imp));
        assert_eq!(r.abs_map[s as usize], i, "{spec} <- {imp}");
        assert_eq!(r.abs_map[s as usize + 11], i + 11);
    }
    // Check it against the whole machine at once: the map is injective.
    let mut seen = std::collections::BTreeSet::new();
    assert!(r.abs_map.iter().all(|b| seen.insert(*b)));
}

// ── 7. profile edges ───────────────────────────────────────────────────────

#[test]
fn a_document_with_no_machines_has_empty_maps_and_a_hardware_document_ignores_the_words() {
    let m = outcome("warrant t v1 profile machine\n  model f(a: Bool) -> Bool = a\n").unwrap();
    assert!(m.machines.is_empty() && m.refinements.is_empty());
    let m = outcome("warrant t v1 profile hardware\n  model f(a: Bool) -> Bool = a\n").unwrap();
    assert!(m.machines.is_empty() && m.refinements.is_empty());
}

#[test]
fn a_hand_built_machine_in_a_hardware_ast_is_w0814_not_checked() {
    // The parser refuses `machine` in `profile hardware` (W0814); an AST relabelled
    // after parsing is refused by the checker with the same code.
    let src = fixture("pos-machine-all-six-rows");
    with_file(&src, |file| {
        let mut f = file.clone();
        f.profile = Profile::Hardware;
        let e = check_hardware(&f).unwrap_err();
        assert_eq!(e.code, D::W0814);
        assert!(
            e.to_string().contains("construct needs `profile machine`"),
            "{e}"
        );
        f.profile = Profile::Pure;
        assert_eq!(check_warrant(&f).unwrap_err().code, D::W0814);
        f.profile = Profile::Algorithm;
        assert_eq!(check_warrant(&f).unwrap_err().code, D::W0814);
    })
    .unwrap();
    let refines = fixture("pos-refines-two-clock");
    with_file(&refines, |file| {
        let mut f = file.clone();
        // Drop the machines so that the first declaration the checker meets is the claim.
        f.declarations.retain(|d| {
            !matches!(
                d,
                coding_adventures_warrant_grammar::parser::Declaration::Machine(_)
            )
        });
        f.profile = Profile::Hardware;
        assert_eq!(check_hardware(&f).unwrap_err().code, D::W0814);
    })
    .unwrap();
}

#[test]
fn the_new_diagnostics_print_their_code_and_whole_message() {
    let e = err_of(&fixture("neg-w0817-field-nat"));
    assert_eq!(e.code, D::W0817);
    assert_eq!(D::W0817.to_string(), "W0817");
    assert!(matches!(e.kind, K::MachineRule(_)));
    assert!(
        e.to_string()
            .starts_with("W0817: the state type: `Nat` is not a hardware value"),
        "{e}"
    );
    let e = err_of(&fixture("neg-w0815-missing-step"));
    assert_eq!(
        e.to_string(),
        "W0815: machine `M` is missing its `step` row"
    );
    let e = err_of(&fixture("neg-w0816-missing-impl"));
    assert_eq!(
        e.to_string(),
        "W0816: claim `acc_two_clock` is missing its `impl` row"
    );
}

#[test]
fn set_is_ordinary_outside_the_hardware_family() {
    // Reserved only in `profile hardware` and `profile machine` (VER04w 3.6 pattern).
    for header in ["warrant t v1", "warrant t v1 profile algorithm"] {
        let src = format!("{header}\n  model set(a: Bool) -> Bool = a\n");
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        check_warrant(&file).unwrap_or_else(|e| panic!("{header}: {e}"));
    }
    // A hand-built hardware AST naming a model `set` is refused by the checker too.
    let pure = "warrant t v1\n  model set(a: Bool) -> Bool = a\n";
    let doc = SourceDocument::admit(pure.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let mut file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
    for profile in [Profile::Hardware, Profile::Machine] {
        file.profile = profile;
        let e = check_hardware(&file).unwrap_err();
        assert_eq!(e.code, D::W0810, "{profile:?}");
    }
}

#[test]
fn no_label_or_message_of_the_slice_uses_a_forbidden_word() {
    // VER04y 7.5: never `proved` or `verified`.  The messages of this slice are read
    // out of the whole corpus.
    let mut seen = 0;
    for entry in std::fs::read_dir(corpus_dir()).unwrap().flatten() {
        let src = std::fs::read_to_string(entry.path()).unwrap();
        if let Err((_, text)) = outcome(&src) {
            seen += 1;
            for word in ["proved", "verified", "certified", "silicon", "fabricated"] {
                assert!(!text.contains(word), "{text}");
            }
        }
    }
    assert!(seen > 100);
}

// ── 7. alias blow-up (hostile input; reachable from the machine checker) ────────

/// `n` aliases, each an 8-tuple of the one before: expanded, `A{n-1}` has `8^(n-1)`
/// leaves, but the text is linear.  `profile` is `hardware` or `machine`; the last alias is
/// then used as a model's parameter type so the checker must resolve it.
fn alias_chain(profile: &str, n: usize) -> String {
    let mut s = format!("warrant t v1 profile {profile}\n  model A0 = Bits<1>\n");
    for i in 1..n {
        let p = format!("A{}", i - 1);
        let elems = [p.as_str(); 8].join(", ");
        s.push_str(&format!("  model A{i} = ({elems})\n"));
    }
    s.push_str(&format!("  model use_it(a: A{}) -> Bool = true\n", n - 1));
    s
}

#[test]
fn a_chain_of_eight_tuple_aliases_is_bounded_in_time_and_memory() {
    // Not a spec row: the pre-existing `resolve_type` clones alias trees, and the
    // exponential expansion is a hostile input to any checker entry point.
    for profile in ["hardware", "machine"] {
        for n in [2usize, 6, 7, 8, 9, 10, 15, 20] {
            let src = alias_chain(profile, n);
            let start = std::time::Instant::now();
            let got = outcome(&src);
            let took = start.elapsed();
            eprintln!(
                "alias chain {profile} n={n}: {took:?} {:?}",
                got.as_ref().map(|_| "ok").map_err(|e| &e.0)
            );
            assert!(took.as_secs() < 5, "{profile} n={n} took {took:?}");
            // The alias cycle walk charges one unit of work per visit, so the 8^n expansion
            // meets the default 1,000,000-unit budget (W0602) before any tree that large is
            // cloned: 7 levels check (the limit), 8 and deeper are refused, never an out-of-memory.
            if n <= 7 {
                got.expect("a chain up to 7 levels checks");
            } else {
                assert_eq!(got.unwrap_err().0, "W0602", "{profile} n={n}");
            }
        }
    }
}

// ── 8. review fixes ─────────────────────────────────────────────────────────

/// A machine with a one-nibble `inputs` type and an `out` record of `n` 16-bit fields
/// (plus a Bool when `extra`), so only the `out` limit can fire.
fn out_doc(n: usize, extra: bool) -> String {
    let mut fields: Vec<String> = (0..n).map(|i| format!("f{i}: Bits<16>")).collect();
    let mut args: Vec<String> = (0..n).map(|_| "bits<16>(0)".to_string()).collect();
    if extra {
        fields.push("z: Bool".to_string());
        args.push("false".to_string());
    }
    format!(
        "{HDR}  record Wide({})\n  record S(a: Bits<4>)\n  record I(x: Bits<4>)\n  model s_init(s: S) -> Bool = true\n  model s_step(s: S, e: I) -> S = s\n  model s_out(s: S) -> Wide = Wide({})\n  machine M:\n    state S\n    inputs I\n    init s_init\n    step s_step\n    out s_out\n",
        fields.join(", "),
        args.join(", ")
    )
}

#[test]
fn the_out_leaf_bit_limit_is_pinned_on_its_own_64_65_128_129() {
    // VER04y 9 `max_io_bits` for the `out` row (4.3), with a small `inputs` type so the
    // inputs check cannot fire first.
    let d = MachineLimits::default();
    assert!(check_with(&out_doc(4, false), d).is_ok(), "64 bits");
    let e = check_with(&out_doc(4, true), d).unwrap_err();
    assert_eq!(e.code, D::W0817, "65 bits: {e}");
    let m = e.to_string();
    assert!(m.contains("the result of `s_out`"), "{m}");
    assert!(m.contains("65 leaf bits is over the limit of 64"), "{m}");
    let c = MachineLimits::ceilings();
    assert!(check_with(&out_doc(8, false), c).is_ok(), "128 bits");
    let e = check_with(&out_doc(8, true), c).unwrap_err();
    assert_eq!(e.code, D::W0817, "129 bits: {e}");
    assert!(
        e.to_string()
            .contains("129 leaf bits is over the limit of 128"),
        "{e}"
    );
}

#[test]
fn bad_machine_limits_are_refused_before_the_declaration_walk() {
    // VER04y 9: "a limit above its ceiling is refused before anything is read".  The
    // AST is relabelled `profile hardware` while it holds a machine, which the walk
    // refuses (W0814); with a bad limit the limit must be reported first, which it
    // would not be if the walk ran first.
    let src = fixture("pos-machine-all-six-rows");
    with_file(&src, |file| {
        let mut f = file.clone();
        f.profile = Profile::Hardware;
        let bad = MachineLimits {
            max_steps: 9,
            ..MachineLimits::default()
        };
        let walk = check_hardware(&f).unwrap_err();
        assert_eq!(walk.code, D::W0814, "the walk alone refuses it");
        let e = check_hardware_with_machine_limits(&f, CheckerLimits::default(), bad).unwrap_err();
        assert_eq!(e.code, D::W0602, "{e}");
    })
    .unwrap();
}

#[test]
fn debug_output_names_the_machine_maps_only_when_they_are_not_empty() {
    // The repository pins a hash of the `{:?}` text of its v0 documents
    // (tests/v0_compat.rs), so a document with no machine prints as it always did.
    let plain = outcome("warrant t v1 profile hardware\n  model f(a: Bool) -> Bool = a\n").unwrap();
    let text = format!("{plain:?}");
    assert!(text.ends_with("claims: [] }"), "{text}");
    assert!(!text.contains("machines"), "{text}");
    let with = outcome(&fixture("pos-refines-two-clock")).unwrap();
    let text = format!("{with:?}");
    assert!(text.contains("machines: {"), "machines printed");
    assert!(text.contains("refinements: {"), "refinements printed");
}
