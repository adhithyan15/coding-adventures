//! VER04w slice 3: the checker's rules for `Bits<N>` (sections 3.5, 4.2, 6 and 3.6).
//!
//! The *corpus* (`code/specs/fixtures/warrant-profile-hardware-v1/`, run by
//! `tests/profile_hardware.rs`) holds one positive and one negative document per row
//! of 3.5 and every refusal of section 6 with its message.  This file holds what a
//! document cannot say:
//!
//! * the **result type** of every row (the corpus only says "accepted"),
//! * the **cap** at 16, 17, 32 and 64, through every form that writes a width.  It is
//!   run under `cargo test` and under `cargo test --release` (the BUILD file does
//!   both): a guard that is a `debug_assert!` would pass the first and fail the second,
//! * the **narrowing** cases of 4.2: a static argument is range-checked as a `u64`
//!   before it is narrowed, so `2^32 + 1` is not width 1,
//! * the backstop: a hardware AST relabelled to another profile is still refused,
//! * a **pure v1 document that names a model `extract`** still checks (3.6),
//! * the explicit `Bits` arms of the wildcard audit (every operator that takes a
//!   sequence, an `Option`, a record, a list, ... is refused for a `Bits` operand).

use coding_adventures_warrant_grammar::bits::{BitsTy, MAX_BITS_WIDTH};
use coding_adventures_warrant_grammar::checker::{
    check_hardware, check_warrant, CheckedWarrantModule, CheckerError, CheckerErrorKind as K,
    DiagnosticCode as D, Type,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_document, parse_hardware_document, Declaration, ParserErrorKind, ParserLimits, Profile,
    TypeExpr, Version, WarrantFile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

fn with_file<R>(src: &str, hardware: bool, f: impl FnOnce(WarrantFile<'_>) -> R) -> R {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = if hardware {
        parse_hardware_document(&layout, &doc, ParserLimits::default())
    } else {
        parse_document(&layout, &doc, ParserLimits::default())
    }
    .unwrap_or_else(|e| panic!("parse: {e}\n{src}"));
    f(file)
}

/// A hardware document: the header, then `lines` indented two spaces.
fn hw(lines: &[&str]) -> String {
    let mut s = String::from("warrant t v1 profile hardware\n");
    for l in lines {
        s.push_str("  ");
        s.push_str(l);
        s.push('\n');
    }
    s
}

fn check(src: &str) -> Result<CheckedWarrantModule, CheckerError> {
    with_file(src, true, |f| check_hardware(&f))
}

fn ok(lines: &[&str]) -> CheckedWarrantModule {
    let src = hw(lines);
    check(&src).unwrap_or_else(|e| panic!("rejected: {e}\n{src}"))
}

fn err(lines: &[&str]) -> CheckerError {
    let src = hw(lines);
    check(&src).expect_err(&src)
}

/// The type of the body of `model m(<params>) -> <ret> = <body>`, with the declared
/// return type `ret` also stated, so a wrong guess is a checker error.
fn body_type(params: &str, ret: &str, body: &str) -> Type {
    ok(&[&format!("model m({params}) -> {ret} = {body}")]).models["m"]
        .body_type
        .clone()
}

fn code_of(lines: &[&str]) -> D {
    err(lines).code
}

// ── The result type of every row of 3.5 ─────────────────────────────────────

#[test]
fn every_row_of_3_5_has_its_result_type() {
    let b4 = Type::Bits(4);
    let ab = "a: Bits<4>, b: Bits<4>";
    for (params, ret, body, want) in [
        (ab, "Bits<4>", "a + b", b4.clone()),
        (ab, "Bits<4>", "a - b", b4.clone()),
        (ab, "Bits<4>", "bit_and(a, b)", b4.clone()),
        (ab, "Bits<4>", "bit_or(a, b)", b4.clone()),
        (ab, "Bits<4>", "bit_xor(a, b)", b4.clone()),
        ("a: Bits<4>", "Bits<4>", "bit_not(a)", b4.clone()),
        ("a: Bits<4>", "Bits<4>", "shl(a, 3)", b4.clone()),
        ("a: Bits<4>", "Bits<4>", "shr(a, 3)", b4.clone()),
        ("a: Bits<4>", "Bits<4>", "sar(a, 3)", b4.clone()),
        (ab, "Bool", "a == b", Type::Bool),
        (ab, "Bool", "a != b", Type::Bool),
        (ab, "Bool", "a < b", Type::Bool),
        (ab, "Bool", "a <= b", Type::Bool),
        (ab, "Bool", "a > b", Type::Bool),
        (ab, "Bool", "a >= b", Type::Bool),
        (
            "c: Bool, a: Bits<4>, b: Bits<4>",
            "Bits<4>",
            "if c then a else b",
            b4.clone(),
        ),
        ("a: Bits<4>", "Bits<2>", "extract<2,1>(a)", Type::Bits(2)),
        ("a: Bits<4>", "Bits<1>", "extract<3,3>(a)", Type::Bits(1)),
        ("a: Bits<4>", "Bits<4>", "extract<3,0>(a)", b4.clone()),
        (
            "a: Bits<3>, b: Bits<5>",
            "Bits<8>",
            "concat(a, b)",
            Type::Bits(8),
        ),
        ("a: Bits<4>", "Bits<9>", "zext<9>(a)", Type::Bits(9)),
        ("a: Bits<4>", "Bits<16>", "sext<16>(a)", Type::Bits(16)),
        ("a: Bits<4>", "Bits<4>", "zext<4>(a)", b4.clone()),
        ("a: Bits<4>", "Bool", "bit(a, 2)", Type::Bool),
        ("a: Bits<4>", "Nat", "to_nat(a)", Type::Nat),
        ("x: Nat", "Bits<4>", "to_bits<4>(x)", b4.clone()),
        ("", "Bits<4>", "bits<4>(9)", b4.clone()),
    ] {
        assert_eq!(body_type(params, ret, body), want, "{body}");
    }
}

#[test]
fn widths_one_to_the_cap_are_accepted_everywhere_a_width_is_written() {
    for n in 1..=MAX_BITS_WIDTH {
        let m = format!("m{n}");
        ok(&[
            &format!("model {m}(a: Bits<{n}>) -> Bits<{n}> = a + bits<{n}>(1)"),
            &format!(
                "model z{n}(a: Bits<{n}>) -> Bits<{MAX_BITS_WIDTH}> = zext<{MAX_BITS_WIDTH}>(a)"
            ),
            &format!(
                "model s{n}(a: Bits<{n}>) -> Bits<{MAX_BITS_WIDTH}> = sext<{MAX_BITS_WIDTH}>(a)"
            ),
            &format!("model t{n}(x: Nat) -> Bits<{n}> = to_bits<{n}>(x)"),
        ]);
    }
}

// ── The cap: 16 accepted; 17, 32, 64 refused, by every form (debug and release) ──

#[test]
fn the_cap_is_16_and_17_32_64_are_refused_by_every_form() {
    ok(&["model f(a: Bits<16>) -> Bits<16> = a"]);
    for w in [17u64, 32, 64] {
        // The type: refused by the parser (W0811), before the checker sees it.
        let src = hw(&[&format!("model f(a: Bits<{w}>) -> Bool = true")]);
        with_hw_parse_err(&src, "W0811");
        // The four forms that write a width in an expression: the checker (W0811).
        for body in [
            format!("bits<{w}>(0)"),
            format!("zext<{w}>(a)"),
            format!("sext<{w}>(a)"),
            format!("to_bits<{w}>(1)"),
        ] {
            let e = err(&[&format!("model f(a: Bits<4>) -> Bits<4> = {body}")]);
            assert_eq!(e.code, D::W0811, "{body}");
        }
    }
    // The cap is the one constant, and every bound agrees with it.
    assert_eq!(MAX_BITS_WIDTH, 16);
    assert!(BitsTy::new(16).is_some());
    for w in [17u32, 32, 64] {
        assert!(BitsTy::new(w).is_none(), "{w}");
    }
    // `concat` to the cap is fine, one past it is W0301 (a relation, not a width).
    ok(&["model f(a: Bits<9>, b: Bits<7>) -> Bits<16> = concat(a, b)"]);
    assert_eq!(
        code_of(&["model f(a: Bits<9>, b: Bits<8>) -> Bits<16> = concat(a, b)"]),
        D::W0301
    );
}

fn with_hw_parse_err(src: &str, code: &str) {
    with_hw_parse_err_inner(src, code)
}

fn with_hw_parse_err_inner(src: &str, code: &str) {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let e = parse_hardware_document(&layout, &doc, ParserLimits::default()).expect_err(src);
    assert_eq!(e.code(), code, "{src}");
}

#[test]
fn extract_bounds_are_zero_to_fifteen() {
    ok(&["model f(a: Bits<16>) -> Bits<1> = extract<15,15>(a)"]);
    ok(&["model f(a: Bits<16>) -> Bits<1> = extract<0,0>(a)"]);
    assert_eq!(
        code_of(&["model f(a: Bits<16>) -> Bits<1> = extract<16,16>(a)"]),
        D::W0811
    );
}

// ── Narrowing (4.2): each would wrap to a valid value if narrowed with `as` ─────

#[test]
fn a_static_argument_is_range_checked_before_it_is_narrowed() {
    for body in [
        "zext<4294967312>(a)", // 2^32 + 16 -> 16 under `as u32`
        "sext<4294967312>(a)",
        "to_bits<4294967297>(1)",   // 2^32 + 1 -> 1
        "extract<4294967299,0>(a)", // 2^32 + 3 -> 3
        "extract<0,4294967296>(a)", // 2^32 -> 0
        "bits<4294967297>(0)",
        "zext<18446744073709551615>(a)",
    ] {
        let e = err(&[&format!("model f(a: Bits<4>) -> Bits<4> = {body}")]);
        assert_eq!(e.code, D::W0811, "{body}");
    }
    // A literal VALUE wider than 2^32 is W0301 (a value, not a written width).
    for body in [
        "bits<4>(4294967296)",
        "bits<16>(4294967297)",
        "bits<4>(18446744073709551615)",
    ] {
        let e = err(&[&format!("model f() -> Bits<4> = {body}")]);
        assert_eq!(e.code, D::W0301, "{body}");
    }
}

#[test]
fn a_huge_shift_count_or_bit_index_is_a_valid_literal() {
    for n in ["0", "4", "16", "32", "4294967296", "18446744073709551615"] {
        ok(&[&format!(
            "model f(a: Bits<16>) -> Bits<16> = shl(a, {n}) + shr(a, {n}) + sar(a, {n})"
        )]);
        ok(&[&format!("model g(a: Bits<16>) -> Bool = bit(a, {n})")]);
    }
}

// ── Messages that are fixed text (also pinned, per file, by the corpus) ─────────

#[test]
fn the_w0811_messages_say_what_was_wrong() {
    let msg = |body: &str| {
        err(&[&format!("model f(a: Bits<4>, n: Nat) -> Bits<4> = {body}")]).to_string()
    };
    assert_eq!(
        msg("zext<17>(a)"),
        "W0811: a Bits width must be an integer literal in 1..=16"
    );
    assert_eq!(
        msg("extract<16,0>(a)"),
        "W0811: an extract bound must be an integer literal in 0..=15"
    );
    assert_eq!(
        msg("shl(a, n)"),
        "W0811: a shift count must be an integer literal"
    );
}

// ── A hardware AST relabelled, or built by hand: the checker's own backstop ─────

#[test]
fn a_hardware_ast_relabelled_to_another_profile_is_still_refused() {
    let src = hw(&["model f(a: Bits<4>) -> Bits<4> = a"]);
    for profile in [Profile::Pure, Profile::Algorithm] {
        with_file(&src, true, |mut file| {
            file.profile = profile;
            // The ordinary entry...
            let e = check_warrant(&file).expect_err("ordinary entry");
            assert_eq!(e.code, D::W0808, "{profile:?}");
            // ... and the hardware entry, which no longer sees the hardware profile.
            let e = check_hardware(&file).expect_err("hardware entry");
            assert_eq!(e.code, D::W0808, "{profile:?}");
            assert_eq!(
                e.to_string(),
                "W0808: a hardware construct needs `profile hardware` in the header"
            );
        });
    }
}

#[test]
fn a_hardware_ast_that_is_not_v1_is_refused() {
    // VER04w 2: a profile requires `v1`.  `version` is a public field, so a hardware
    // document edited to `v0` would otherwise check under the v0 rules (the v0
    // `match`, the legacy fixed-width literals) that section 3.5 was not written for.
    // It is W0801, the parser's code for "a profile on a v0 document".
    for body in ["zext<8>(a + bits<4>(1))", "zext<8>(a)"] {
        let src = hw(&[&format!("model f(a: Bits<4>) -> Bits<8> = {body}")]);
        with_file(&src, true, |mut file| {
            check_hardware(&file).expect("v1 checks");
            file.version = Version::V0;
            let e = check_hardware(&file).expect_err("v0 hardware AST");
            assert_eq!(e.code, D::W0801, "{body}");
            assert!(
                matches!(&e.kind, K::ProfileRefusal(m) if m == "a profile requires a `v1` document"),
                "{e}"
            );
            // The ordinary entry refuses a hardware document before it looks at the
            // version (the lane gate, W0809).
            assert_eq!(check_warrant(&file).expect_err("gate").code, D::W0809);
        });
    }
}

#[test]
fn a_v0_ast_cannot_reach_the_v0_match_with_a_bits_scrutinee() {
    // `typecheck_match` (the v0 `match`) has a `Bits` arm that no document reaches:
    // `Bits` needs the hardware profile (W0808 otherwise) and the hardware profile
    // needs `v1` (W0801).  Both ways in are closed, whichever field is edited.
    let src = hw(&["model f(a: Bits<4>) -> Nat = match a with _ -> 1"]);
    with_file(&src, true, |mut file| {
        file.version = Version::V0;
        assert_eq!(check_hardware(&file).expect_err("v0").code, D::W0801);
        file.profile = Profile::Pure;
        assert_eq!(check_hardware(&file).expect_err("v0 pure").code, D::W0808);
    });
}

#[test]
fn a_hand_built_width_is_range_checked_again() {
    let src = hw(&["model f(a: Bits<4>) -> Bits<4> = a"]);
    for bad in [0u32, 17, 32, 64, u32::MAX] {
        with_file(&src, true, |mut file| {
            let mut changed = false;
            for d in &mut file.declarations {
                if let Declaration::Model(m) = d {
                    m.params[0].param_type = TypeExpr::Bits {
                        width: bad,
                        span: (0, 0),
                    };
                    changed = true;
                }
            }
            assert!(changed);
            let e = check_hardware(&file).expect_err("hand-built width");
            assert_eq!(e.code, D::W0811, "{bad}");
        });
    }
}

// ── 3.6: the reserved names exist only in a hardware document ───────────────────

#[test]
fn a_pure_v1_document_may_name_a_model_extract() {
    for name in ["extract", "bits", "to_bits", "zext", "sext"] {
        let src = format!(
            "warrant t v1\n  model {name}(a: U8) -> U8 = a\n  model g(a: U8) -> U8 = {name}(a)\n  example e:\n    {name}(3u8) == 3u8\n"
        );
        with_file(&src, false, |file| {
            let checked = check_warrant(&file).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(checked.models.contains_key(name), "{name}");
        });
        // The same text with the profile is W0810, on the name.
        let hw_src = src.replacen("warrant t v1", "warrant t v1 profile hardware", 1);
        let doc = SourceDocument::admit(hw_src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let e = parse_hardware_document(&layout, &doc, ParserLimits::default()).expect_err(name);
        assert_eq!(e.code(), "W0810", "{name}");
    }
}

#[test]
fn in_a_pure_document_the_hardware_calls_are_ordinary_unbound_names() {
    // No `profile hardware`: `zext<8>(a)` is not a builtin there.
    let src = "warrant t v1\n  model f(a: U8) -> U8 = zext<8>(a)\n";
    with_file(src, false, |file| {
        let e = check_warrant(&file).expect_err("unbound");
        assert_eq!(e.code, D::W0202);
    });
}

// ── The wildcard audit: every consumer of a type refuses or handles `Bits` ──────

#[test]
fn bits_is_assignable_to_itself_and_nothing_else() {
    let (a, b) = (Type::Bits(4), Type::Bits(5));
    assert!(a.is_assignable_to(&a));
    assert!(!a.is_assignable_to(&b));
    for other in [Type::Int, Type::Nat, Type::Bool, Type::U8, Type::Bytes] {
        assert!(!a.is_assignable_to(&other), "{other:?}");
        assert!(!other.is_assignable_to(&a), "{other:?}");
        assert_eq!(Type::common_type(&a, &other), None, "{other:?}");
    }
    assert_eq!(Type::common_type(&a, &a), Some(a.clone()));
    assert_eq!(Type::common_type(&a, &b), None);
    assert_eq!(
        Type::common_type(
            &Type::Option(Box::new(a.clone())),
            &Type::Option(Box::new(b))
        ),
        None
    );
    assert_eq!(a.display_name(), "Bits<4>");
    assert_eq!(a.fixed(), None);
}

#[test]
fn every_sequence_and_numeric_builtin_refuses_a_bits_operand() {
    for body in [
        "len(a) == 0",
        "at(a, 0) == None",
        "take(a, 1) == a",
        "drop(a, 1) == a",
        "slice(a, 0, 1) == a",
        "to_list(a) == []",
        "to_bytes(a) == b\"\"",
        "to_int(a) == 0",
        "be_bytes(a) == b\"\"",
        "le_bytes(a) == b\"\"",
        "checked_add(a, a) == None",
        "checked_sub(a, a) == None",
        "checked_mul(a, a) == None",
        "unwrap_or(a, a) == a",
        "imin(a, a) == 0",
        "wrap<U8>(a) == 0u8",
        "widen<U8>(a) == 0u8",
        "try<U8>(a) == None",
        "from_be<U8>(a) == 0u8",
        "div(a, a) == None",
        "a.x == a",
        "a.0 == a",
        "concat(a, [a]) == a",
        "fixed<1>(a) == None",
    ] {
        let src = hw(&[
            "error E = A | B",
            &format!("model f(a: Bits<4>) -> Bool = {body}"),
        ]);
        let e = check(&src).expect_err(&src);
        assert!(
            matches!(e.code, D::W0301 | D::W0202),
            "{body}: {} ({:?})",
            e,
            e.code
        );
    }
}

#[test]
fn a_bits_scrutinee_is_opaque_to_match() {
    // Only a wildcard or a binder can take a Bits value (there are no literal
    // patterns); a constructor pattern is a mismatch.
    ok(&["model f(a: Bits<4>) -> Nat = match a with _ -> 1"]);
    ok(&["model f(a: Bits<4>) -> Nat = match a with x -> 1"]);
    for pat in [
        "None -> 1 | _ -> 2",
        "Some(x) -> 1 | _ -> 2",
        "true -> 1 | _ -> 2",
        "(x, y) -> 1 | _ -> 2",
        "Ok(x) -> 1 | _ -> 2",
        "Err(x) -> 1 | _ -> 2",
    ] {
        let e = err(&[&format!("model f(a: Bits<4>) -> Nat = match a with {pat}")]);
        assert_eq!(e.code, D::W0301, "{pat}");
    }
    // Inside an Option / Result / tuple it is opaque as well.
    ok(&["model f(a: Option<Bits<4>>) -> Nat = match a with Some(x) -> 1 | None -> 2"]);
    ok(&["model f(a: (Bits<4>, Bool)) -> Nat = match a with (_, true) -> 1 | (_, false) -> 2"]);
    let e = err(&["model f(a: Option<Bits<4>>) -> Nat = match a with Some(Some(x)) -> 1 | _ -> 2"]);
    assert_eq!(e.code, D::W0301);
}

#[test]
fn bits_inside_records_lists_tuples_and_results() {
    ok(&[
        "error E = A | B",
        "record R(x: Bits<4>, y: Bits<8>)",
        "variant V = P(a: Bits<2>) | Q",
        "model f(r: R) -> Bits<12> = concat(r.x, r.y)",
        "model g(l: List<Bits<4>>, i: Nat) -> Option<Bits<4>> = at(l, i)",
        "model h(t: (Bits<4>, Bool)) -> Bits<4> = t.0",
        "model k(a: Bits<4>) -> Result<Bits<4>, E> = Ok(a)",
        "model m(a: Bits<4>) -> Option<Bits<4>> = Some(a)",
        "model p(a: Bits<2>) -> V = P(a)",
        "model q(a: List<Bits<4>>) -> List<Bits<4>> = a",
        "model r(a: Bits<4>) -> Bool = forall b: Bits<4>. b == b",
    ]);
    let e = err(&["record R(x: Bits<4>)", "model f(a: Bits<5>) -> R = R(a)"]);
    assert_eq!(e.code, D::W0301);
}

#[test]
fn a_bits_alias_cycle_and_unknown_name_are_still_reported() {
    // `Bits` is a keyword only when followed by `<` (in a pure document it is an
    // ordinary name), and inside a hardware document an unknown type is still W0202.
    assert_eq!(code_of(&["model f(a: Nibble) -> Bool = true"]), D::W0202);
    ok(&[
        "model Nibble = Bits<4>",
        "model f(a: Nibble) -> Bool = true",
    ]);
}

#[test]
fn the_depth_budget_still_applies() {
    // A left-associated chain of `+` is `n` levels deep.  Since #21525 the
    // *parser* bounds the tree it builds by `max_depth` (64 by default,
    // VER04c "Budgets"), so a `Bits` chain behaves exactly like any other:
    // 64 terms parse and check, and the 65th term is refused by the parser
    // with `RecursionDepth` (W0001) before the checker is reached.  Longer
    // chains, up to 30 000 terms on a 2 MB debug thread, are covered for both
    // lanes in `tests/expression_depth.rs`.
    let chain = |terms: usize| {
        let mut body = String::from("a");
        for _ in 1..terms {
            body.push_str(" + a");
        }
        hw(&[&format!("model f(a: Bits<4>) -> Bits<4> = {body}")])
    };
    check(&chain(20)).expect("20 terms");
    check(&chain(64)).expect("64 terms: exactly the depth limit");

    let src = chain(65);
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let e = parse_hardware_document(&layout, &doc, ParserLimits::default())
        .expect_err("65 terms is one level past the parser's depth limit");
    assert_eq!(e.kind(), ParserErrorKind::RecursionDepth, "{e}");
    assert_eq!(e.code(), "W0001", "{e}");
}

#[test]
fn error_kind_carries_the_whole_message() {
    let e = err(&["model f(a: Bits<4>, b: Bits<4>) -> Bits<4> = a * b"]);
    assert!(
        matches!(&e.kind, K::BitsRule(m) if m == "multiplication on Bits is not in the hardware profile")
    );
    assert_eq!(e.code, D::W0301);
}

// ── The documentation examples are run through the real parser and checker ───────
//
// A specification or README snippet that no tool has read is a guess (it was W0001
// once: a `model` body on the line after its `=`).  So the examples are extracted
// from the files themselves and checked.

fn fenced_block_after(text: &str, marker: &str) -> String {
    let at = text
        .find(marker)
        .unwrap_or_else(|| panic!("marker `{marker}` not found"));
    let rest = &text[at..];
    let open = rest.find("```text\n").expect("a ```text block") + "```text\n".len();
    let body = &rest[open..];
    body[..body.find("```").expect("closing fence")].to_string()
}

fn repo_file(rel: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn the_readme_example_parses_and_checks() {
    let readme =
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md"))
            .expect("README.md");
    let doc = fenced_block_after(&readme, "### `Bits<N>` in the checker");
    check(&doc).unwrap_or_else(|e| panic!("README example rejected: {e}\n{doc}"));
}

#[test]
fn the_spec_example_of_3_1_is_byte_for_byte_the_fixture() {
    let spec = repo_file("code/specs/VER04w-warrant-bits.md");
    let doc = fenced_block_after(&spec, "### 3.1 A complete example");
    let fixture =
        repo_file("code/specs/fixtures/warrant-profile-hardware-v1/pos-nibble-alu.warrant");
    let fixture = fixture
        .strip_prefix("-- expect: ok\n")
        .expect("expect line");
    assert_eq!(doc, fixture);
    check(&doc).unwrap_or_else(|e| panic!("spec 3.1 example rejected: {e}"));
}
