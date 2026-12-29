//! VER04y section 14: the hostile inputs whose diagnostic the front end owns, one table row each.
//!
//! A `.warrant` document is untrusted. Section 14 lists what must happen to each hostile one:
//! **one diagnostic, with the specified code**, and never a panic, a hang or an allocation that
//! grows with a number the attacker chose. This file is the front end's share of that list
//! (parser, checker, lane gate and the source budget). The rows the bit-blaster and the
//! discharge own are tables of their own, in `warrant-bitblast/tests` and
//! `warrant-machine/tests/hostile.rs`.
//!
//! ```text
//!   Row { name, source, want }  --> admit -> layout -> parse -> check  --> exactly `want`
//!                                   (a panic is a failed row, not a failed run)
//! ```
//!
//! `want` is a code, or `ok` for the accepted side of a limit (every limit is tested at the
//! limit and one past it, so a refusal cannot be "everything is refused").
//!
//! Where the code that exists differs from the one section 14 names, the row says so in its
//! name (`as built`) and VER04y 14.1 records it. No code is invented here.

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_warrant_grammar::checker::{
    check_hardware, check_hardware_with_machine_limits, CheckerLimits, MachineLimits,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_document, parse_hardware_document, refuse_in_lane, Lane, ParserLimits, Profile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceErrorKind, SourceLimits};

const HDR: &str = "warrant t v1 profile machine\n";
const TWO_CLOCK: &str = include_str!(
    "../../../../specs/fixtures/warrant-profile-machine-check-v1/pos-refines-two-clock.warrant"
);

struct Row {
    name: String,
    source: String,
    want: &'static str,
    /// Check with the machine limits at their ceilings instead of the defaults.
    ceilings: bool,
}

fn row(name: impl Into<String>, source: impl Into<String>, want: &'static str) -> Row {
    Row {
        name: name.into(),
        source: source.into(),
        want,
        ceilings: false,
    }
}

fn at_ceilings(mut r: Row) -> Row {
    r.ceilings = true;
    r
}

/// The code of the first refusal, or `ok`.
fn outcome(source: &str, ceilings: bool) -> String {
    let doc = match SourceDocument::admit(source.as_bytes(), SourceLimits::default()) {
        Ok(d) => d,
        Err(e) => return e.code().to_string(),
    };
    let layout = match capture_layout(&doc, LayoutLimits::default()) {
        Ok(l) => l,
        Err(e) => return e.to_string(),
    };
    let file = match parse_hardware_document(&layout, &doc, ParserLimits::default()) {
        Ok(f) => f,
        Err(e) => return e.code().to_string(),
    };
    let checked = if ceilings {
        check_hardware_with_machine_limits(
            &file,
            CheckerLimits::default(),
            MachineLimits::ceilings(),
        )
    } else {
        check_hardware(&file)
    };
    match checked {
        Ok(_) => "ok".to_string(),
        Err(e) => e.code.to_string(),
    }
}

/// Run every row; report all failures at once.
fn run(rows: Vec<Row>) {
    let failures: Vec<String> = rows
        .iter()
        .filter_map(|r| {
            let got = catch_unwind(AssertUnwindSafe(|| outcome(&r.source, r.ceilings)))
                .unwrap_or_else(|_| "PANIC".to_string());
            (got != r.want).then(|| format!("{}: want {}, got {got}", r.name, r.want))
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// `source` with `from` replaced by `to`; `from` must occur, so an edit cannot silently no-op.
fn edit(source: &str, from: &str, to: &str) -> String {
    assert!(source.contains(from), "no {from:?}");
    source.replacen(from, to, 1)
}

// ---------------------------------------------------------------- aggregates --

/// A machine whose state is `state`, declared by `types`.
fn state_doc(types: &str, state: &str) -> String {
    format!(
        "{HDR}{types}  record I(x: Bits<4>)\n  model s_init(s: {state}) -> Bool = true\n  model s_step(s: {state}, e: I) -> {state} = s\n  machine M:\n    state {state}\n    inputs I\n    init s_init\n    step s_step\n"
    )
}

fn fields(n: usize, ty: &str) -> String {
    (0..n)
        .map(|i| format!("f{i}: {ty}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn record(name: &str, n: usize, ty: &str) -> String {
    format!("  record {name}({})\n", fields(n, ty))
}

/// `depth` records, each holding the next: a state nested `depth` deep.
fn nested(depth: usize) -> String {
    let mut types = String::from("  record N0(a: Bool)\n");
    for i in 1..depth {
        types.push_str(&format!("  record N{i}(a: N{})\n", i - 1));
    }
    state_doc(&types, &format!("N{}", depth - 1))
}

/// A leaf at the end of a path of three names of the given lengths.
fn path_doc(len: usize) -> String {
    let (a, b, c) = ("a".repeat(len), "b".repeat(len), "c".repeat(len));
    state_doc(
        &format!("  record L3({c}: Bool)\n  record L2({b}: L3)\n  record L1({a}: L2)\n"),
        "L1",
    )
}

#[test]
fn aggregates() {
    let tuple = |n: usize| {
        state_doc(
            &format!("  model P = ({})\n", vec!["Bool"; n].join(", ")),
            "P",
        )
    };
    let bits_state = |extra: &str| {
        state_doc(
            &format!("  record Big({}{extra})\n", fields(16, "Bits<16>")),
            "Big",
        )
    };
    let eight = |extra: &str| {
        let r8 = record("R8", 8, "Bits<16>");
        let gs = (0..8)
            .map(|i| format!("g{i}: R8"))
            .collect::<Vec<_>>()
            .join(", ");
        state_doc(&format!("{r8}  record Big({gs}{extra})\n"), "Big")
    };
    let dag = format!(
        "{}{}{}{}",
        record("R0", 32, "Bool"),
        record("R1", 32, "R0"),
        record("R2", 32, "R1"),
        record("R3", 32, "R2"),
    );
    let field =
        |ty: &str, decls: &str| state_doc(&format!("{decls}  record Box(o: {ty})\n"), "Box");
    let long_path = path_doc(128);
    // Three names of 128 bytes and two dots: a canonical path of 386 bytes.
    run(vec![
        row("depth 4 accepted", nested(4), "ok"),
        row("depth 5 refused", nested(5), "W0817"),
        row(
            "32 fields accepted",
            state_doc(&record("Big", 32, "Bool"), "Big"),
            "ok",
        ),
        // "Existing": the parser's MAX_FIELDS bound, reported as a parse error (W0001).
        row(
            "33 fields refused",
            state_doc(&record("Big", 33, "Bool"), "Big"),
            "W0001",
        ),
        row("8-tuple accepted", tuple(8), "ok"),
        row("9-tuple refused", tuple(9), "W0001"),
        row("leaf bits at the default, 256", bits_state(""), "ok"),
        row("leaf bits default + 1", bits_state(", x: Bool"), "W0817"),
        at_ceilings(row("leaf bits at the ceiling, 1024", eight(""), "ok")),
        at_ceilings(row("leaf bits ceiling + 1", eight(", x: Bool"), "W0817")),
        row("32^4 leaves: a shared DAG", state_doc(&dag, "R3"), "W0817"),
        at_ceilings(row(
            "32^4 leaves at the ceilings",
            state_doc(&dag, "R3"),
            "W0817",
        )),
        row("a canonical path over 300 bytes", long_path, "W0817"),
        row("a field of List", field("List<Bool>", ""), "W0817"),
        row("a field of Option", field("Option<Bool>", ""), "W0817"),
        row("a field of Nat", field("Nat", ""), "W0817"),
        row(
            "a field of a variant",
            field("V", "  variant V = P | Q\n"),
            "W0817",
        ),
        row(
            "a record containing itself",
            state_doc("  record R(a: R)\n", "R"),
            "W0203",
        ),
    ]);
}

// ----------------------------------------------------------------- equality, set --

#[test]
fn equality_and_set() {
    let hw = |body: &str| format!("warrant t v1 profile hardware\n{body}\n");
    let two = "  record A(a: Bool)\n  record B(a: Bool)";
    let acc = "  record R(acc: Bits<4>, cy: Bool)";
    let set = |call: &str| hw(&format!("{acc}\n  model f(s: R, b: Bool) -> R = {call}"));
    run(vec![
        row(
            "== across two record types",
            hw(&format!("{two}\n  model f(a: A, b: B) -> Bool = a == b")),
            "W0301",
        ),
        row(
            "== across a record and a tuple",
            hw(&format!(
                "{two}\n  model f(a: A, b: (Bool, Bool)) -> Bool = a == b"
            )),
            "W0301",
        ),
        row(
            "< on a record",
            hw(&format!("{two}\n  model f(a: A, b: A) -> Bool = a < b")),
            "W0301",
        ),
        row("set<nope>", set("set<nope>(s, b)"), "W0301"),
        row(
            "set<acc> with a wider value",
            set("set<acc>(s, bits<5>(1))"),
            "W0301",
        ),
        // As built: a computed static argument is a parse error, the existing rule for
        // `extract<1+1,0>`; a W0811 is what a non-literal `bit` index gets in `abs`.
        row("set<1+1> (as built)", set("set<1+1>(s, b)"), "W0001"),
        row("set<(acc)> (as built)", set("set<(acc)>(s, b)"), "W0001"),
        row(
            "set<3> on a 2-tuple",
            hw("  model f(s: (Bool, Bool)) -> (Bool, Bool) = set<3>(s, true)"),
            "W0301",
        ),
        row(
            "`set` as a model name",
            hw("  model set(a: Bool) -> Bool = a"),
            "W0810",
        ),
    ]);
}

// ----------------------------------------------------------------------- machine --

/// A machine with all six rows, so that each can be dropped, doubled or misspelled.
fn machine_doc(rows: &[&str]) -> String {
    let body: String = rows.iter().map(|r| format!("    {r}\n")).collect();
    format!(
        "{HDR}  record S(a: Bits<4>)\n  record I(x: Bits<4>)\n  model s_init(s: S) -> Bool = true\n  model s_step(s: S, e: I) -> S = s\n  model s_inv(s: S) -> Bool = true\n  model s_out(s: S) -> S = s\n  machine M:\n{body}"
    )
}

const ROWS: [&str; 6] = [
    "state S",
    "inputs I",
    "init s_init",
    "step s_step",
    "out s_out",
    "inv s_inv",
];

#[test]
fn machine_declarations() {
    let mut rows = vec![row("all six rows", machine_doc(&ROWS), "ok")];
    for (k, r) in ROWS.iter().enumerate() {
        let word = r.split(' ').next().unwrap_or_default();
        // `out` and `inv` are optional rows: leaving them out is accepted.
        if k < 4 {
            let mut less = ROWS.to_vec();
            less.remove(k);
            rows.push(row(
                format!("`{word}` missing"),
                machine_doc(&less),
                "W0815",
            ));
        }
        let mut twice = ROWS.to_vec();
        twice.push(r);
        rows.push(row(
            format!("`{word}` doubled"),
            machine_doc(&twice),
            "W0815",
        ));
        let bad = r.replacen(word, &format!("{word}x"), 1);
        let mut misspelled = ROWS.to_vec();
        misspelled[k] = &bad;
        rows.push(row(
            format!("`{word}` misspelled"),
            machine_doc(&misspelled),
            "W0815",
        ));
    }
    let good = machine_doc(&ROWS);
    rows.push(row(
        "step result is a different record",
        edit(
            &edit(&good, "  record I(", "  record T(a: Bits<4>)\n  record I("),
            "-> S = s\n",
            "-> T = T(s.a)\n",
        ),
        "W0815",
    ));
    rows.push(row(
        "init returns Bits<1>",
        edit(&good, "-> Bool = true", "-> Bits<1> = bits<1>(1)"),
        "W0815",
    ));
    rows.push(row(
        "inputs is a Nat",
        edit(
            &edit(&good, "inputs I", "inputs Count"),
            "  record I(",
            "  model Count = Nat\n  record I(",
        ),
        "W0817",
    ));
    rows.push(row(
        "a machine named like a model",
        edit(&good, "machine M:", "machine s_step:"),
        "W0201",
    ));
    let many = |n: usize| {
        let base = machine_doc(&ROWS);
        let (head, _) = base.split_once("  machine M:\n").unwrap_or((&base, ""));
        let mut d = head.to_string();
        for i in 0..n {
            d.push_str(&format!("  machine M{i}:\n"));
            for r in &ROWS[..4] {
                d.push_str(&format!("    {r}\n"));
            }
        }
        d
    };
    rows.push(row("64 machines", many(64), "ok"));
    rows.push(row("65 machines", many(65), "W0602"));
    rows.push(row(
        "`machine` in a `profile hardware` document",
        edit(&good, "profile machine", "profile hardware"),
        "W0814",
    ));
    run(rows);
}

// ----------------------------------------------------------------- refines, abs --

#[test]
fn refines_claims() {
    let e = |from: &str, to: &str| edit(TWO_CLOCK, from, to);
    let steps = |v: &str| e("    steps    2\n", &format!("    steps    {v}\n"));
    // Arity off by one, both ways, on each indexed row.  The checker names the row, so the
    // edit is to the model the row names.
    let ext1 = "model ext1(i1: AccIn) -> AccIn = i1";
    let ext2 = "model ext2(i1: AccIn, i2: AccIn) -> AccIn = i1";
    let done1 = "model no_add(a: AccState, i1: AccIn) -> Bool = not i1.add";
    let done2 = "model always2(a: AccState, i1: AccIn, i2: AccIn) -> Bool = true";
    let obs1 = "model obs1(a: AccState) -> Acc2Out = Acc2Out(false, a.acc)";
    let obs2 = "model obs2(a: AccState, i1: AccIn) -> Acc2Out = Acc2Out(true, a.acc)";
    let arity = vec![
        (
            "ext 1, one more",
            e(ext1, "model ext1(i1: AccIn, i2: AccIn) -> AccIn = i1"),
        ),
        (
            "ext 2, one less",
            e(ext2, "model ext2(i1: AccIn) -> AccIn = i1"),
        ),
        (
            "done 1, one more",
            e(
                done1,
                "model no_add(a: AccState, i1: AccIn, i2: AccIn) -> Bool = not i1.add",
            ),
        ),
        (
            "done 1, one less",
            e(done1, "model no_add(a: AccState) -> Bool = true"),
        ),
        (
            "done 2, one less",
            e(
                done2,
                "model always2(a: AccState, i1: AccIn) -> Bool = true",
            ),
        ),
        (
            "obs 1, one more",
            e(
                obs1,
                "model obs1(a: AccState, i1: AccIn) -> Acc2Out = Acc2Out(false, a.acc)",
            ),
        ),
        (
            "obs 2, one more",
            e(
                obs2,
                "model obs2(a: AccState, i1: AccIn, i2: AccIn) -> Acc2Out = Acc2Out(true, a.acc)",
            ),
        ),
        (
            "obs 2, one less",
            e(
                obs2,
                "model obs2(a: AccState) -> Acc2Out = Acc2Out(true, a.acc)",
            ),
        ),
    ];
    let mut rows = vec![
        row("the two-clock claim", TWO_CLOCK, "ok"),
        row("steps 0", steps("0"), "W0816"),
        row("steps 9", steps("9"), "W0816"),
        row("steps 1 + 1", steps("1 + 1"), "W0816"),
        row("steps names a model", steps("two"), "W0816"),
        row(
            "done 3 with steps 2",
            e(
                "    done 1 no_add\n",
                "    done 1 no_add\n    done 3 always2\n",
            ),
            "W0816",
        ),
        row(
            "ext 1 twice",
            e("    ext 1 ext1\n", "    ext 1 ext1\n    ext 1 ext1\n"),
            "W0816",
        ),
        row("obs without out", e("    out acc2_out\n", ""), "W0816"),
        row("a missing obs with out", e("    obs 2 obs2", ""), "W0816"),
        row(
            "impl equal to spec",
            e("impl     AccCarry2", "impl     AccCarry"),
            "W0816",
        ),
        row(
            "impl netlist",
            e("impl     AccCarry2", "impl     netlist n"),
            "W0816",
        ),
    ];
    rows.extend(
        arity
            .into_iter()
            .map(|(n, s)| row(format!("arity: {n}"), s, "W0816")),
    );
    run(rows);
}

#[test]
fn abstractions() {
    let wire = "model acc2_abs(s: Acc2State) -> AccState = AccState(s.acc, s.cy)";
    let abs = |body: &str| {
        edit(
            TWO_CLOCK,
            wire,
            &format!("model acc2_abs(s: Acc2State) -> AccState = {body}"),
        )
    };
    let control = "    control  phase lo c2 hib\n";
    run(vec![
        row("a literal", abs("AccState(bits<4>(0), s.cy)"), "W0816"),
        row("+", abs("AccState(s.acc + bits<4>(1), s.cy)"), "W0816"),
        row(
            "if",
            abs("AccState(if s.cy then s.acc else s.acc, s.cy)"),
            "W0816",
        ),
        row(
            "a model call",
            edit(
                &abs("same(AccState(s.acc, s.cy))"),
                "  model not_phase",
                "  model same(a: AccState) -> AccState = a\n  model not_phase",
            ),
            "W0816",
        ),
        row("set", abs("set<cy>(AccState(s.acc, s.cy), s.cy)"), "W0816"),
        row(
            "bit(x, 7) on a 4-bit leaf",
            abs("AccState(s.acc, bit(s.acc, 7))"),
            "W0816",
        ),
        row(
            "a partly mapped leaf",
            abs("AccState(zext<4>(extract<1,0>(s.acc)), s.cy)"),
            "W0816",
        ),
        row(
            "a spec bit fed twice",
            abs("AccState(s.acc, bit(s.acc, 0))"),
            "W0816",
        ),
        row("a spec bit with no source", abs("AccState(s.acc)"), "W0301"),
        row(
            "an impl bit in neither abs nor control",
            edit(TWO_CLOCK, control, "    control  phase lo c2\n"),
            "W0816",
        ),
        row(
            "a control leaf abs reads",
            edit(TWO_CLOCK, control, "    control  phase lo c2 hib acc\n"),
            "W0816",
        ),
        row(
            "extract<3,0> of a concat is wiring",
            abs("AccState(extract<3,0>(concat(s.acc, s.acc)), s.cy)"),
            "ok",
        ),
    ]);
}

// --------------------------------------------------- the refused edits of 6.4 --

#[test]
fn the_front_end_edits_of_6_4() {
    let e = |from: &str, to: &str| edit(TWO_CLOCK, from, to);
    let wire = "AccState(s.acc, s.cy)           -- wiring";
    run(vec![
        row(
            "abs does arithmetic",
            e(wire, "AccState(s.acc + bits<4>(0), s.cy)"),
            "W0816",
        ),
        row(
            "control omitted",
            e("    control  phase lo c2 hib\n", ""),
            "W0816",
        ),
        row("done 2 missing", e("    done 2 always2\n", ""), "W0816"),
        row(
            "obs 2 takes (a, i1, i2)",
            e(
                "model obs2(a: AccState, i1: AccIn)",
                "model obs2(a: AccState, i1: AccIn, i2: AccIn)",
            ),
            "W0816",
        ),
        row(
            "abs reads bit 7",
            e(wire, "AccState(s.acc, bit(s.acc, 7))"),
            "W0816",
        ),
        row(
            "abs reads half of acc",
            e(wire, "AccState(zext<4>(extract<1,0>(s.acc)), s.cy)"),
            "W0816",
        ),
        row(
            "steps 1 with rows of clock 2",
            e("    steps    2\n", "    steps    1\n"),
            "W0816",
        ),
        row(
            "an Option field",
            edit(
                &edit(
                    &e("hib: Bits<2>)", "hib: Bits<2>, o: Option<Bits<2>>)"),
                    "s.lo, s.c2, s.hib)",
                    "s.lo, s.c2, s.hib, s.o)",
                ),
                "extract<3,2>(e.b))",
                "extract<3,2>(e.b), s.o)",
            ),
            "W0817",
        ),
    ]);
}

// ------------------------------------------------------------ lanes and budgets --

/// The code each ordinary Rust entry gives, and what the hardware entry says about `source`.
fn parsed(source: &str) -> Result<(), String> {
    let doc = SourceDocument::admit(source.as_bytes(), SourceLimits::default())
        .map_err(|e| e.code().to_string())?;
    let layout = capture_layout(&doc, LayoutLimits::default()).map_err(|e| e.to_string())?;
    parse_document(&layout, &doc, ParserLimits::default())
        .map(|_| ())
        .map_err(|e| e.code().to_string())
}

#[test]
fn the_lane_gate_and_the_source_budget() {
    // The ordinary (non-hardware) Rust parser, and every ordinary Rust lane, refuse the
    // profile with W0809.  The TypeScript lanes and the Python oracle are slice 8.
    assert_eq!(parsed(TWO_CLOCK), Err("W0809".to_string()));
    let doc = SourceDocument::admit(TWO_CLOCK.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let mut file = parse_hardware_document(&layout, &doc, ParserLimits::default()).unwrap();
    for lane in Lane::ALL {
        let e = refuse_in_lane(&file, lane).expect_err(lane.id());
        assert_eq!((e.code(), e.lane), ("W0809", lane));
    }
    // A machine AST relabelled hardware is refused (W0814), and relabelled back it checks.
    assert!(check_hardware(&file).is_ok());
    file.profile = Profile::Hardware;
    assert_eq!(
        check_hardware(&file)
            .map(|_| ())
            .map_err(|e| e.code.to_string()),
        Err("W0814".into())
    );
    file.profile = Profile::Machine;
    assert!(check_hardware(&file).is_ok());

    // 10 MB of source: refused by the existing source budget, before anything is scanned.
    let huge = format!(
        "{HDR}{}",
        "-- padding padding padding\n".repeat(10 * 1024 * 1024 / 27)
    );
    assert!(huge.len() > 9 * 1024 * 1024);
    let e = SourceDocument::admit(huge.as_bytes(), SourceLimits::default()).map(|_| ());
    assert_eq!(e.map_err(|e| e.kind()), Err(SourceErrorKind::SourceBytes));
    run(vec![
        row(
            "profile machine on v0",
            "warrant m profile machine\n  model f(a: Bool) -> Bool = a\n",
            "W0801",
        ),
        row("a 10 MB source", huge, "W0001"),
    ]);
}
