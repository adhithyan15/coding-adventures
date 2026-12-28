//! The aggregate half of the catalogue (VER04y 14, "Differential"): one model per
//! aggregate form of VER04y 3.6, over a set of record and tuple shapes.
//!
//! ```text
//!   form          model, for a shape S with components k0, k1, ..
//!   identity      f(s: S) -> S = s
//!   construct     f(c0: C0, c1: C1, ..) -> S = R(c0, c1)       (or (c0, c1))
//!   project/k     f(s: S) -> Ck = s.k
//!   set/k         f(s: S, v: Ck) -> S = set<k>(s, v)
//!   eq, ne        f(a: S, b: S) -> Bool = a == b
//!   if            f(c: Bool, a: S, b: S) -> S = if c then a else b
//!   call          f(c: Bool, a: S, b: S) -> S = g(if c then a else b)
//! ```
//!
//! The third witness is again a closure written from the rule, not from the code under
//! test: a value of a shape is its leaves packed LSB first in declaration order, so
//! projecting component `k` is a shift and a mask, and `set` is a splice.

use super::diff::{Entry, Reference};

/// One component of a shape: its key, its type as written, and its leaf widths.
#[derive(Clone)]
struct Comp {
    key: &'static str,
    ty: &'static str,
    leaves: &'static [u32],
}

impl Comp {
    fn width(&self) -> u32 {
        self.leaves.iter().sum()
    }
}

/// A record (`ctor` is its name) or a tuple (`ctor` is empty).
struct Shape {
    id: &'static str,
    decls: &'static [&'static str],
    ty: &'static str,
    ctor: &'static str,
    comps: Vec<Comp>,
}

impl Shape {
    fn leaves(&self) -> Vec<u32> {
        self.comps
            .iter()
            .flat_map(|c| c.leaves.iter().copied())
            .collect()
    }

    fn width(&self) -> u32 {
        self.leaves().iter().sum()
    }

    /// Bit offset of component `k` within the flat value.
    fn offset(&self, k: usize) -> u32 {
        self.comps[..k].iter().map(Comp::width).sum()
    }
}

fn comp(key: &'static str, ty: &'static str, leaves: &'static [u32]) -> Comp {
    Comp { key, ty, leaves }
}

const ACC: &str = "record Acc(acc: Bits<4>, cy: Bool)";

fn shapes() -> Vec<Shape> {
    vec![
        Shape {
            id: "record",
            decls: &[ACC],
            ty: "Acc",
            ctor: "Acc",
            comps: vec![comp("acc", "Bits<4>", &[4]), comp("cy", "Bool", &[1])],
        },
        Shape {
            id: "nested-record",
            decls: &[ACC, "record Pair(lo: Acc, hi: Acc)"],
            ty: "Pair",
            ctor: "Pair",
            comps: vec![comp("lo", "Acc", &[4, 1]), comp("hi", "Acc", &[4, 1])],
        },
        Shape {
            id: "tuple",
            decls: &[],
            ty: "(Bits<3>, Bool)",
            ctor: "",
            comps: vec![comp("0", "Bits<3>", &[3]), comp("1", "Bool", &[1])],
        },
        Shape {
            id: "nested-tuple",
            decls: &[],
            ty: "((Bool, Bits<2>), Bits<3>)",
            ctor: "",
            comps: vec![
                comp("0", "(Bool, Bits<2>)", &[1, 2]),
                comp("1", "Bits<3>", &[3]),
            ],
        },
        Shape {
            id: "record-with-tuple",
            decls: &["record T(t: (Bits<3>, Bool), n: Bits<2>)"],
            ty: "T",
            ctor: "T",
            comps: vec![
                comp("t", "(Bits<3>, Bool)", &[3, 1]),
                comp("n", "Bits<2>", &[2]),
            ],
        },
        Shape {
            id: "tuple-with-record",
            decls: &[ACC],
            ty: "(Bool, Acc)",
            ctor: "",
            comps: vec![comp("0", "Bool", &[1]), comp("1", "Acc", &[4, 1])],
        },
        Shape {
            id: "record-with-alias",
            decls: &["model Nib = Bits<4>", "record N(x: Nib, y: Bits<2>)"],
            ty: "N",
            ctor: "N",
            comps: vec![comp("x", "Nib", &[4]), comp("y", "Bits<2>", &[2])],
        },
        // same-typed neighbours: only here can a wrong component of the right type
        // be picked, or two be swapped, without the types giving it away
        Shape {
            id: "twin-tuple",
            decls: &[],
            ty: "(Bits<4>, Bits<4>)",
            ctor: "",
            comps: vec![comp("0", "Bits<4>", &[4]), comp("1", "Bits<4>", &[4])],
        },
        Shape {
            id: "twin-nested-tuple",
            decls: &[],
            ty: "((Bits<2>, Bits<2>), (Bits<2>, Bits<2>))",
            ctor: "",
            comps: vec![
                comp("0", "(Bits<2>, Bits<2>)", &[2, 2]),
                comp("1", "(Bits<2>, Bits<2>)", &[2, 2]),
            ],
        },
        // over 16 input bits: sampled
        Shape {
            id: "wide-record",
            decls: &["record W(a: Bits<16>, b: Bits<9>, c: Bool)"],
            ty: "W",
            ctor: "W",
            comps: vec![
                comp("a", "Bits<16>", &[16]),
                comp("b", "Bits<9>", &[9]),
                comp("c", "Bool", &[1]),
            ],
        },
    ]
}

/// The leaf values `v[range]` packed LSB first.
fn pack(v: &[u128], widths: &[u32]) -> u128 {
    let mut out = 0;
    let mut at = 0;
    for (value, w) in v.iter().zip(widths) {
        out |= value << at;
        at += w;
    }
    out
}

fn mask(w: u32) -> u128 {
    (1u128 << w) - 1
}

pub fn doc(lines: &[&str]) -> String {
    let mut s = String::from("warrant t v1 profile hardware\n");
    for l in lines {
        s.push_str("  ");
        s.push_str(l);
        s.push('\n');
    }
    s
}

fn entry(id: String, decls: &[&str], lines: &[String], reference: Reference) -> Entry {
    let all: Vec<&str> = decls
        .iter()
        .copied()
        .chain(lines.iter().map(String::as_str))
        .collect();
    Entry {
        id,
        family: "aggregate",
        src: doc(&all),
        model: "f".to_string(),
        reference: Some(reference),
        expect_const: None,
    }
}

fn forms(s: &Shape) -> Vec<Entry> {
    let ty = s.ty;
    let leaves = s.leaves();
    let n = leaves.len();
    let w = s.width();
    let id = |form: &str| format!("aggregate/{}/{form}", s.id);
    let mut out = Vec::new();

    let widths = leaves.clone();
    out.push(entry(
        id("identity"),
        s.decls,
        &[format!("model f(s: {ty}) -> {ty} = s")],
        Box::new(move |v| pack(v, &widths)),
    ));

    let params: Vec<String> = s
        .comps
        .iter()
        .enumerate()
        .map(|(i, c)| format!("c{i}: {}", c.ty))
        .collect();
    let names: Vec<String> = (0..s.comps.len()).map(|i| format!("c{i}")).collect();
    let widths = leaves.clone();
    out.push(entry(
        id("construct"),
        s.decls,
        &[format!(
            "model f({}) -> {ty} = {}({})",
            params.join(", "),
            s.ctor,
            names.join(", ")
        )],
        Box::new(move |v| pack(v, &widths)),
    ));

    for (k, c) in s.comps.iter().enumerate() {
        let (off, cw, widths) = (s.offset(k), c.width(), leaves.clone());
        out.push(entry(
            id(&format!("project-{}", c.key)),
            s.decls,
            &[format!("model f(s: {ty}) -> {} = s.{}", c.ty, c.key)],
            Box::new(move |v| (pack(v, &widths) >> off) & mask(cw)),
        ));
        let (widths, cl) = (leaves.clone(), c.leaves);
        out.push(entry(
            id(&format!("set-{}", c.key)),
            s.decls,
            &[format!(
                "model f(s: {ty}, v: {}) -> {ty} = set<{}>(s, v)",
                c.ty, c.key
            )],
            Box::new(move |v| {
                let base = pack(&v[..n], &widths);
                (base & !(mask(cw) << off)) | (pack(&v[n..], cl) << off)
            }),
        ));
    }

    for (form, op, want_equal) in [("eq", "==", true), ("ne", "!=", false)] {
        let widths = leaves.clone();
        out.push(entry(
            id(form),
            s.decls,
            &[format!("model f(a: {ty}, b: {ty}) -> Bool = a {op} b")],
            Box::new(move |v| {
                u128::from((pack(&v[..n], &widths) == pack(&v[n..], &widths)) == want_equal)
            }),
        ));
    }
    for (form, lines) in [
        (
            "if",
            vec![format!(
                "model f(c: Bool, a: {ty}, b: {ty}) -> {ty} = if c then a else b"
            )],
        ),
        (
            "call",
            vec![
                format!("model g(x: {ty}) -> {ty} = x"),
                format!("model f(c: Bool, a: {ty}, b: {ty}) -> {ty} = g(if c then a else b)"),
            ],
        ),
    ] {
        let widths = leaves.clone();
        out.push(entry(
            id(form),
            s.decls,
            &lines,
            Box::new(move |v| {
                let picked = if v[0] == 1 { &v[1..=n] } else { &v[n + 1..] };
                pack(picked, &widths)
            }),
        ));
    }
    debug_assert!(w <= 32);
    out
}

/// Nested access, projection of a call, a tuple literal, chained `set` and aggregate
/// equality under `not`, written out by hand.
fn composites() -> Vec<Entry> {
    let pair = &[ACC, "record Pair(lo: Acc, hi: Acc)"];
    // leaves of a Pair: lo.acc(4) lo.cy(1) hi.acc(4) hi.cy(1)
    vec![
        entry(
            "aggregate/nested/field-field".into(),
            pair,
            &["model f(p: Pair) -> Bool = p.hi.cy".into()],
            Box::new(|v| v[3]),
        ),
        entry(
            "aggregate/nested/project-a-call".into(),
            pair,
            &[
                "model g(p: Pair) -> Pair = p".into(),
                "model f(p: Pair) -> Bits<4> = g(p).hi.acc".into(),
            ],
            Box::new(|v| v[2]),
        ),
        entry(
            "aggregate/nested/set-inside-set".into(),
            pair,
            &["model f(p: Pair) -> Pair = set<lo>(p, set<cy>(p.lo, p.hi.cy))".into()],
            Box::new(|v| v[0] | (v[3] << 4) | (v[2] << 5) | (v[3] << 9)),
        ),
        entry(
            "aggregate/nested/tuple-literal".into(),
            &[],
            &["model f(a: Bits<3>, c: Bool) -> (Bool, Bits<3>) = (c, a + a)".into()],
            Box::new(|v| v[1] | (((v[0] * 2) % 8) << 1)),
        ),
        entry(
            "aggregate/nested/tuple-index-of-tuple".into(),
            &[],
            &["model f(t: ((Bits<2>, Bool), Bits<3>)) -> Bool = t.0.1".into()],
            Box::new(|v| v[1]),
        ),
        entry(
            "aggregate/nested/tuple-set-index".into(),
            &[],
            &["model f(t: (Bool, Bits<3>), x: Bits<3>) -> (Bool, Bits<3>) = set<1>(t, x)".into()],
            Box::new(|v| v[0] | (v[2] << 1)),
        ),
        entry(
            "aggregate/nested/twin-tuple-literal".into(),
            &[],
            &["model f(a: Bits<3>, b: Bits<3>) -> (Bits<3>, Bits<3>) = (a, b)".into()],
            Box::new(|v| v[0] | (v[1] << 3)),
        ),
        entry(
            "aggregate/nested/twin-tuple-project-and-set".into(),
            &[],
            &["model f(t: (Bits<3>, Bits<3>)) -> (Bits<3>, Bits<3>) = set<0>(t, t.1)".into()],
            Box::new(|v| v[1] | (v[1] << 3)),
        ),
        entry(
            "aggregate/nested/eq-of-constructed".into(),
            &[ACC],
            &[
                "model f(a: Bits<4>, c: Bool) -> Bool = not (Acc(a, c) == Acc(a + bits<4>(1), c))"
                    .into(),
            ],
            Box::new(|_| 1),
        ),
    ]
}

/// The accumulator-and-carry machine of VER04y 4.4, as a `profile machine` document.
/// Its `step` has 10 input bits, so it is run exhaustively.
pub const ACC_CARRY: &str = "warrant acc_carry v1 profile machine
  record AccState(acc: Bits<4>, cy: Bool)
  record AccIn(add: Bool, b: Bits<4>)
  model acc_sum(s: AccState, e: AccIn) -> Bits<5> = (zext<5>(s.acc) + zext<5>(e.b) + (if s.cy then bits<5>(1) else bits<5>(0)))
  model acc_step(s: AccState, e: AccIn) -> AccState = (if e.add then AccState(extract<3,0>(acc_sum(s, e)), bit(acc_sum(s, e), 4)) else s)
  model acc_init(s: AccState) -> Bool = s == AccState(bits<4>(0), false)
  machine AccCarry:
    state AccState
    inputs AccIn
    init acc_init
    step acc_step
";

fn machine_entries() -> Vec<Entry> {
    // leaves: s.acc(4) s.cy(1) e.add(1) e.b(4)
    let step = Entry {
        id: "aggregate/machine/acc_step".into(),
        family: "aggregate",
        src: ACC_CARRY.to_string(),
        model: "acc_step".to_string(),
        reference: Some(Box::new(|v| {
            if v[2] == 1 {
                let sum = v[0] + v[3] + v[1];
                (sum & 15) | ((sum >> 4) << 4)
            } else {
                v[0] | (v[1] << 4)
            }
        })),
        expect_const: None,
    };
    let init = Entry {
        id: "aggregate/machine/acc_init".into(),
        family: "aggregate",
        src: ACC_CARRY.to_string(),
        model: "acc_init".to_string(),
        reference: Some(Box::new(|v| u128::from(v[0] == 0 && v[1] == 0))),
        expect_const: None,
    };
    vec![step, init]
}

/// Every aggregate model of the catalogue.
pub fn aggregates() -> Vec<Entry> {
    let mut all: Vec<Entry> = shapes().iter().flat_map(forms).collect();
    all.extend(composites());
    all.extend(machine_entries());
    all
}

/// Aggregate source mutants: a fault that only the wiring of a record can carry.
pub fn source_mutants() -> Vec<(String, String, String, &'static str)> {
    const P: &str = "record P(x: Bits<4>, y: Bits<4>)";
    let pairs: [(&str, &str, &str, &str); 6] = [
        (
            "set-other-field",
            "model f(p: P, v: Bits<4>) -> P = set<x>(p, v)",
            "model f(p: P, v: Bits<4>) -> P = set<y>(p, v)",
            "set<x> to set<y>",
        ),
        (
            "constructor-order",
            "model f(a: Bits<4>, b: Bits<4>) -> P = P(a, b)",
            "model f(a: Bits<4>, b: Bits<4>) -> P = P(b, a)",
            "constructor arguments swapped",
        ),
        (
            "projection",
            "model f(p: P) -> Bits<4> = p.x",
            "model f(p: P) -> Bits<4> = p.y",
            "p.x to p.y",
        ),
        (
            "tuple-index",
            "model f(t: (Bits<4>, Bits<4>)) -> Bits<4> = t.0",
            "model f(t: (Bits<4>, Bits<4>)) -> Bits<4> = t.1",
            "t.0 to t.1",
        ),
        (
            "record-eq",
            "model f(a: P, b: P) -> Bool = a == b",
            "model f(a: P, b: P) -> Bool = a != b",
            "record == to !=",
        ),
        (
            "record-if",
            "model f(c: Bool, a: P, b: P) -> P = if c then a else b",
            "model f(c: Bool, a: P, b: P) -> P = if c then b else a",
            "record if arms",
        ),
    ];
    pairs
        .iter()
        .map(|(id, a, b, what)| ((*id).to_string(), doc(&[P, a]), doc(&[P, b]), *what))
        .collect()
}
