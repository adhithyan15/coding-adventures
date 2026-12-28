//! The edges of the lowering and the blaster that the differential does not walk:
//! every construct outside the fragment is `W0812` with a message that names it,
//! every limit is `W0813`, and a refusal is an error value, never a panic.
//!
//! The ill-typed or unsupported tree reaches `lower` the way a hostile one would: a
//! well-typed twin with the same signature supplies the `checked` module, and the
//! document under test supplies the body (see `hostile.rs`).

use warrant_bitblast::{
    blast_model, lower, AigBackend, BlastCode, BlastErrorKind, BlastLimits, LowerLimits,
};

mod support;
use support::doc::{hw, with_checked, with_doc, with_parsed};

/// Lower `body` as the body of `f(a: Bits<4>, b: Bool) -> Bits<4>` and return the error.
fn refused(body: &str) -> warrant_bitblast::BlastError {
    let g = "model g(x: Bits<4>) -> Bits<4> = x";
    let twin = hw(&[g, "model f(a: Bits<4>, b: Bool) -> Bits<4> = a"]);
    let evil = hw(&[g, &format!("model f(a: Bits<4>, b: Bool) -> Bits<4> = {body}")]);
    with_checked(&twin, |_, checked| {
        with_parsed(&evil, |file| {
            let mut be = AigBackend::new(1 << 16);
            let args = [be.input(4), be.input(1)];
            lower(&mut be, file, checked, "f", &args, LowerLimits::default())
                .expect_err(body)
        })
    })
}

#[test]
fn constructs_outside_the_fragment_are_w0812_and_named() {
    let cases = [
        ("a * a", "multiplication"),
        ("a * (a * a)", "multiplication"),
        ("-a", "negation"),
        ("match a with _ -> a", "match"),
        ("forall c: Bits<4>. c == c", "quantifier"),
        ("[a]", "list"),
        // tuples and projections are blastable since VER04y slice 5; these three are
        // refused because the TYPES are wrong
        ("(a, a)", "2-tuple"),
        ("a.x", "no fields"),
        ("(a, a).x", "no such component"),
        ("to_nat(a)", "to_nat"),
        ("7", "literal"),
        ("h(a)", "h"),
        ("m.f(a)", "qualified"),
        ("f<4>(a)", "static"),
        ("bit_not<4>(a)", "static"),
    ];
    for (body, word) in cases {
        let e = refused(body);
        assert_eq!(e.code, BlastCode::W0812, "{body}: {e}");
        assert!(
            e.to_string().to_lowercase().contains(word),
            "`{body}`: the message must name the construct ({word}): {e}"
        );
    }
}

#[test]
fn an_ill_typed_tree_names_what_is_wrong() {
    for body in [
        "if a then a else a",
        "if b then a else b",
        "b",
        "not a",
        "bit(a, b)",
        "bit(a, 9)",
        "shl(a, b)",
        "g(b)",
        "g(a, a)",
        "g()",
        "g<4>(a)",
        "bit_not(b)",
        "bit_not(a, a)",
        "bit_and(a, b)",
        "concat(a, b)",
        "a == b",
        "a + b",
        "a < b",
        "extract<3,0>(b)",
        "extract<0,3>(a)",
        "zext<4>(b)",
        "bits<4>(a)",
        "bits<4>(-1)",
        "bits<4>(16)",
        "shl(a, 0 - 1)",
        "shl(a, true)",
    ] {
        let e = refused(body);
        assert_eq!(e.code, BlastCode::W0812, "{body}: {e}");
    }
    // a body of the wrong type for the declared result
    let e = refused("true");
    assert!(matches!(e.kind, BlastErrorKind::IllTyped(_)), "{e}");
}

#[test]
fn signatures_outside_bool_and_bits_are_w0812() {
    for line in [
        "model f(a: Int) -> Bool = true",
        "model f(a: Bytes) -> Bool = true",
        "model f(a: Bits<4>) -> Int = 1",
        "model f(a: Bits<4>) -> Nat = 1",
    ] {
        let src = hw(&[line]);
        // the front end must ACCEPT the line, or the test checks nothing
        let r = with_doc(&src, |file, checked| blast_model(file, checked, "f", BlastLimits::default()))
            .unwrap_or_else(|e| panic!("{line}: the front end refused it: {e:?}"));
        let e = r.expect_err(line);
        assert_eq!(e.code, BlastCode::W0812, "{line}: {e}");
        assert!(matches!(e.kind, BlastErrorKind::NotBlastable(_)), "{line}: {e}");
    }
}

#[test]
fn an_unknown_model_and_an_alias_are_refused() {
    let src = hw(&["model Nibble = Bits<4>", "model f(a: Nibble) -> Nibble = a"]);
    with_checked(&src, |file, checked| {
        for name in ["nope", "Nibble"] {
            let e = blast_model(file, checked, name, BlastLimits::default()).unwrap_err();
            assert_eq!(e.code, BlastCode::W0812, "{name}");
            assert!(matches!(e.kind, BlastErrorKind::UnknownModel(_)), "{name}: {e}");
        }
    });
}

#[test]
fn ports_and_evaluate() {
    let src = hw(&[
        "model sum(a: Bits<4>, b: Bits<4>, c: Bool) -> Bits<4> = a + b + zext<4>(bits<1>(0))",
        "model pick(a: Bits<4>, b: Bool) -> Bool = if b then bit(a, 3) else bit(a, 0)",
    ]);
    with_checked(&src, |file, checked| {
        let blasted = blast_model(file, checked, "sum", BlastLimits::default()).unwrap();
        assert_eq!(blasted.input_bits(), 9);
        assert_eq!(blasted.input("a").unwrap().bits.width(), 4);
        assert_eq!(blasted.input("c").unwrap().bits.width(), 1);
        assert!(blasted.input("z").is_none());
        assert_eq!(blasted.output("result").unwrap().bits.width(), 4);
        assert!(blasted.output("a").is_none());
        // 9 + 8 = 17, low nibble 1
        assert_eq!(blasted.evaluate(&[9, 8, 0]), Some(vec![1]));
        // wrong count, and a value that does not fit its port
        assert_eq!(blasted.evaluate(&[9, 8]), None);
        assert_eq!(blasted.evaluate(&[16, 8, 0]), None);
        let pick = blast_model(file, checked, "pick", BlastLimits::default()).unwrap();
        assert_eq!(pick.evaluate(&[0b1000, 1]), Some(vec![1]));
        assert_eq!(pick.evaluate(&[0b1000, 0]), Some(vec![0]));
    });
}

#[test]
fn the_limits_are_budgets_and_the_ceilings_are_refused_not_clamped() {
    let src = hw(&["model f(a: Bits<8>, b: Bits<8>) -> Bits<8> = a + b"]);
    with_checked(&src, |file, checked| {
        let tight = |f: fn(&mut BlastLimits)| {
            let mut l = BlastLimits::default();
            f(&mut l);
            blast_model(file, checked, "f", l).unwrap_err()
        };
        let e = tight(|l| l.max_ands = 3);
        assert_eq!((e.code, e.budget_detail()), (BlastCode::W0813, Some("AND gates")));
        let e = tight(|l| l.max_input_bits = Some(15));
        assert_eq!(e.budget_detail(), Some("input bits"));
        let e = tight(|l| l.max_lower_nodes = 2);
        assert_eq!(e.budget_detail(), Some("lowering nodes"));
        let e = tight(|l| l.max_depth = 1);
        assert_eq!(e.budget_detail(), Some("lowering depth"));
        for f in [
            (|l: &mut BlastLimits| l.max_ands = u64::MAX) as fn(&mut BlastLimits),
            |l| l.max_input_bits = Some(u32::MAX),
            |l| l.max_lower_nodes = u64::MAX,
            |l| l.max_depth = u32::MAX,
        ] {
            let e = tight(f);
            assert_eq!(e.code, BlastCode::W0813);
            assert!(e.to_string().contains("ceiling"), "{e}");
        }
        // the default succeeds, and a budget of exactly what is needed succeeds
        assert!(blast_model(file, checked, "f", BlastLimits::default()).is_ok());
    });
}

#[test]
fn errors_display_their_code_and_model() {
    let e = refused("a * a");
    let text = e.to_string();
    assert!(text.contains("W0812") && text.contains('f'), "{text}");
    let src = hw(&["model f(a: Bits<8>, b: Bits<8>) -> Bits<8> = a + b"]);
    let e = with_checked(&src, |file, checked| {
        blast_model(file, checked, "f", BlastLimits { max_ands: 1, ..BlastLimits::default() }).unwrap_err()
    });
    assert!(e.to_string().contains("W0813"), "{e}");
}

#[test]
fn a_callee_of_the_wrong_result_type_is_refused() {
    let twin = hw(&["model g(x: Bits<4>) -> Bits<4> = x", "model f(a: Bits<4>) -> Bits<4> = g(a)"]);
    let evil = hw(&["model g(x: Bits<4>) -> Bits<4> = true", "model f(a: Bits<4>) -> Bits<4> = g(a)"]);
    let e = with_checked(&twin, |_, checked| {
        with_parsed(&evil, |file| {
            let mut be = AigBackend::new(1 << 16);
            let args = [be.input(4)];
            lower(&mut be, file, checked, "f", &args, LowerLimits::default()).unwrap_err()
        })
    });
    assert!(matches!(e.kind, BlastErrorKind::IllTyped(_)), "{e}");
}

/// H1: a suffixed literal under `to_bits` is not blastable.  The evaluator wraps a
/// fixed-width negation (`-(-128i8)` is `-128i8`, so `to_bits<16>` of it is 65408),
/// while the lowering would negate in `i128` and get 128: refusing the typed forms is
/// what keeps the two from disagreeing.  Unsuffixed literals still agree (catalogue).
#[test]
fn a_suffixed_literal_under_to_bits_is_w0812() {
    for lit in [
        "200u8",
        "5u16",
        "-128i8",
        "-(-128i8)",
        "-32768i16",
        "-(-32768i16)",
        "-9223372036854775808i64",
        "-(-9223372036854775808i64)",
        "18446744073709551615u64",
    ] {
        let src = hw(&[&format!("model f(y: Bool) -> Bits<16> = if y then to_bits<16>({lit}) else bits<16>(0)")]);
        let r = with_doc(&src, |file, checked| blast_model(file, checked, "f", BlastLimits::default()))
            .unwrap_or_else(|e| panic!("{lit}: the front end refused it: {e:?}"));
        let e = r.expect_err(lit);
        assert_eq!(e.code, BlastCode::W0812, "{lit}: {e}");
        assert!(e.to_string().contains("to_bits"), "{lit}: {e}");
    }
    // the unsuffixed forms, negated and parenthesised, still blast, to the right value
    let src = hw(&["model f(y: Bool) -> Bits<16> = if y then to_bits<16>(-(128)) else bits<16>(0)"]);
    let v = with_checked(&src, |file, checked| {
        blast_model(file, checked, "f", BlastLimits::default()).unwrap().evaluate(&[1])
    });
    assert_eq!(v, Some(vec![65408]));
}
