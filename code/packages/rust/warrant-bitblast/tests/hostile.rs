//! VER04w slice 5, section 13.4: hostile and fuzz tests.
//!
//! This file runs under `cargo test` AND under `cargo test --release` (BUILD does
//! both): a width guard that is a `debug_assert!` disappears in release, and the
//! panics of `bit-blaster` and the preconditions of the `Backend` must be unreachable
//! from any source text in both.
//!
//! ```text
//!   front_end_*      types, static arguments, narrowing, width traps, each with its code
//!   resources_*      depth, AND gates, input bits, the wiring-only fan-out chain, call depth
//!   panics_*         no source text reaches a panic, through BOTH backends
//!   fuzz_*           byte-level mutation of the fixtures, 10,000 iterations, seeded
//! ```

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Instant;

use bit_blaster::bv::BitVec;
use warrant_bitblast::{
    blast_model, lower, lower_flat, AigBackend, Backend, BlastCode, BlastError, BlastErrorKind, BlastLimits,
    LowerLimits,
};

mod support;
use support::backends::WiringOnly;
use support::doc::{hw, repo_root, with_checked, with_checked_limits, with_doc, with_parsed};
use support::rng::Rng;

// ===================================================================== front end ====

/// A model line in a hardware document, refused by the front end with `code`.
fn refused(line: &str, code: &str) {
    let src = hw(&[line]);
    match with_doc(&src, |_, _| ()) {
        Ok(()) => panic!("{line}: expected {code}, the front end accepted it"),
        Err(e) => assert_eq!(e.code(), code, "{line}: {e:?}"),
    }
}

#[test]
fn front_end_types_each_with_its_code() {
    // a written width outside 1..=16, a name, or no argument: W0811
    for line in [
        "model f(a: Bits<0>) -> Bool = true",
        "model f(a: Bits<17>) -> Bool = true",
        "model f(a: Bits<32>) -> Bool = true",
        "model f(a: Bits<64>) -> Bool = true",
        "model f(a: Bits<N>) -> Bool = true",
        "model f(a: Bits) -> Bool = true",
    ] {
        refused(line, "W0811");
    }
    // a malformed generic is the existing parse error
    for line in [
        "model f(a: Bits<>) -> Bool = true",
        "model f(a: Bits<-1>) -> Bool = true",
        "model f(a: Bits<18446744073709551616>) -> Bool = true",
        "model f(a: Bits<4) -> Bool = true",
        "model f(a: Bits<4,4>) -> Bool = true",
        "model f(a: Bits<Bits<4>>) -> Bool = true",
    ] {
        refused(line, "W0001");
    }
    // the profile gate runs first: Bits<17> without `profile hardware` is W0808
    let pure = "warrant m v1\n  model f(a: Bits<17>) -> Bool = true\n";
    let doc = coding_adventures_warrant_grammar::source::SourceDocument::admit(
        pure.as_bytes(),
        coding_adventures_warrant_grammar::source::SourceLimits::default(),
    )
    .unwrap();
    let layout = coding_adventures_warrant_grammar::layout::capture_layout(
        &doc,
        coding_adventures_warrant_grammar::layout::LayoutLimits::default(),
    )
    .unwrap();
    let err = coding_adventures_warrant_grammar::parser::parse_document(
        &layout,
        &doc,
        coding_adventures_warrant_grammar::parser::ParserLimits::default(),
    )
    .expect_err("Bits<17> without the profile");
    assert_eq!(err.code(), "W0808");
}

#[test]
fn front_end_static_arguments_each_with_its_code() {
    for (line, code) in [
        ("model f(a: Bits<8>) -> Bits<3> = extract<3,5>(a)", "W0301"),
        ("model f(a: Bits<8>) -> Bits<16> = extract<16,0>(a)", "W0811"),
        ("model f(a: Bits<8>) -> Bits<4> = extract<99999999999999999999,0>(a)", "W0001"),
        ("model f(a: Bits<4>) -> Bits<3> = zext<3>(a)", "W0301"),
        ("model f(a: Bits<4>) -> Bits<17> = zext<17>(a)", "W0811"),
        ("model f(a: Bits<4>) -> Bits<17> = sext<17>(a)", "W0811"),
        ("model f(x: Bool) -> Bits<16> = bits<16>(65536)", "W0301"),
        ("model f(x: Bool) -> Bits<4> = bits<4>(16)", "W0301"),
        ("model f(x: Bits<4>) -> Bits<4> = bits<4>(x)", "W0301"),
        ("model f(a: Bits<4>, n: Nat) -> Bits<4> = shl(a, n)", "W0811"),
        ("model f(a: Bits<4>, i: Nat) -> Bool = bit(a, i)", "W0811"),
    ] {
        refused(line, code);
    }
}

#[test]
fn front_end_narrowing_would_wrap_with_as_and_is_refused_instead() {
    // each of these would wrap to a valid value if narrowed with `as` before the check
    for (line, code) in [
        ("model f(a: Bits<4294967297>) -> Bool = true", "W0811"),
        ("model f(a: Bits<4>) -> Bits<16> = zext<4294967312>(a)", "W0811"),
        ("model f(a: Bits<4>) -> Bits<16> = sext<4294967312>(a)", "W0811"),
        ("model f(a: Bits<4>) -> Bits<4> = to_bits<4294967297>(19)", "W0811"),
        ("model f(a: Bits<8>) -> Bits<4> = extract<4294967299,0>(a)", "W0811"),
        ("model f(x: Bool) -> Bits<4> = bits<4>(4294967296)", "W0301"),
        ("model f(x: Bool) -> Bits<16> = bits<16>(4294967297)", "W0301"),
    ] {
        refused(line, code);
    }
}

#[test]
fn front_end_width_traps() {
    for line in [
        "model f(a: Bits<9>, b: Bits<8>) -> Bits<16> = concat(a, b)",
        "model f(a: Bits<4>, b: Bits<8>) -> Bits<4> = a + b",
        "model f(a: Bits<4>, b: Bits<8>) -> Bool = a == b",
        "model f(c: Bool, a: Bits<4>, b: Bits<8>) -> Bits<4> = if c then a else b",
    ] {
        refused(line, "W0301");
    }
}

/// The traps that ARE accepted (a count of `4294967296` or `2^64 - 1`, a count of 32 at
/// `N = 16`) must lower to the right circuit: every count of `N` or more is zero.
#[test]
fn width_traps_that_are_accepted_blast_to_the_right_answer() {
    fn zero(_: u32) -> u32 {
        0
    }
    fn sign_fill(a: u32) -> u32 {
        if a >= 8 {
            15
        } else {
            0
        }
    }
    type Case = (u32, &'static str, fn(u32) -> u32);
    let cases: [Case; 10] = [
        (4, "model f(a: Bits<4>) -> Bits<4> = shl(a, 4294967296)", zero),
        (4, "model f(a: Bits<4>) -> Bits<4> = shl(a, 18446744073709551615)", zero),
        (4, "model f(a: Bits<4>) -> Bits<4> = shr(a, 4294967296)", zero),
        (4, "model f(a: Bits<4>) -> Bits<4> = shr(a, 18446744073709551615)", zero),
        (4, "model f(a: Bits<4>) -> Bool = bit(a, 4294967296)", zero),
        (4, "model f(a: Bits<4>) -> Bool = bit(a, 18446744073709551615)", zero),
        (16, "model f(a: Bits<16>) -> Bits<16> = shl(a, 32)", zero),
        (16, "model f(a: Bits<16>) -> Bits<16> = shr(a, 32)", zero),
        // sar by a huge count: all sign bits
        (4, "model f(a: Bits<4>) -> Bits<4> = sar(a, 4294967296)", sign_fill),
        (4, "model f(a: Bits<4>) -> Bits<4> = sar(a, 18446744073709551615)", sign_fill),
    ];
    for (n, text, f) in cases {
        let src = hw(&[text]);
        let b = with_checked(&src, |file, checked| {
            blast_model(file, checked, "f", BlastLimits::default())
        })
        .unwrap_or_else(|e| panic!("{text}: {e}"));
        for a in 0..(1u32 << n).min(1 << 12) {
            assert_eq!(b.evaluate(&[a]), Some(vec![f(a)]), "{text} on {a}");
        }
    }
}

// ===================================================================== resources ====

fn limits_depth(n: u32) -> BlastLimits {
    BlastLimits { max_depth: n, ..BlastLimits::default() }
}

fn blast(src: &str, model: &str, limits: BlastLimits) -> Result<warrant_bitblast::Blasted, BlastError> {
    with_checked(src, |file, checked| blast_model(file, checked, model, limits))
}

#[test]
fn resources_nesting_to_the_depth_limit_and_one_past() {
    // `bit_not(bit_not(... a ...))`, k deep.  Each level is one Reference node and its
    // argument is the next, so the depth needed is k + 1 (the body node is the first).
    let nest = |k: usize| {
        let mut e = String::from("a");
        for _ in 0..k {
            e = format!("bit_not({e})");
        }
        hw(&[&format!("model f(a: Bits<4>) -> Bits<4> = {e}")])
    };
    // Nested text costs the parser about two of its own levels per nesting, so a nesting
    // of 64 cannot be written as one expression; an explicit smaller limit exercises the
    // counter on nesting here, and the call-chain tests below reach the DEFAULT limit of
    // 64 through the front end as it ships (a 65-model chain).
    let blast = |src: &str, model: &str, limits: BlastLimits| {
        with_checked_limits(src, 1024, |file, checked| blast_model(file, checked, model, limits))
            .expect("front end")
    };
    // find the deepest nesting that lowers, under an explicit limit of 12
    let ok = (1..40).take_while(|k| blast(&nest(*k), "f", limits_depth(12)).is_ok()).last().unwrap();
    let err = blast(&nest(ok + 1), "f", limits_depth(12)).unwrap_err();
    assert_eq!(err.code, BlastCode::W0813);
    assert_eq!(err.budget_detail(), Some("lowering depth"));
    // `a` is one more node than the calls, so k calls need k + 1 levels: 11 calls fit in 12
    assert_eq!(ok + 1, 12, "the depth counter charges every node, the leaf included");
    // and under the default limit of 64, the deepest nesting the front end admits either
    // lowers or is refused for depth; it never panics and is never refused otherwise
    let deepest = (1..100)
        .take_while(|k| with_checked_limits(&nest(*k), 1024, |_, _| ()).is_ok())
        .last()
        .unwrap();
    match with_checked_limits(&nest(deepest), 1024, |file, checked| {
        blast_model(file, checked, "f", BlastLimits::default())
    })
    .expect("front end")
    {
        Ok(_) => assert!(deepest < 64, "a nesting of {deepest} must exceed the depth limit"),
        Err(e) => assert_eq!(e.budget_detail(), Some("lowering depth"), "{e}"),
    }
}

#[test]
fn resources_an_adder_tree_that_crosses_max_ands() {
    // a balanced tree of 512 sixteen-bit adds: depth 10, far below the depth limit, and
    // each add is ~150 Aig::and calls, so the default 2^16 is crossed
    fn tree(depth: u32, leaf: &mut u32) -> String {
        if depth == 0 {
            *leaf += 1;
            return if (*leaf).is_multiple_of(2) { "a".into() } else { "b".into() };
        }
        format!("({} + {})", tree(depth - 1, leaf), tree(depth - 1, leaf))
    }
    let body = tree(9, &mut 0);
    let src = hw(&[&format!("model f(a: Bits<16>, b: Bits<16>) -> Bits<16> = {body}")]);
    let err = blast(&src, "f", BlastLimits::default()).unwrap_err();
    assert_eq!(err.code, BlastCode::W0813);
    assert_eq!(err.budget_detail(), Some("AND gates"));
    assert!(err.to_string().contains("AND gates"), "{err}");
    // a smaller tree fits under the same limit, and a tight limit refuses it
    let small = hw(&["model f(a: Bits<16>, b: Bits<16>) -> Bits<16> = (a + b) + (a - b)"]);
    assert!(blast(&small, "f", BlastLimits::default()).is_ok());
    let tight = BlastLimits { max_ands: 10, ..BlastLimits::default() };
    assert_eq!(blast(&small, "f", tight).unwrap_err().budget_detail(), Some("AND gates"));
}

#[test]
fn resources_input_bits_one_past_the_limit() {
    // 64 input bits are allowed, 65 are not; the check is before any input exists
    let params = |widths: &[u32]| {
        let plist: Vec<String> = widths.iter().enumerate().map(|(i, w)| format!("p{i}: Bits<{w}>")).collect();
        hw(&[&format!("model f({}) -> Bool = true", plist.join(", "))])
    };
    assert!(blast(&params(&[16, 16, 16, 16]), "f", BlastLimits::default()).is_ok());
    let err = blast(&params(&[16, 16, 16, 16, 1]), "f", BlastLimits::default()).unwrap_err();
    assert_eq!(err.code, BlastCode::W0813);
    assert_eq!(err.budget_detail(), Some("input bits"));
    // the ceiling is 160: 160 passes with a raised limit, 161 does not
    let raised = BlastLimits { max_input_bits: Some(160), ..BlastLimits::default() };
    assert!(blast(&params(&[16; 10]), "f", raised).is_ok());
    assert!(blast(&params(&[16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 1]), "f", raised).is_err());
}

/// The wiring-only fan-out chain of 13.4: ten levels, each calling the one below it four
/// times, with no AND gate anywhere.
fn fan_out_chain(levels: usize) -> String {
    let mut lines = vec!["model m0(x: Bits<4>) -> Bits<4> = x".to_string()];
    for k in 1..=levels {
        let c = format!("m{}(x)", k - 1);
        lines.push(format!(
            "model m{k}(x: Bits<4>) -> Bits<4> = extract<3,0>(concat(concat({c}, {c}), concat({c}, {c})))"
        ));
    }
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    hw(&refs)
}

#[test]
fn resources_wiring_only_fan_out_is_stopped_by_the_node_budget_not_the_depth_limit() {
    let src = fan_out_chain(10);
    let started = Instant::now();
    let err = blast(&src, "m10", BlastLimits::default()).unwrap_err();
    let took = started.elapsed();
    assert_eq!(err.code, BlastCode::W0813);
    // THE assertion of 13.4: the detail is the node budget, so the depth limit (which
    // this chain stays far below) is not what refused it
    assert_eq!(err.budget_detail(), Some("lowering nodes"), "{err}");
    // The wall clock is only a backstop against a runaway walk; the deterministic proof that
    // the budget stopped it is the `lowering nodes` detail above. The ceiling is 10 s, the
    // same as the call-chain test below: the walk takes well under 0.5 s on an idle debug
    // build, but a loaded Windows CI runner measured 2.04 s, so a 2 s ceiling flaked.
    assert!(took.as_secs_f64() < 10.0, "the node budget must bound the time (spec: under 10 s), took {took:?}");
    // no AND gate is built: the chain is pure wiring (build a smaller one that fits)
    let ok = blast(&fan_out_chain(5), "m5", BlastLimits::default()).expect("5 levels fit");
    assert_eq!(ok.aig().num_ands(), 0, "a wiring-only chain builds no AND gate");
    // the same chain stays under the depth limit: a depth-only limit does not refuse it
    let depth_only = BlastLimits { max_lower_nodes: 1_000_000, max_depth: 64, ..BlastLimits::default() };
    assert_eq!(blast(&src, "m10", depth_only).unwrap_err().budget_detail(), Some("lowering nodes"));
}

#[test]
fn resources_a_call_chain_of_seventy_models_is_refused_for_depth_without_a_stack_overflow() {
    let chain = |len: usize| {
        let mut lines = vec!["model m0(x: Bits<4>) -> Bits<4> = x".to_string()];
        for k in 1..len {
            lines.push(format!("model m{k}(x: Bits<4>) -> Bits<4> = m{}(x)", k - 1));
        }
        hw(&lines.iter().map(String::as_str).collect::<Vec<_>>())
    };
    // The DEFAULT checker refuses a chain this long (W0602, its own depth limit of 64),
    // so to push 70 models through the checker its limit is raised here.  A chain of 65
    // (below) is the longest the shipped front end admits, and the lowering refuses that
    // one at the default limits.
    let long = chain(70);
    assert_eq!(with_doc(&long, |_, _| ()).unwrap_err().code(), "W0602");
    let started = Instant::now();
    let err = with_checked_limits(&long, 1024, |file, checked| {
        blast_model(file, checked, "m69", BlastLimits::default())
    })
    .expect("front end")
    .unwrap_err();
    assert_eq!(err.code, BlastCode::W0813);
    assert_eq!(err.budget_detail(), Some("lowering depth"), "{err}");
    assert!(started.elapsed().as_secs() < 10);
    // the shipped front end admits 65 models (m0..m64), and the lowering counter, at
    // its default limit, is what refuses them
    let shipped = chain(65);
    assert!(with_doc(&shipped, |_, _| ()).is_ok(), "the default front end must admit 65 models");
    let err = blast(&shipped, "m64", BlastLimits::default()).unwrap_err();
    assert_eq!((err.code, err.budget_detail()), (BlastCode::W0813, Some("lowering depth")));
    // a chain just inside the limit still lowers (one level per model, plus the leaf
    // `x` and the argument `x` of the innermost call)
    let ok = chain(60);
    assert!(blast(&ok, "m59", BlastLimits::default()).is_ok());
}

#[test]
fn resources_the_nodes_of_inlined_bodies_are_counted() {
    // `twice` calls `inc` twice: more nodes than `inc` alone
    let src = hw(&[
        "model inc(a: Bits<12>) -> Bits<12> = a + bits<12>(1)",
        "model twice(a: Bits<12>) -> Bits<12> = inc(inc(a))",
    ]);
    let nodes = |name: &str| -> u64 {
        // the smallest node budget under which the model lowers
        (1..200u64)
            .find(|n| {
                let l = BlastLimits { max_lower_nodes: *n, ..BlastLimits::default() };
                blast(&src, name, l).is_ok()
            })
            .expect("lowers")
    };
    assert_eq!(nodes("inc"), 4, "body, `a`, `bits<12>(1)` and its literal argument");
    // 1 (outer call) + 1 (inner call) + 1 (`a`) + 4 (inner body) + 4 (outer body) = 11
    assert_eq!(nodes("twice"), 11);
}

// ======================================================================== panics ====

/// Run `f` and report whether it panicked (a panic is the one outcome that must never
/// happen).
fn panics<R>(f: impl FnOnce() -> R) -> bool {
    catch_unwind(AssertUnwindSafe(f)).is_err()
}

#[test]
fn panics_the_provided_methods_return_errors_on_both_backends() {
    // A precondition breach through the PUBLIC trait is a returned error, never a panic
    // and never a wrapped value, on the overriding backend and on the defaults.
    fn drive<B: Backend<V = BitVec>>(mut b: B) {
        let a = b.constant(4, 9);
        assert!(b.extract(&a, 1, 2).is_err(), "hi < lo");
        assert!(b.extract(&a, 4, 0).is_err(), "hi >= N");
        assert!(b.zext(&a, 3).is_err(), "to < N");
        assert!(b.sext(&a, 3).is_err(), "to < N");
        assert!(b.zext(&a, 17).is_err(), "to > 16");
        assert!(b.sext(&a, 17).is_err(), "to > 16");
        assert_eq!(b.zext(&a, 4).unwrap(), a, "to == N is the identity");
        assert_eq!(b.sext(&a, 4).unwrap(), a);
        // a width-0 operand is refused
        let empty = BitVec { bits: vec![] };
        for r in [
            b.extract(&empty, 0, 0),
            b.zext(&empty, 4),
            b.sext(&empty, 4),
            b.shl_const(&empty, 1),
            b.shr_const(&empty, 1),
            b.sar_const(&empty, 1),
            b.bit(&empty, 0),
        ]
        .into_iter()
        .flatten()
        {
            // the overriding backend may accept a width-0 `bit`/shift (wiring only),
            // but it must not have built a width above 16
            assert!(r.width() <= 16);
        }
        // a width above 16 is refused by the defaults
        let wide = BitVec::constant(17, 0);
        let _ = b.extract(&wide, 16, 0);
        let _ = b.zext(&wide, 17);
    }
    assert!(!panics(|| drive(AigBackend::new(1 << 16))));
    assert!(!panics(|| drive(WiringOnly::new(1 << 16))));
}

#[test]
fn panics_an_ill_typed_tree_is_an_error_not_a_panic() {
    // The tree comes from a document the checker would refuse; the `checked` module is
    // the one of a well-typed twin with the same signature.  `lower` re-checks every
    // width itself, so no assertion inside `bit-blaster` can fire.
    let twin = hw(&["model f(a: Bits<4>, b: Bits<8>) -> Bits<4> = a"]);
    let bad_bodies = [
        "a + b",
        "a == b",
        "bit_and(a, b)",
        "if true then a else b",
        "concat(b, b)",
        "extract<9,0>(a)",
        "zext<2>(a)",
        "sext<2>(a)",
        "shl(b, 1)",
        "not a",
        "a and b",
        "bits<4>(99)",
        "bits<17>(1)",
        "shl(a)",
        "extract<1>(a)",
        "bit(a, 1)",
        "f(a)",
        "f(a, b, b)",
        "f(b, a)",
    ];
    for body in bad_bodies {
        let evil = hw(&[&format!("model f(a: Bits<4>, b: Bits<8>) -> Bits<4> = {body}")]);
        let outcome = with_checked(&twin, |_, checked| {
            with_parsed(&evil, |file| {
                let mut backends = (AigBackend::new(1 << 20), WiringOnly::new(1 << 20));
                let (a4, b8) = (backends.0.input(4), backends.0.input(8));
                let r1 = catch_unwind(AssertUnwindSafe(|| {
                    lower(&mut backends.0, file, checked, "f", &[a4.clone(), b8.clone()], LowerLimits::default())
                }));
                let (a4, b8) = (backends.1.0.input(4), backends.1.0.input(8));
                let r2 = catch_unwind(AssertUnwindSafe(|| {
                    lower(&mut backends.1, file, checked, "f", &[a4, b8], LowerLimits::default())
                }));
                (r1, r2)
            })
        });
        for (name, r) in [("bit-blaster", outcome.0), ("wiring-only", outcome.1)] {
            let r = r.unwrap_or_else(|_| panic!("{name} PANICKED on `{body}`"));
            // either a coded refusal, or (for a tree that happens to be well typed)
            // a value of the declared width
            match r {
                Err(e) => assert!(matches!(e.code, BlastCode::W0812 | BlastCode::W0813), "{body}: {e}"),
                Ok(v) => assert!(v.width() <= 16, "{body}"),
            }
        }
    }
}

#[test]
fn panics_wrong_arguments_to_lower_are_refused() {
    let src = hw(&["model f(a: Bits<4>, b: Bool) -> Bits<4> = if b then a else bit_not(a)"]);
    with_checked(&src, |file, checked| {
        let mut be = AigBackend::new(1 << 16);
        let a = be.input(4);
        let b = be.input(1);
        let wrong_count = lower(&mut be, file, checked, "f", std::slice::from_ref(&a), LowerLimits::default());
        assert!(matches!(wrong_count.unwrap_err().kind, BlastErrorKind::BadArguments(_)));
        let wrong_width = lower(&mut be, file, checked, "f", &[b.clone(), b.clone()], LowerLimits::default());
        assert!(matches!(wrong_width.unwrap_err().kind, BlastErrorKind::BadArguments(_)));
        let unknown = lower(&mut be, file, checked, "nope", &[], LowerLimits::default());
        assert!(matches!(unknown.unwrap_err().kind, BlastErrorKind::UnknownModel(_)));
        // a limit above its ceiling is refused, not clamped
        let high = LowerLimits { max_nodes: u64::MAX, ..LowerLimits::default() };
        assert_eq!(
            lower(&mut be, file, checked, "f", &[a, b], high).unwrap_err().budget_detail(),
            Some("limit above its ceiling")
        );
    });
}

// ========================================================================== fuzz ====

/// Every `.warrant` document the mutation fuzz starts from: the hardware fixtures and
/// the hand-written documents.
fn corpus() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for dir in ["code/specs/fixtures/warrant-profile-hardware-v1", "code/specs/hardware"] {
        let mut names: Vec<_> = std::fs::read_dir(repo_root().join(dir))
            .unwrap_or_else(|e| panic!("{dir}: {e}"))
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "warrant"))
            .collect();
        names.sort();
        for p in names {
            let bytes = std::fs::read(&p).expect("read fixture");
            out.push((p.display().to_string(), bytes));
        }
    }
    // records and tuples (VER04y 3.6), so mutants reach the aggregate lowering too
    for entry in support::aggregates::aggregates() {
        out.push((entry.id, entry.src.into_bytes()));
    }
    out
}

/// One byte-level mutation: flip a byte, insert a byte, delete a byte, or duplicate a
/// line.  Inserted bytes come from a small alphabet that the grammar cares about, plus
/// arbitrary bytes.
fn mutate(rng: &mut Rng, mut bytes: Vec<u8>) -> Vec<u8> {
    const ALPHABET: &[u8] = b"<>(),:=-+0123456789abcxyzBitsn_ \n";
    if bytes.is_empty() {
        return bytes;
    }
    for _ in 0..rng.range(1, 3) {
        let at = rng.below(bytes.len() as u64) as usize;
        match rng.below(4) {
            0 => bytes[at] ^= 1 << rng.below(8),
            1 => {
                let b = if rng.flip() { *rng.pick(ALPHABET) } else { rng.next_u64() as u8 };
                bytes.insert(at, b);
            }
            2 => {
                bytes.remove(at);
                if bytes.is_empty() {
                    return bytes;
                }
            }
            _ => {
                // duplicate the line containing `at`
                let start = bytes[..at].iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
                let end = bytes[at..].iter().position(|b| *b == b'\n').map_or(bytes.len(), |i| at + i + 1);
                let line = bytes[start..end].to_vec();
                bytes.splice(end..end, line);
            }
        }
    }
    bytes
}

/// What the pipeline did with one document.
#[derive(Default, Debug)]
struct Fate {
    refused_by_front_end: u64,
    checked: u64,
    models_blasted: u64,
    models_refused: u64,
}

/// Run the whole pipeline on `bytes`; every outcome must be `Ok` or a coded error, and an
/// `Ok` output is at most 16 bits wide.  Returns what happened.
fn pipeline(bytes: &[u8], fate: &mut Fate) {
    use coding_adventures_warrant_grammar::checker::check_hardware;
    use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
    use coding_adventures_warrant_grammar::parser::{parse_hardware_document, ParserLimits};
    use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

    let Ok(doc) = SourceDocument::admit(bytes, SourceLimits::default()) else {
        fate.refused_by_front_end += 1;
        return;
    };
    let Ok(layout) = capture_layout(&doc, LayoutLimits::default()) else {
        fate.refused_by_front_end += 1;
        return;
    };
    let Ok(file) = parse_hardware_document(&layout, &doc, ParserLimits::default()) else {
        fate.refused_by_front_end += 1;
        return;
    };
    let Ok(checked) = check_hardware(&file) else {
        fate.refused_by_front_end += 1;
        return;
    };
    fate.checked += 1;
    let names: Vec<String> = checked.models.keys().cloned().collect();
    for name in names {
        // the bit-blaster backend, through the public front door
        match blast_model(&file, &checked, &name, BlastLimits::default()) {
            Ok(b) => {
                fate.models_blasted += 1;
                for p in b.outputs().iter().chain(b.inputs()) {
                    assert!(p.bits.width() <= 16, "{name}: a port of width {}", p.bits.width());
                }
            }
            Err(e) => {
                fate.models_refused += 1;
                assert!(matches!(e.code, BlastCode::W0812 | BlastCode::W0813), "{name}: {e}");
            }
        }
        // and the wiring-only backend, through `lower`
        let Some((params, _)) = support::doc::signature(&file, &checked, &name) else { continue };
        let mut be = WiringOnly::new(1 << 16);
        let args: Vec<BitVec> = params.iter().map(|(_, w)| be.0.input(*w)).collect();
        match lower_flat(&mut be, &file, &checked, &name, &args, LowerLimits::default()) {
            Ok(leaves) => {
                for v in leaves {
                    assert!(v.width() <= 16, "{name}: a result leaf of width {}", v.width());
                }
            }
            Err(e) => assert!(matches!(e.code, BlastCode::W0812 | BlastCode::W0813), "{name}: {e}"),
        }
    }
}

/// Seed of the mutation fuzz; in every failure message.
const FUZZ_SEED: u64 = 0xf022_0000_5eed_0001;
const FUZZ_ITERATIONS: usize = 10_000;

#[test]
fn fuzz_byte_level_mutation_of_the_fixtures_never_panics() {
    let corpus = corpus();
    assert!(corpus.len() > 100, "the fixture corpus is missing");
    let mut rng = Rng::new(FUZZ_SEED);
    let mut fate = Fate::default();
    for i in 0..FUZZ_ITERATIONS {
        let (name, original) = rng.pick(&corpus);
        let bytes = mutate(&mut rng, original.clone());
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let mut local = Fate::default();
            pipeline(&bytes, &mut local);
            local
        }));
        match outcome {
            Ok(local) => {
                fate.refused_by_front_end += local.refused_by_front_end;
                fate.checked += local.checked;
                fate.models_blasted += local.models_blasted;
                fate.models_refused += local.models_refused;
            }
            Err(_) => panic!(
                "PANIC at iteration {i} (seed {FUZZ_SEED:#x}) mutating {name}:\n{}",
                String::from_utf8_lossy(&bytes)
            ),
        }
    }
    // the fuzz is not vacuous: it reached the blaster, and the blaster saw both outcomes
    assert!(fate.refused_by_front_end > 100, "{fate:?}");
    assert!(fate.checked > 100, "{fate:?}");
    assert!(fate.models_blasted > 100, "{fate:?}");
}

#[test]
fn fuzz_the_unmutated_corpus_is_the_baseline() {
    // every hardware document that the front end accepts has at least one blastable
    // model, except those built to be refused; this pins that `pipeline` blasts at all
    let mut fate = Fate::default();
    for (_, bytes) in corpus() {
        pipeline(&bytes, &mut fate);
    }
    assert!(fate.checked > 20, "{fate:?}");
    assert!(fate.models_blasted > 20, "{fate:?}");
}

/// Recursion is refused by the checker, so a recursive tree reaches `lower` only through
/// a hostile document with a well-typed twin; the depth counter is then the ONLY thing
/// between it and a stack overflow.
#[test]
fn resources_recursion_is_stopped_by_the_depth_counter_alone() {
    let cases = [
        // direct: f(a) = f(a)
        (
            hw(&["model f(a: Bits<4>) -> Bits<4> = a"]),
            hw(&["model f(a: Bits<4>) -> Bits<4> = f(a)"]),
        ),
        // mutual: f -> g -> f
        (
            hw(&["model g(a: Bits<4>) -> Bits<4> = a", "model f(a: Bits<4>) -> Bits<4> = a"]),
            hw(&["model g(a: Bits<4>) -> Bits<4> = f(a)", "model f(a: Bits<4>) -> Bits<4> = g(a)"]),
        ),
    ];
    for (twin, evil) in cases {
        let err = with_checked(&twin, |_, checked| {
            with_parsed(&evil, |file| {
                let mut be = AigBackend::new(1 << 16);
                let a = be.input(4);
                lower(&mut be, file, checked, "f", &[a], LowerLimits::default()).unwrap_err()
            })
        });
        assert_eq!((err.code, err.budget_detail()), (BlastCode::W0813, Some("lowering depth")), "{err}");
    }
}

// ============================================================ bounded diagnostics ====

#[test]
fn diagnostics_echo_hostile_names_bounded_and_sanitised() {
    // The model name is the caller's string, not the document's: a megabyte, a newline and an
    // escape must not reach the refusal verbatim.
    let hostile = format!("m\n\u{1b}[31m\u{e9}{}", "z".repeat(1_000_000));
    let err = blast(
        &hw(&["model f(a: Bits<4>) -> Bits<4> = a"]),
        &hostile,
        BlastLimits::default(),
    )
    .expect_err("no such model");
    let text = err.to_string();
    assert!(text.len() < 1024, "message is {} bytes", text.len());
    assert!(
        !text.contains('\n') && !text.contains('\u{1b}') && text.is_ascii(),
        "{text:?}"
    );
    assert!(
        err.model.len() <= 160 && err.model.starts_with("m??[31m?"),
        "{:?}",
        err.model
    );
}

#[test]
fn blasted_ports_are_read_through_getters_and_evaluate_refuses_misuse() {
    let b = blast(
        &hw(&["model f(a: Bits<4>, b: Bool) -> Bits<4> = if b then a else bit_not(a)"]),
        "f",
        BlastLimits::default(),
    )
    .expect("blasts");
    assert_eq!(b.inputs().len(), 2);
    assert_eq!(b.outputs().len(), 1);
    assert_eq!(b.aig().num_inputs(), b.input_bits());
    assert_eq!(b.evaluate(&[0b0101, 1]), Some(vec![0b0101]));
    assert_eq!(b.evaluate(&[0b0101, 0]), Some(vec![0b1010]));
    // wrong count and out-of-range values are refused, not panicked on
    assert_eq!(b.evaluate(&[]), None);
    assert_eq!(b.evaluate(&[0b0101, 2]), None);
    assert_eq!(b.evaluate(&[16, 0]), None);
    assert_eq!(b.evaluate(&[u32::MAX, u32::MAX]), None);
}
