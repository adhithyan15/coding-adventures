//! Records and tuples in the blaster (VER04y 3.6, slice 5): the flatten layout pinned
//! by path, offset and width; the refusals; the budgets; the per-profile input limit.
//!
//! The agreement of evaluator and circuit for every aggregate form is in
//! `tests/differential.rs` (the `aggregate/...` cases).

use warrant_bitblast::{
    blast_model, lower, lower_flat, AigBackend, BlastCode, BlastError, BlastErrorKind, BlastLimits,
    Blasted, LowerLimits, Port,
};

use coding_adventures_warrant_grammar::parser::{
    Declaration, Expression, Profile, TypeExpr, WarrantFile, Width,
};

mod support;
use support::aggregates::{doc, ACC_CARRY};
use support::backends::WiringOnly;
use support::doc::{with_checked, with_checked_limits, with_parsed};

fn blast(src: &str, model: &str, limits: BlastLimits) -> Result<Blasted, BlastError> {
    with_checked(src, |file, checked| {
        blast_model(file, checked, model, limits)
    })
}

fn ports(ports: &[Port]) -> Vec<(String, u32, usize)> {
    ports
        .iter()
        .map(|p| (p.name.clone(), p.offset, p.bits.width()))
        .collect()
}

fn owned(want: &[(&str, u32, usize)]) -> Vec<(String, u32, usize)> {
    want.iter()
        .map(|(n, o, w)| (n.to_string(), *o, *w))
        .collect()
}

// ================================================================= the layout ====

/// VER04y 3.6: declaration order, depth first, the first field lowest.  This table is
/// the pinned layout: a reordered field, a changed separator or a moved offset fails
/// here by name.
#[test]
fn the_flatten_layout_is_pinned_by_path_offset_and_width() {
    let src = doc(&[
        "record Pc(page: Bits<4>, off: Bits<8>)",
        "record St(pc: Pc, acc: Bits<4>, cy: Bool, t: ((Bool, Bits<2>), Bits<3>))",
        "model f(s: St, k: Bool) -> St = if k then s else s",
    ]);
    let b = blast(&src, "f", BlastLimits::default()).unwrap();
    assert_eq!(
        ports(b.inputs()),
        owned(&[
            ("s.pc.page", 0, 4),
            ("s.pc.off", 4, 8),
            ("s.acc", 12, 4),
            ("s.cy", 16, 1),
            ("s.t.0.0", 17, 1),
            ("s.t.0.1", 18, 2),
            ("s.t.1", 20, 3),
            ("k", 0, 1),
        ])
    );
    assert_eq!(
        ports(b.outputs()),
        owned(&[
            ("result.pc.page", 0, 4),
            ("result.pc.off", 4, 8),
            ("result.acc", 12, 4),
            ("result.cy", 16, 1),
            ("result.t.0.0", 17, 1),
            ("result.t.0.1", 18, 2),
            ("result.t.1", 20, 3),
        ])
    );
    // found by name, evaluated in port order
    assert_eq!(b.input("s.t.0.1").unwrap().offset, 18);
    assert!(b.input("s").is_none());
    let args = [1, 0x23, 4, 1, 1, 2, 5, 0];
    assert_eq!(b.evaluate(&args), Some(args[..7].to_vec()));
}

/// The blaster's layout is the checker's: `CheckedMachine::state_layout` is computed by
/// `warrant-grammar` for the same type and must agree leaf for leaf.
#[test]
fn the_ports_agree_with_the_checkers_machine_layout() {
    with_checked(ACC_CARRY, |file, checked| {
        let m = &checked.machines["AccCarry"];
        let b = blast_model(file, checked, "acc_step", BlastLimits::default()).unwrap();
        let checker = |prefix: &str, leaves: &[_]| -> Vec<(String, u32, usize)> {
            leaves
                .iter()
                .map(|l: &coding_adventures_warrant_grammar::checker::FlatLeaf| {
                    (format!("{prefix}.{}", l.path), l.offset, l.width as usize)
                })
                .collect()
        };
        let mut want = checker("s", &m.state_layout);
        want.extend(checker("e", &m.input_layout));
        assert_eq!(ports(b.inputs()), want);
        assert_eq!(ports(b.outputs()), checker("result", &m.state_layout));
    });
}

/// A tuple parameter and a scalar result keep the scalar names.
#[test]
fn a_scalar_result_port_is_still_called_result() {
    let src = doc(&["model f(t: (Bits<4>, Bool)) -> Bool = t.1"]);
    let b = blast(&src, "f", BlastLimits::default()).unwrap();
    assert_eq!(ports(b.inputs()), owned(&[("t.0", 0, 4), ("t.1", 4, 1)]));
    assert_eq!(ports(b.outputs()), owned(&[("result", 0, 1)]));
}

// ============================================================ lower / lower_flat ====

#[test]
fn lower_takes_one_value_per_leaf_and_returns_one_per_result_leaf() {
    let src = doc(&[
        "record P(x: Bits<4>, y: Bool)",
        "model f(p: P) -> P = p",
        "model g(p: P) -> Bool = p.y",
    ]);
    with_checked(&src, |file, checked| {
        let mut be = AigBackend::new(1 << 16);
        let args = [be.input(4), be.input(1)];
        let out = lower_flat(&mut be, file, checked, "f", &args, LowerLimits::default()).unwrap();
        assert_eq!(out, args.to_vec());
        // `lower` is the one-leaf form
        let y = lower(&mut be, file, checked, "g", &args, LowerLimits::default()).unwrap();
        assert_eq!(y, args[1]);
        let e = lower(&mut be, file, checked, "f", &args, LowerLimits::default()).unwrap_err();
        assert!(e.to_string().contains("lower_flat"), "{e}");
        // one value per LEAF, at the leaf's width
        for bad in [&args[..1], &[args[1].clone(), args[1].clone()]] {
            let e =
                lower_flat(&mut be, file, checked, "f", bad, LowerLimits::default()).unwrap_err();
            assert!(matches!(e.kind, BlastErrorKind::BadArguments(_)), "{e}");
        }
    });
}

/// The signature alone decides these two, so they are refused before anything else:
/// the wrong argument count before a port name is built (the path here is too long to
/// name, and that is NOT the refusal), and `lower`'s multi-leaf result before the body
/// is lowered (the body multiplies, and that is not the refusal either).
#[test]
fn argument_and_result_counts_are_refused_first() {
    let long = "n".repeat(100);
    let lines = [
        format!("record A({long}a: Bool)"),
        format!("record B({long}b: A)"),
        format!("record C({long}c: B)"),
        "model f(c: C, k: Bool) -> Bool = k".to_string(),
        "record P(x: Bits<4>, y: Bits<4>)".to_string(),
        "model g(p: P) -> P = P(p.x + p.y, p.y)".to_string(),
    ];
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    with_checked(&doc(&refs), |file, checked| {
        let mut be = AigBackend::new(1 << 16);
        let one = [be.input(1)];
        for n in [0, 1, 3] {
            let args = vec![one[0].clone(); n];
            let e = lower_flat(&mut be, file, checked, "f", &args, LowerLimits::default())
                .unwrap_err();
            assert!(matches!(e.kind, BlastErrorKind::BadArguments(_)), "{e}");
            assert!(e.to_string().contains(&format!("expected 2 arguments, got {n}")), "{e}");
        }
        let args = [be.input(4), be.input(4)];
        let e = lower(&mut be, file, checked, "g", &args, LowerLimits::default()).unwrap_err();
        assert!(e.to_string().contains("lower_flat"), "{e}");
        assert_eq!(be.aig().and_calls(), 0, "nothing was lowered");
    });
}

// ================================================================== refusals ====

/// The body of model `f`, to be bent into a tree the parser would not produce.
fn body_of<'x, 'a>(file: &'x mut WarrantFile<'a>) -> &'x mut Expression<'a> {
    file.declarations
        .iter_mut()
        .find_map(|d| match d {
            Declaration::Model(m) if m.name == "f" => m.body.as_mut(),
            _ => None,
        })
        .expect("model f")
}

/// Lower `f` from a copy of a checked document that `bend` has edited by hand.
fn lower_bent(src: &str, bend: impl for<'a> Fn(&mut WarrantFile<'a>)) -> BlastError {
    with_checked(src, |file, checked| {
        let mut file = file.clone();
        bend(&mut file);
        let mut be = AigBackend::new(1 << 16);
        let args = [be.input(1)];
        lower_flat(&mut be, &file, checked, "f", &args, LowerLimits::default()).unwrap_err()
    })
}

#[test]
fn a_tuple_of_nine_components_is_w0812() {
    let src = doc(&["model f(a: Bool) -> (Bool, Bool) = (a, a)"]);
    let e = lower_bent(&src, |file| {
        let Expression::Tuple { elements, .. } = body_of(file) else {
            panic!("a tuple body");
        };
        elements.resize(9, elements[0].clone());
    });
    assert_eq!(e.code, BlastCode::W0812);
    assert!(e.to_string().contains("more than 8"), "{e}");
}

#[test]
fn a_name_with_static_arguments_and_no_call_is_w0812() {
    let src = doc(&["model f(a: Bool) -> Bool = a"]);
    let e = lower_bent(&src, |file| {
        let Expression::Reference { widths, .. } = body_of(file) else {
            panic!("a reference body");
        };
        widths.push(Width::Literal(4));
    });
    assert_eq!(e.code, BlastCode::W0812);
    assert!(e.to_string().contains("static arguments and no call"), "{e}");
}

#[test]
fn a_document_that_disagrees_on_the_parameters_is_refused() {
    let src = doc(&["model f(a: Bool) -> Bool = a"]);
    let e = lower_bent(&src, |file| {
        for d in &mut file.declarations {
            if let Declaration::Model(m) = d {
                m.params.clear();
            }
        }
    });
    assert!(matches!(e.kind, BlastErrorKind::BadArguments(_)), "{e}");
    assert!(e.to_string().contains("disagree"), "{e}");
}

/// The checker admits the record as written; the document handed to the lowering then
/// has a field type no hardware value has.
#[test]
fn a_bytes_result_or_overwide_record_field_is_w0812() {
    let src = doc(&[
        "record R(x: Bool)",
        "model f(r: R) -> Bool = r.x",
    ]);
    let span = (0, 0);
    let cases: [(TypeExpr<'static>, &str); 3] = [
        (TypeExpr::Bytes { width: None, span }, "Bytes"),
        (
            TypeExpr::Result {
                ok_type: Box::new(TypeExpr::Named { name: "Bool", span }),
                err_name: "E",
                span,
            },
            "Result",
        ),
        (TypeExpr::Bits { width: 17, span }, "width 17"),
    ];
    for (ty, word) in cases {
        let e = lower_bent(&src, |file| {
            for d in &mut file.declarations {
                if let Declaration::Record(r) = d {
                    r.fields[0].ty = ty.clone();
                }
            }
        });
        assert_eq!(e.code, BlastCode::W0812, "{word}: {e}");
        assert!(e.to_string().contains(word) && e.to_string().contains("field `x`"), "{e}");
    }
}

#[test]
fn match_on_a_record_is_w0812() {
    let src = doc(&[
        "record Acc(acc: Bits<4>, cy: Bool)",
        "model f(s: Acc) -> Bits<4> = match s with Acc(a, c) -> a",
    ]);
    let e = blast(&src, "f", BlastLimits::default()).unwrap_err();
    assert_eq!(e.code, BlastCode::W0812);
    assert!(e.to_string().contains("match"), "{e}");
}

/// A type that is not flat-able is legal in a hardware document; the blaster says
/// W0812 and names where it is (VER04y 3.2).
#[test]
fn a_type_that_is_not_a_hardware_value_is_w0812_and_named() {
    let cases: [(&[&str], &[&str]); 6] = [
        (
            &["record R(x: Nat)", "model f(r: R) -> Bool = true"],
            &["parameter `r`", "field `x`", "Nat"],
        ),
        (
            &[
                "record R(x: Bool, ys: List<Bits<4>>)",
                "model f(r: R) -> Bool = r.x",
            ],
            &["field `ys`", "List"],
        ),
        (
            &[
                "variant V = A | B",
                "record R(v: V)",
                "model f(r: R) -> Bool = true",
            ],
            &["field `v`", "V"],
        ),
        (
            &["variant V = A | B", "model f(v: V) -> Bool = true"],
            &["parameter `v`", "V"],
        ),
        (
            &["model f(t: (Bool, Nat)) -> Bool = t.0"],
            &["component 1", "Nat"],
        ),
        (
            &[
                "record R(a: Option<Bool>)",
                "model f(x: Bool) -> Bool = x",
                "model g(r: R) -> Bool = true",
                "model h(x: Bool) -> R = R(None)",
            ],
            &["the result", "field `a`", "Option"],
        ),
    ];
    for (i, (lines, words)) in cases.iter().enumerate() {
        let src = doc(lines);
        let model = if i == 5 { "h" } else { "f" };
        let e = blast(&src, model, BlastLimits::default()).unwrap_err();
        assert_eq!(e.code, BlastCode::W0812, "{src}: {e}");
        for word in *words {
            assert!(e.to_string().contains(word), "{src}: `{word}` in {e}");
        }
    }
}

/// Depth 4 blasts, depth 5 does not; a shared DAG of 32^4 leaves is refused by the
/// leaf-bit limit before anything is built.
#[test]
fn the_shape_limits_are_refused_before_any_layout_is_built() {
    let chain = |n: usize| {
        let mut lines = vec!["record D1(a: Bool)".to_string()];
        for i in 2..=n {
            lines.push(format!("record D{i}(a: D{})", i - 1));
        }
        lines.push(format!("model f(d: D{n}) -> Bool = true"));
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        doc(&refs)
    };
    let b = blast(&chain(4), "f", BlastLimits::default()).unwrap();
    assert_eq!(b.inputs()[0].name, "d.a.a.a.a");
    let e = blast(&chain(5), "f", BlastLimits::default()).unwrap_err();
    assert_eq!(e.code, BlastCode::W0812);
    assert!(e.to_string().contains("deeper than 4"), "{e}");
    // the same record measured shallow first and then used too deep
    let lines = [
        "record D1(a: Bool)",
        "record D2(a: D1)",
        "record D3(a: D2)",
        "record D4(a: D3)",
        "record E(a: D2, b: D4)",
        "model f(x: D2, e: E) -> Bool = true",
    ];
    let e = blast(&doc(&lines), "f", BlastLimits::default()).unwrap_err();
    assert!(e.to_string().contains("deeper than 4"), "{e}");

    let fields = |ty: &str| {
        (0..32)
            .map(|i| format!("f{i}: {ty}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let lines = [
        format!("record A({})", fields("Bits<16>")),
        format!("record B({})", fields("A")),
        format!("record C({})", fields("B")),
        format!("record D({})", fields("C")),
        "model f(d: D) -> Bool = true".to_string(),
    ];
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let e = blast(&doc(&refs), "f", BlastLimits::default()).unwrap_err();
    assert_eq!(e.code, BlastCode::W0812);
    assert!(e.to_string().contains("leaf bits"), "{e}");
}

/// A canonical path over 256 bytes has no port name (VER04y 3.6).
#[test]
fn a_leaf_path_over_256_bytes_is_w0812() {
    let long = "n".repeat(100);
    let lines = [
        format!("record A({long}a: Bool)"),
        format!("record B({long}b: A)"),
        format!("record C({long}c: B)"),
        "model f(c: C) -> Bool = true".to_string(),
    ];
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let e = blast(&doc(&refs), "f", BlastLimits::default()).unwrap_err();
    assert_eq!(e.code, BlastCode::W0812);
    assert!(e.to_string().contains("256"), "{e}");
}

/// The lowering re-checks every aggregate relation itself, so a tree the checker would
/// refuse is an error and not a circuit that means something else.  A well-typed twin
/// supplies `checked`; the document under test supplies the body.
#[test]
fn an_ill_typed_aggregate_tree_is_w0812() {
    const DECLS: [&str; 3] = [
        "record P(x: Bits<4>, y: Bool)",
        "record Q(x: Bits<4>, y: Bool)",
        "variant V = A | B",
    ];
    let with = |body: &str| {
        let line = format!("model f(p: P, q: Q, t: (Bits<4>, Bool), a: Bool) -> Bool = {body}");
        let mut lines = DECLS.to_vec();
        lines.push(&line);
        doc(&lines)
    };
    let twin = with("a");
    for body in [
        "p == q",
        "p != t",
        "p < p",
        "p.z == p.z",
        "a.x",
        "t.2",
        "p.0",
        "t.x == t.x",
        "p and a",
        "not p",
        "p + p == p",
        "bit_not(p) == p",
        "concat(p, p) == p",
        "(if a then p else q) == p",
        "(if a then p else t) == p",
        "P(a, a).y",
        "P(p.x).y",
        "P(p.x, a, a).y",
        "P<4>(p.x, a).y",
        "set<z>(p, a) == p",
        "set<x>(p, a) == p",
        "set<0>(p, a) == p",
        "set<y>(t, a) == t",
        "set<2>(t, a) == t",
        "set<y>(a, a)",
        "set(p, a) == p",
        "set<y>(p) == p",
        "A == A",
        "p.x<4>(a)",
        "m.z",
    ] {
        let e = with_checked(&twin, |_, checked| {
            with_parsed(&with(body), |file| {
                let mut be = AigBackend::new(1 << 16);
                let args: Vec<_> = [4, 1, 4, 1, 4, 1, 1].iter().map(|w| be.input(*w)).collect();
                lower(&mut be, file, checked, "f", &args, LowerLimits::default()).expect_err(body)
            })
        });
        assert_eq!(e.code, BlastCode::W0812, "{body}: {e}");
    }
}

/// The remaining refusals: each tree is one the checker would not produce, reached
/// through the twin-document route, and each names what is wrong.
#[test]
fn further_aggregate_refusals_are_w0812() {
    let with = |body: &str| {
        doc(&[
            "record P(x: Bits<4>, y: Bool)",
            "record N(n: Nat)",
            &format!("model f(a: Bits<9>, b: Bool) -> Bool = {body}"),
        ])
    };
    let twin = with("b");
    for (body, word) in [
        ("N(a).n == N(a).n", "Nat"),
        ("concat(a, a) == a", "concat"),
        ("bits<w>(0) == a", "literal"),
        ("P<4>(a, b).y", "static"),
        ("shl(a, 1u8) == shl(a, b)", "shift count"),
        ("m.n", "qualified"),
        ("b.y<4>", "qualified"),
    ] {
        let e = with_checked(&twin, |_, checked| {
            with_parsed(&with(body), |file| {
                let mut be = AigBackend::new(1 << 16);
                let args = [be.input(9), be.input(1)];
                lower(&mut be, file, checked, "f", &args, LowerLimits::default())
                    .expect_err(body)
            })
        });
        assert_eq!(e.code, BlastCode::W0812, "{body}: {e}");
        assert!(e.to_string().contains(word), "{body}: {e}");
    }
}

// =================================================================== budgets ====

const REC: &str = "record P(a: Bits<16>, b: Bits<16>, c: Bits<16>)";

/// The AND-gate budget counts the gates of an aggregate `==` and `if`.
#[test]
fn the_and_budget_covers_aggregate_eq_and_if() {
    for body in ["p == q", "(if p == q then p else q).a == p.a"] {
        let src = doc(&[REC, &format!("model f(p: P, q: P) -> Bool = {body}")]);
        let limits = BlastLimits {
            max_input_bits: Some(96),
            max_ands: 8,
            ..BlastLimits::default()
        };
        let e = blast(&src, "f", limits).unwrap_err();
        assert_eq!(e.budget_detail(), Some("AND gates"), "{body}: {e}");
    }
    // wiring costs no gate: construction, projection and `set` fit a budget of zero
    let src = doc(&[
        REC,
        "model f(p: P) -> P = set<a>(P(p.a, p.b, p.c), P(p.c, p.b, p.a).a)",
    ]);
    let limits = BlastLimits {
        max_ands: 0,
        ..BlastLimits::default()
    };
    assert!(blast(&src, "f", limits).is_ok());
}

/// An aggregate `==` or `if` costs one node unit per LEAF on top of its own node, and
/// the lowering charges it: the backend here (`WiringOnly`) keeps the trait's default
/// `check_budget`, which never refuses, and `if c then p else p` builds nothing at all.
#[test]
fn the_node_budget_charges_every_leaf_of_an_aggregate_eq_and_if() {
    let fields: Vec<String> = (0..32).map(|i| format!("f{i}: Bool")).collect();
    let rec = format!("record P({})", fields.join(", "));
    // the same leaves one level down: it is leaves that cost, not children
    let nest = "record N(l: P, r: P)";
    let cases = [
        // (model, expression nodes, leaves)
        ("model f(c: Bool, p: P, q: P) -> Bool = p == q", 3, 32),
        ("model f(c: Bool, p: P, q: P) -> Bool = p != q", 3, 32),
        ("model f(c: Bool, p: P, q: P) -> P = if c then p else q", 4, 32),
        ("model f(c: Bool, p: P, q: P) -> P = if c then p else p", 4, 32),
        ("model f(c: Bool, p: P, q: P) -> N = if c then N(p, q) else N(q, p)", 8, 64),
    ];
    for (model, nodes, leaves) in cases {
        let src = doc(&[&rec, nest, model]);
        with_checked(&src, |file, checked| {
            let run = |max_nodes: u64| {
                let mut be = WiringOnly::new(1 << 16);
                let mut args = vec![be.0.input(1)];
                args.extend((0..64).map(|_| be.0.input(1)));
                let limits = LowerLimits { max_nodes, ..LowerLimits::default() };
                lower_flat(&mut be, file, checked, "f", &args, limits)
            };
            assert!(run(nodes + leaves).is_ok(), "{model}");
            for short in [nodes, nodes + leaves - 1] {
                let e = run(short).unwrap_err();
                assert_eq!(e.budget_detail(), Some("lowering nodes"), "{model}: {e}");
            }
        });
    }
}

/// A wiring-only fan-out over records: every level calls the one below three times and
/// builds no gate, so only the node budget can refuse it.
#[test]
fn the_node_budget_stops_a_wiring_only_fan_out_over_records() {
    let mut lines = vec![
        "record P(a: Bits<16>, b: Bits<16>, c: Bits<16>)".to_string(),
        "model m0(p: P) -> P = p".to_string(),
    ];
    for i in 1..=14 {
        let k = i - 1;
        lines.push(format!(
            "model m{i}(p: P) -> P = P(m{k}(p).a, m{k}(p).b, m{k}(p).c)"
        ));
    }
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let src = doc(&refs);
    assert!(blast(&src, "m5", BlastLimits::default()).is_ok());
    let e = blast(&src, "m14", BlastLimits::default()).unwrap_err();
    assert_eq!(e.budget_detail(), Some("lowering nodes"), "{e}");
}

/// The depth counter runs through calls that pass records.
#[test]
fn the_depth_budget_stops_a_chain_of_record_calls() {
    let mut lines = vec![
        "record P(a: Bool)".to_string(),
        "model m0(p: P) -> P = p".to_string(),
    ];
    for i in 1..70 {
        lines.push(format!("model m{i}(p: P) -> P = m{}(p)", i - 1));
    }
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let e = with_checked_limits(&doc(&refs), 1024, |file, checked| {
        blast_model(file, checked, "m69", BlastLimits::default())
    })
    .expect("front end")
    .unwrap_err();
    assert_eq!(e.budget_detail(), Some("lowering depth"), "{e}");
}

// ======================================================= input bits by profile ====

/// `max_input_bits`: 64 (ceiling 160) in `profile hardware`, 256 (ceiling 512) in
/// `profile machine`, chosen from `file.profile` (VER04w 12, VER04y 9).
#[test]
fn the_input_bit_default_and_ceiling_follow_the_profile() {
    let params = |profile: &str, sixteens: usize, extra: usize| {
        let mut p: Vec<String> = (0..sixteens).map(|i| format!("p{i}: Bits<16>")).collect();
        p.extend((0..extra).map(|i| format!("q{i}: Bool")));
        format!(
            "warrant t v1 profile {profile}\n  model f({}) -> Bool = true\n",
            p.join(", ")
        )
    };
    let with = |bits: Option<u32>| BlastLimits {
        max_input_bits: bits,
        ..BlastLimits::default()
    };
    let detail = |r: Result<Blasted, BlastError>| r.unwrap_err().budget_detail();

    // hardware: default 64, ceiling 160 (unchanged)
    assert!(blast(&params("hardware", 4, 0), "f", with(None)).is_ok());
    assert_eq!(
        detail(blast(&params("hardware", 4, 1), "f", with(None))),
        Some("input bits")
    );
    assert_eq!(
        detail(blast(&params("hardware", 1, 0), "f", with(Some(161)))),
        Some("limit above its ceiling")
    );
    // machine: default 256, ceiling 512
    assert!(blast(&params("machine", 16, 0), "f", with(None)).is_ok());
    assert_eq!(
        detail(blast(&params("machine", 16, 1), "f", with(None))),
        Some("input bits")
    );
    assert!(blast(&params("machine", 32, 0), "f", with(Some(512))).is_ok());
    assert_eq!(
        detail(blast(&params("machine", 32, 1), "f", with(Some(512)))),
        Some("input bits")
    );
    assert_eq!(
        detail(blast(&params("machine", 1, 0), "f", with(Some(513)))),
        Some("limit above its ceiling")
    );

    let l = BlastLimits::default();
    assert_eq!(l.input_bit_limit(Profile::Hardware), 64);
    assert_eq!(l.input_bit_limit(Profile::Machine), 256);
    assert_eq!(with(Some(7)).input_bit_limit(Profile::Machine), 7);
    assert!(with(Some(200)).validate(Profile::Machine).is_ok());
    assert!(with(Some(200)).validate(Profile::Hardware).is_err());
}
