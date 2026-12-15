//! The model catalogue of VER04w 13.1: generated per-operator models (one per row of
//! 5.1 per width), the hand-written composites of `code/specs/hardware/`, and seeded
//! random well-typed expressions.  All of it is source text, through the real parser.
//!
//! Every per-operator entry carries a **third witness**: a plain closure on `u128`
//! written from the table of 5.1 and not from `warrant-grammar/src/bits.rs`.  Two
//! implementations that share one misreading of the specification agree with each
//! other; the closure is what catches that.
//!
//! ```text
//!   N = 4:  a = 1001 (9)
//!   sgn(a)  = 9 - 16 = -7                (two's complement reading)
//!   sar(a, 1) = floor(-7 / 2) mod 16 = -4 mod 16 = 12      (1100)
//!   sext<8>(a) = -7 mod 256 = 249                          (11111001)
//! ```

use super::diff::{Entry, Reference};
use super::doc::repo_root;
use super::rng::Rng;

fn pow2(n: u32) -> u128 {
    1u128 << n
}

fn doc(model_line: &str) -> String {
    format!("warrant t v1 profile hardware\n  {model_line}\n")
}

/// `sgn(v)` of an `n`-bit value: the two's-complement reading (5.1).
fn sgn(n: u32, v: u128) -> i128 {
    if v >= pow2(n - 1) {
        v as i128 - pow2(n) as i128
    } else {
        v as i128
    }
}

fn entry(
    id: String,
    family: &'static str,
    model_line: String,
    reference: Reference,
    expect_const: Option<u32>,
) -> Entry {
    Entry {
        id,
        family,
        src: doc(&model_line),
        model: "f".to_string(),
        reference: Some(reference),
        expect_const,
    }
}

fn mask(n: u32) -> u32 {
    ((1u64 << n) - 1) as u32
}

/// The shift counts and bit indices of 13.1, de-duplicated at each width: the `n >= N`
/// rows and the `u32` cast trap of 5.2 item 1 are always exercised.
pub fn counts(n: u32) -> Vec<u64> {
    let mut v: Vec<u64> = vec![
        0,
        1,
        u64::from(n) - 1,
        u64::from(n),
        u64::from(n) + 1,
        2 * u64::from(n),
        15,
        16,
        17,
        32,
        4_294_967_296,
        18_446_744_073_709_551_615,
    ];
    v.sort_unstable();
    v.dedup();
    v
}

// ----------------------------------------------------------- one-operand forms ----

/// Every one-operand form at width `n`: `bit_not`, the shifts, `bit`, `extract`, `zext`
/// and `sext`, with every static argument swept.
pub fn one_operand(n: u32) -> Vec<Entry> {
    let ty = format!("Bits<{n}>");
    let m = pow2(n) - 1;
    let mut out = Vec::new();
    out.push(entry(
        format!("bit_not/n{n}"),
        "bit_not",
        format!("model f(a: {ty}) -> {ty} = bit_not(a)"),
        Box::new(move |v| m - v[0]),
        Some(0),
    ));
    for c in counts(n) {
        let nn = u128::from(n);
        let huge = u128::from(c);
        // shl: (a * 2^c) mod 2^N, zero once c >= N.  Low min(c, N) bits are constant 0.
        let low_const = mask(c.min(u64::from(n)) as u32);
        out.push(entry(
            format!("shl/n{n}/c{c}"),
            "shl",
            format!("model f(a: {ty}) -> {ty} = shl(a, {c})"),
            Box::new(move |v| if huge >= nn { 0 } else { (v[0] << huge) & m }),
            Some(low_const),
        ));
        // shr: floor(a / 2^c), zero once c >= N.  High min(c, N) bits are constant 0.
        let high_const = mask(n) & !mask(n - (c.min(u64::from(n)) as u32));
        out.push(entry(
            format!("shr/n{n}/c{c}"),
            "shr",
            format!("model f(a: {ty}) -> {ty} = shr(a, {c})"),
            Box::new(move |v| if huge >= nn { 0 } else { v[0] >> huge }),
            Some(high_const),
        ));
        // sar: floor(sgn(a) / 2^min(c, N-1)) mod 2^N.  No bit is ever constant: the
        // fill is the sign, and the sign varies.
        out.push(entry(
            format!("sar/n{n}/c{c}"),
            "sar",
            format!("model f(a: {ty}) -> {ty} = sar(a, {c})"),
            Box::new(move |v| {
                let k = huge.min(nn - 1) as u32;
                (sgn(n, v[0]).div_euclid(1i128 << k)).rem_euclid(pow2(n) as i128) as u128
            }),
            Some(0),
        ));
        // bit(a, c): false for c >= N.
        out.push(entry(
            format!("bit/n{n}/i{c}"),
            "bit",
            format!("model f(a: {ty}) -> Bool = bit(a, {c})"),
            Box::new(move |v| if huge >= nn { 0 } else { (v[0] >> huge) & 1 }),
            Some(u32::from(huge >= nn)),
        ));
    }
    // extract<hi,lo>: every pair 0 <= lo <= hi < N.
    for hi in 0..n {
        for lo in 0..=hi {
            let w = hi - lo + 1;
            out.push(entry(
                format!("extract/n{n}/h{hi}l{lo}"),
                "extract",
                format!("model f(a: {ty}) -> Bits<{w}> = extract<{hi},{lo}>(a)"),
                Box::new(move |v| (v[0] >> lo) % pow2(w)),
                Some(0),
            ));
        }
    }
    // zext<M> and sext<M>: every target M in N..=16.
    for to in n..=16 {
        let high = mask(to) & !mask(n);
        out.push(entry(
            format!("zext/n{n}/m{to}"),
            "zext",
            format!("model f(a: {ty}) -> Bits<{to}> = zext<{to}>(a)"),
            Box::new(|v| v[0]),
            Some(high),
        ));
        out.push(entry(
            format!("sext/n{n}/m{to}"),
            "sext",
            format!("model f(a: {ty}) -> Bits<{to}> = sext<{to}>(a)"),
            Box::new(move |v| sgn(n, v[0]).rem_euclid(pow2(to) as i128) as u128),
            Some(0),
        ));
    }
    out
}

// ----------------------------------------------------------- two-operand forms ----

/// Every two-operand form at width `n`: `+ - == != < <= > >=`, `bit_and`, `bit_or`,
/// `bit_xor`, and `if c then a else b` (which has a `Bool` first operand).
pub fn two_operand(n: u32) -> Vec<Entry> {
    let ty = format!("Bits<{n}>");
    let md = pow2(n);
    let mut out = Vec::new();
    let arith: [(&str, &'static str, Reference); 5] = [
        ("a + b", "add", Box::new(move |v| (v[0] + v[1]) % md)),
        ("a - b", "sub", Box::new(move |v| (v[0] + md - v[1]) % md)),
        ("bit_and(a, b)", "bit_and", Box::new(|v| v[0] & v[1])),
        ("bit_or(a, b)", "bit_or", Box::new(|v| v[0] | v[1])),
        ("bit_xor(a, b)", "bit_xor", Box::new(|v| v[0] ^ v[1])),
    ];
    for (text, family, f) in arith {
        out.push(entry(
            format!("{family}/n{n}"),
            family,
            format!("model f(a: {ty}, b: {ty}) -> {ty} = {text}"),
            f,
            Some(0),
        ));
    }
    let cmps: [(&str, &'static str, Reference); 6] = [
        ("a == b", "eq", Box::new(|v| u128::from(v[0] == v[1]))),
        ("a != b", "ne", Box::new(|v| u128::from(v[0] != v[1]))),
        ("a < b", "lt", Box::new(|v| u128::from(v[0] < v[1]))),
        ("a <= b", "le", Box::new(|v| u128::from(v[0] <= v[1]))),
        ("a > b", "gt", Box::new(|v| u128::from(v[0] > v[1]))),
        ("a >= b", "ge", Box::new(|v| u128::from(v[0] >= v[1]))),
    ];
    for (text, family, f) in cmps {
        out.push(entry(
            format!("{family}/n{n}"),
            family,
            format!("model f(a: {ty}, b: {ty}) -> Bool = {text}"),
            f,
            Some(0),
        ));
    }
    out.push(entry(
        format!("if/n{n}"),
        "if",
        format!("model f(c: Bool, a: {ty}, b: {ty}) -> {ty} = if c then a else b"),
        Box::new(|v| if v[0] == 1 { v[1] } else { v[2] }),
        Some(0),
    ));
    out
}

/// `concat(a, b)` for every split `A + B <= 16` with `A, B >= 1` (120 of them).  Each is
/// at most 16 input bits in all, so each is exhaustive.
pub fn concats() -> Vec<Entry> {
    let mut out = Vec::new();
    for a in 1..=15u32 {
        for b in 1..=(16 - a) {
            out.push(entry(
                format!("concat/a{a}b{b}"),
                "concat",
                format!("model f(x: Bits<{a}>, y: Bits<{b}>) -> Bits<{}> = concat(x, y)", a + b),
                Box::new(move |v| v[0] * pow2(b) + v[1]),
                Some(0),
            ));
        }
    }
    out
}

/// The `Bool` operators and `Bool` equality (XNOR), exhaustive.
pub fn bool_ops() -> Vec<Entry> {
    let mut out = Vec::new();
    let two: [(&str, &'static str, Reference); 6] = [
        ("p and q", "and", Box::new(|v| v[0] & v[1])),
        ("p or q", "or", Box::new(|v| v[0] | v[1])),
        ("p => q", "implies", Box::new(|v| u128::from(v[0] == 0 || v[1] == 1))),
        ("p == q", "xnor", Box::new(|v| u128::from(v[0] == v[1]))),
        ("p != q", "xor", Box::new(|v| u128::from(v[0] != v[1]))),
        ("not p", "not", Box::new(|v| 1 - v[0])),
    ];
    for (text, name, f) in two {
        out.push(entry(
            format!("bool/{name}"),
            "bool",
            format!("model f(p: Bool, q: Bool) -> Bool = {text}"),
            f,
            None,
        ));
    }
    out.push(entry(
        "bool/if".to_string(),
        "bool",
        "model f(c: Bool, p: Bool, q: Bool) -> Bool = if c then p else q".to_string(),
        Box::new(|v| if v[0] == 1 { v[1] } else { v[2] }),
        None,
    ));
    out
}

/// `bits<N>(k)` and `to_bits<N>(x)` at width `n`, each behind a `Bool` so the model has
/// an input and the circuit has something to select.
pub fn literals(n: u32) -> Vec<Entry> {
    let ty = format!("Bits<{n}>");
    let md = pow2(n);
    let top = md - 1;
    let mid = md / 2;
    let mut out = Vec::new();
    for (k1, k2) in [(0u128, top), (1, mid), (top, 0), (mid.saturating_sub(1), mid)] {
        out.push(entry(
            format!("bits_lit/n{n}/{k1}-{k2}"),
            "bits_lit",
            format!("model f(x: Bool) -> {ty} = if x then bits<{n}>({k1}) else bits<{n}>({k2})"),
            Box::new(move |v| if v[0] == 1 { k1 } else { k2 }),
            None,
        ));
    }
    // a hexadecimal literal means the same number
    out.push(entry(
        format!("bits_lit/n{n}/hex"),
        "bits_lit",
        format!("model f(x: Bool) -> {ty} = if x then bits<{n}>({:#x}) else bits<{n}>(0)", top),
        Box::new(move |v| if v[0] == 1 { top } else { 0 }),
        None,
    ));
    // to_bits<N>(x): x modulo 2^N, Euclidean, including negative and u64-wide literals
    for (x, text) in [
        (19i128, "19".to_string()),
        (-1, "-1".to_string()),
        (-17, "-17".to_string()),
        (0, "0".to_string()),
        (i128::from(u64::MAX), u64::MAX.to_string()),
    ] {
        out.push(entry(
            format!("to_bits/n{n}/{x}"),
            "to_bits",
            format!("model f(y: Bool) -> {ty} = if y then to_bits<{n}>({text}) else bits<{n}>(0)"),
            Box::new(move |v| if v[0] == 1 { x.rem_euclid(pow2(n) as i128) as u128 } else { 0 }),
            None,
        ));
    }
    out
}

/// The whole per-operator catalogue at the widths of 13.1: one-operand forms at every
/// width `1..=16`, two-operand forms at `1..=8` (exhaustive) and `{9, 12, 15, 16}`
/// (sampled), the 120 concat splits, the Bool operators and the literals.
pub fn per_operator() -> Vec<Entry> {
    let mut all = Vec::new();
    for n in 1..=16 {
        all.extend(one_operand(n));
        all.extend(literals(n));
    }
    for n in (1..=8).chain([9, 12, 15, 16]) {
        all.extend(two_operand(n));
    }
    all.extend(concats());
    all.extend(bool_ops());
    all
}

// -------------------------------------------------------------------- composites ----

fn hardware_doc(file: &str) -> String {
    let path = repo_root().join("code/specs/hardware").join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn composite(file: &str, model: &str, reference: Reference, expect_const: Option<u32>) -> Entry {
    Entry {
        id: format!("composite/{}/{model}", file.trim_end_matches(".warrant")),
        family: "composite",
        src: hardware_doc(file),
        model: model.to_string(),
        reference: Some(reference),
        expect_const,
    }
}

/// The hand-written composites of 13.2: the nibble ALU of 3.1, a 12-bit PC increment
/// with a page jump, rotate through carry, and a sign-extended branch offset.
pub fn composites() -> Vec<Entry> {
    vec![
        // nibble ALU: all 512 inputs (4 + 4 + 1 bits)
        composite("nibble-alu.warrant", "sum_of", Box::new(|v| (v[0] + v[1] + v[2]) & 15), Some(0)),
        composite("nibble-alu.warrant", "carry_of", Box::new(|v| ((v[0] + v[1] + v[2]) >> 4) & 1), Some(0)),
        composite("nibble-alu.warrant", "add_c", Box::new(|v| v[0] + v[1] + v[2]), Some(0)),
        // PC increment with a page-relative jump: 12 + 8 + 1 = 21 input bits, sampled
        composite(
            "pc-increment.warrant",
            "next_pc",
            Box::new(|v| if v[2] == 1 { (((v[0] >> 8) & 15) << 8) | v[1] } else { (v[0] + 1) & 0xfff }),
            None,
        ),
        composite("pc-increment.warrant", "page_of", Box::new(|v| (v[0] >> 8) & 15), Some(0)),
        // rotate through carry: "rotate is concat and extract"
        composite("rotate-through-carry.warrant", "rcl", Box::new(|v| ((v[0] << 1) | v[1]) & 31), Some(0)),
        composite(
            "rotate-through-carry.warrant",
            "rcr",
            Box::new(|v| ((v[0] & 1) << 4) | (v[1] << 3) | (v[0] >> 1)),
            Some(0),
        ),
        composite("rotate-through-carry.warrant", "bit_to_bits", Box::new(|v| v[0]), Some(0)),
        // sign-extended branch offset: sext at N = 8 -> 12, and N = 1 -> 12
        composite(
            "branch-offset.warrant",
            "target",
            Box::new(|v| (v[0] + if v[1] >= 128 { v[1] + 0xf00 } else { v[1] }) & 0xfff),
            None,
        ),
        composite("branch-offset.warrant", "sign_fill", Box::new(|v| if v[0] == 1 { 0xfff } else { 0 }), None),
    ]
}

// ------------------------------------------------------------ random expressions ----

/// A seeded generator of well-typed expressions over `Bool` and `Bits<N>`, printed as
/// source text.  Depth is at most 6 and a model has at most 3 parameters (13.1).
struct Gen<'r> {
    rng: &'r mut Rng,
    /// Parameters: name and width (0 means Bool).
    params: Vec<(String, u32)>,
    /// The widths at which a helper model `h<w>` has been called (L4: inlining).
    called: std::collections::BTreeSet<u32>,
}

impl Gen<'_> {
    fn bits(&mut self, w: u32, depth: u32) -> String {
        let leaf = depth == 0 || self.rng.below(8) == 0;
        let matching: Vec<String> = self
            .params
            .iter()
            .filter(|(_, pw)| *pw == w)
            .map(|(n, _)| n.clone())
            .collect();
        if leaf {
            if !matching.is_empty() && self.rng.flip() {
                return self.rng.pick(&matching).clone();
            }
            return format!("bits<{w}>({})", self.rng.below(1u64 << w));
        }
        let d = depth - 1;
        match self.rng.below(14) {
            0 => format!("({} + {})", self.bits(w, d), self.bits(w, d)),
            1 => format!("({} - {})", self.bits(w, d), self.bits(w, d)),
            2 => format!("bit_and({}, {})", self.bits(w, d), self.bits(w, d)),
            3 => format!("bit_or({}, {})", self.bits(w, d), self.bits(w, d)),
            4 => format!("bit_xor({}, {})", self.bits(w, d), self.bits(w, d)),
            5 => format!("bit_not({})", self.bits(w, d)),
            6 => format!("(if {} then {} else {})", self.boolean(d), self.bits(w, d), self.bits(w, d)),
            7 | 8 => {
                let name = *self.rng.pick(&["shl", "shr", "sar"]);
                let count = *self.rng.pick(&[0u64, 1, 2, u64::from(w), u64::from(w) + 1, 17, 4_294_967_296]);
                format!("{name}({}, {count})", self.bits(w, d))
            }
            9 => {
                // extract a w-bit field out of a wider value
                let wide = self.rng.range(u64::from(w), 16) as u32;
                let lo = self.rng.range(0, u64::from(wide - w)) as u32;
                format!("extract<{},{lo}>({})", lo + w - 1, self.bits(wide, d))
            }
            10 if w >= 2 => {
                let a = self.rng.range(1, u64::from(w) - 1) as u32;
                format!("concat({}, {})", self.bits(a, d), self.bits(w - a, d))
            }
            11 => {
                let from = self.rng.range(1, u64::from(w)) as u32;
                let name = if self.rng.flip() { "zext" } else { "sext" };
                format!("{name}<{w}>({})", self.bits(from, d))
            }
            12 => {
                // a call of the helper model `h<w>`, which the lowering must inline
                self.called.insert(w);
                format!("h{w}({}, {})", self.bits(w, d), self.bits(w, d))
            }
            _ => {
                let x = self.rng.pick(&["0", "1", "-1", "19", "-17", "255"]);
                format!("to_bits<{w}>({x})")
            }
        }
    }

    fn boolean(&mut self, depth: u32) -> String {
        let leaf = depth == 0 || self.rng.below(8) == 0;
        let bools: Vec<String> = self
            .params
            .iter()
            .filter(|(_, pw)| *pw == 0)
            .map(|(n, _)| n.clone())
            .collect();
        if leaf {
            if !bools.is_empty() && self.rng.flip() {
                return self.rng.pick(&bools).clone();
            }
            return (if self.rng.flip() { "true" } else { "false" }).to_string();
        }
        let d = depth - 1;
        match self.rng.below(7) {
            0 => {
                let w = self.rng.range(1, 8) as u32;
                let op = *self.rng.pick(&["==", "!=", "<", "<=", ">", ">="]);
                format!("({} {op} {})", self.bits(w, d), self.bits(w, d))
            }
            1 => format!("({} and {})", self.boolean(d), self.boolean(d)),
            2 => format!("({} or {})", self.boolean(d), self.boolean(d)),
            3 => format!("(not {})", self.boolean(d)),
            4 => format!("({} => {})", self.boolean(d), self.boolean(d)),
            5 => format!("({} == {})", self.boolean(d), self.boolean(d)),
            _ => {
                let w = self.rng.range(1, 8) as u32;
                let i = *self.rng.pick(&[0u64, 1, 3, 7, 8, 18_446_744_073_709_551_615]);
                format!("bit({}, {i})", self.bits(w, d))
            }
        }
    }
}

/// `count` random models from `seed`, each with at most 3 parameters and depth at most 6.
pub fn random(seed: u64, count: usize) -> Vec<Entry> {
    let mut rng = Rng::new(seed);
    let mut out = Vec::new();
    for i in 0..count {
        let nparams = rng.range(1, 3) as usize;
        let params: Vec<(String, u32)> = (0..nparams)
            .map(|j| {
                let w = if rng.below(5) == 0 { 0 } else { rng.range(1, 6) as u32 };
                (format!("p{j}"), w)
            })
            .collect();
        let result_width = if rng.below(4) == 0 { 0 } else { rng.range(1, 12) as u32 };
        let depth = rng.range(2, 6) as u32;
        let mut g = Gen { rng: &mut rng, params: params.clone(), called: Default::default() };
        let (ty, body) = if result_width == 0 {
            ("Bool".to_string(), g.boolean(depth))
        } else {
            (format!("Bits<{result_width}>"), g.bits(result_width, depth))
        };
        // each helper calls another model, so a call chain is inlined too
        let helpers: String = g
            .called
            .iter()
            .map(|w| {
                format!(
                    "  model s{w}(x: Bits<{w}>) -> Bits<{w}> = shl(x, 1)\n  model h{w}(x: Bits<{w}>, y: Bits<{w}>) -> Bits<{w}> = bit_xor(s{w}(x) + y, x)\n"
                )
            })
            .collect();
        let plist: Vec<String> = params
            .iter()
            .map(|(n, w)| format!("{n}: {}", if *w == 0 { "Bool".to_string() } else { format!("Bits<{w}>") }))
            .collect();
        let line = format!("model f({}) -> {ty} = {body}", plist.join(", "));
        out.push(Entry {
            id: format!("random/s{seed}/{i}"),
            family: "random",
            src: format!("{}{helpers}", doc(&line)),
            model: "f".to_string(),
            reference: None,
            expect_const: None,
        });
    }
    out
}

/// The source mutants of 13.3 item 2: the original text, the mutated text, the model.
/// The evaluator runs the original and the circuit is built from the mutant, so the
/// harness is shown to see a fault with no hook in production code.
pub fn source_mutants() -> Vec<(String, String, String, &'static str)> {
    let pairs: [(&str, &str, &str, &str); 12] = [
        ("add-to-sub", "model f(a: Bits<4>, b: Bits<4>) -> Bits<4> = a + b", "model f(a: Bits<4>, b: Bits<4>) -> Bits<4> = a - b", "+ to -"),
        ("lt-to-le", "model f(a: Bits<4>, b: Bits<4>) -> Bool = a < b", "model f(a: Bits<4>, b: Bits<4>) -> Bool = a <= b", "< to <="),
        ("extract-window", "model f(a: Bits<8>) -> Bits<4> = extract<3,0>(a)", "model f(a: Bits<8>) -> Bits<4> = extract<4,1>(a)", "extract<3,0> to extract<4,1>"),
        ("shl-count", "model f(a: Bits<4>) -> Bits<4> = shl(a, 1)", "model f(a: Bits<4>) -> Bits<4> = shl(a, 2)", "shl count"),
        ("and-to-or", "model f(a: Bits<4>, b: Bits<4>) -> Bits<4> = bit_and(a, b)", "model f(a: Bits<4>, b: Bits<4>) -> Bits<4> = bit_or(a, b)", "bit_and to bit_or"),
        ("zext-to-sext", "model f(a: Bits<4>) -> Bits<8> = zext<8>(a)", "model f(a: Bits<4>) -> Bits<8> = sext<8>(a)", "zext to sext"),
        ("concat-order", "model f(a: Bits<4>, b: Bits<4>) -> Bits<8> = concat(a, b)", "model f(a: Bits<4>, b: Bits<4>) -> Bits<8> = concat(b, a)", "concat operands"),
        ("if-arms", "model f(c: Bool, a: Bits<4>, b: Bits<4>) -> Bits<4> = if c then a else b", "model f(c: Bool, a: Bits<4>, b: Bits<4>) -> Bits<4> = if c then b else a", "if arms"),
        ("sar-to-shr", "model f(a: Bits<4>) -> Bits<4> = sar(a, 1)", "model f(a: Bits<4>) -> Bits<4> = shr(a, 1)", "sar to shr"),
        ("bit-index", "model f(a: Bits<4>) -> Bool = bit(a, 3)", "model f(a: Bits<4>) -> Bool = bit(a, 2)", "bit index"),
        ("eq-to-ne", "model f(a: Bits<4>, b: Bits<4>) -> Bool = a == b", "model f(a: Bits<4>, b: Bits<4>) -> Bool = a != b", "== to !="),
        ("literal", "model f(x: Bool) -> Bits<4> = if x then bits<4>(9) else bits<4>(0)", "model f(x: Bool) -> Bits<4> = if x then bits<4>(8) else bits<4>(0)", "literal value"),
    ];
    pairs
        .iter()
        .map(|(id, a, b, what)| ((*id).to_string(), doc(a), doc(b), *what))
        .collect()
}
