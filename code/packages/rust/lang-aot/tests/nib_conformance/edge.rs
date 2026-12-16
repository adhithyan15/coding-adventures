//! # Edge-biased programs: every operator at the boundary values
//!
//! The hand-written corpus (the spec programs, the bug reproducers, the audit
//! probes) cannot cover the operator kernel exhaustively, and the audit's own
//! "all 36 pairs" families were split into hundreds of tiny bitmask programs.
//! This module generates the same coverage as a handful of **bundles**: one
//! program per `(type, operator, form)`, each computing every boundary pair and
//! storing the result in its own `static`.
//!
//! ```nib
//! static r0: u8 = 0;  static r1: u8 = 0;  ...          // one static per pair
//! fn main() -> u8 {
//!     r0 = 0 +? 0;  r1 = 0 +? 1;  ...                  // the operator under test
//!     return 0;
//! }
//! ```
//!
//! Because the results live in statics, the observer of `observe.rs` compares
//! **every result with the oracle at full width** (a `u8` that a backend left
//! as 300 is not equal to 44), and the ledger reports which static differs.
//!
//! ## Boundary values
//!
//! | type | values | why |
//! |------|--------|-----|
//! | `u4` | 0 1 7 8 14 15 | 0, 1, the sign-bit boundary 7/8, and the top |
//! | `u8` | 0 1 127 128 254 255 | the same, for 8 bits |
//! | `bcd` | 0 1 4 5 8 9 | 0, 1, the half-way point 4/5, and the top 9 |
//!
//! All 36 ordered pairs are used for each operator.  Shifts use values and
//! counts chosen to cross the width: counts of 0, 1, the width minus 1, the
//! width, and well beyond it (N4: a count of at least the width gives 0).
//!
//! ## Three forms
//!
//! The same arithmetic can reach a backend three ways, and a backend can be
//! right in one and wrong in another:
//!
//! * `lit`: `r = a OP b;` with literal operands.  The frontend may fold it, so
//!   this tests the folder as much as the backend.
//! * `var`: `let x: T = a; let y: T = b; r = x OP y;`.  Runtime operands.
//! * `fn`: `fn f(a: T, b: T) -> T { return a OP b; }` then `r = f(a, b);`.
//!   Operands arrive as parameters.
//!
//! No bundle uses parentheses, `bool` values or `true`/`false`: those are
//! separate defects (#21472, #21478, #21479), and mixing them into the operator
//! bundles would make every cell fail for one reason and hide the rest.

/// One generated program.
pub struct EdgeProgram {
    pub id: String,
    pub family: &'static str,
    pub features: Vec<&'static str>,
    pub origin: String,
    pub src: String,
}

#[derive(Clone, Copy)]
enum Form {
    Lit,
    Var,
    Fn,
}

impl Form {
    const ALL: [Form; 3] = [Form::Lit, Form::Var, Form::Fn];
    fn name(self) -> &'static str {
        match self {
            Form::Lit => "lit",
            Form::Var => "var",
            Form::Fn => "fn",
        }
    }
}

struct Ty {
    name: &'static str,
    vals: [u8; 6],
}

const U4: Ty = Ty { name: "u4", vals: [0, 1, 7, 8, 14, 15] };
const U8: Ty = Ty { name: "u8", vals: [0, 1, 127, 128, 254, 255] };
const BCD: Ty = Ty { name: "bcd", vals: [0, 1, 4, 5, 8, 9] };

/// Accumulates statics and `main` statements, then prints the program.
struct Bundle {
    statics: String,
    fns: String,
    body: String,
    n: usize,
}

impl Bundle {
    fn new() -> Bundle {
        Bundle { statics: String::new(), fns: String::new(), body: String::new(), n: 0 }
    }

    /// A fresh static of type `ty`; returns its name.
    fn slot(&mut self, ty: &str) -> String {
        let name = format!("r{}", self.n);
        self.n += 1;
        self.statics.push_str(&format!("static {name}: {ty} = 0;\n"));
        name
    }

    fn stmt(&mut self, s: &str) {
        self.body.push_str("    ");
        self.body.push_str(s);
        self.body.push('\n');
    }

    fn finish(self) -> String {
        format!("{}{}fn main() -> u8 {{\n{}    return 0;\n}}\n", self.statics, self.fns, self.body)
    }
}

/// Binary operators on a type: `r = a OP b` for every ordered pair.
fn binary(ty: &Ty, op: &str, form: Form) -> String {
    let mut b = Bundle::new();
    if let Form::Fn = form {
        b.fns.push_str(&format!("fn f(a: {t}, b: {t}) -> {t} {{ return a {op} b; }}\n", t = ty.name));
    }
    for &x in &ty.vals {
        for &y in &ty.vals {
            let r = b.slot(ty.name);
            let k = b.n;
            match form {
                Form::Lit => b.stmt(&format!("{r} = {x} {op} {y};")),
                Form::Var => b.stmt(&format!(
                    "let x{k}: {t} = {x}; let y{k}: {t} = {y}; {r} = x{k} {op} y{k};",
                    t = ty.name
                )),
                Form::Fn => b.stmt(&format!("{r} = f({x}, {y});")),
            }
        }
    }
    b.finish()
}

/// `~a` for every boundary value.
fn unary_not(ty: &Ty, form: Form) -> String {
    let mut b = Bundle::new();
    if let Form::Fn = form {
        b.fns.push_str(&format!("fn f(a: {t}) -> {t} {{ return ~a; }}\n", t = ty.name));
    }
    for &x in &ty.vals {
        let r = b.slot(ty.name);
        let k = b.n;
        match form {
            Form::Lit => b.stmt(&format!("{r} = ~{x};")),
            Form::Var => b.stmt(&format!("let x{k}: {t} = {x}; {r} = ~x{k};", t = ty.name)),
            Form::Fn => b.stmt(&format!("{r} = f({x});")),
        }
    }
    b.finish()
}

/// Shifts: values and counts that cross the width.
fn shifts(ty: &Ty, op: &str, form: Form) -> String {
    let (vals, counts): (&[u8], &[u8]) = if ty.name == "u4" {
        (&[1, 8, 9, 15], &[0, 1, 3, 4, 15])
    } else {
        (&[1, 128, 171, 255], &[0, 1, 4, 7, 8, 15])
    };
    let mut b = Bundle::new();
    if let Form::Fn = form {
        b.fns.push_str(&format!("fn f(a: {t}, b: {t}) -> {t} {{ return a {op} b; }}\n", t = ty.name));
    }
    for &x in vals {
        for &y in counts {
            let r = b.slot(ty.name);
            let k = b.n;
            match form {
                Form::Lit => b.stmt(&format!("{r} = {x} {op} {y};")),
                Form::Var => b.stmt(&format!(
                    "let x{k}: {t} = {x}; let y{k}: {t} = {y}; {r} = x{k} {op} y{k};",
                    t = ty.name
                )),
                Form::Fn => b.stmt(&format!("{r} = f({x}, {y});")),
            }
        }
    }
    b.finish()
}

/// Comparisons: `if a OP b { r = 1; }` for three operators over all 36 pairs.
/// The result is stored as a `u8` 0 or 1 so that no `bool` value is involved.
fn compares(ty: &Ty, ops: [&str; 3], form: Form) -> String {
    let mut b = Bundle::new();
    if let Form::Fn = form {
        for (i, op) in ops.iter().enumerate() {
            b.fns.push_str(&format!(
                "fn c{i}(a: {t}, b: {t}) -> u8 {{ if a {op} b {{ return 1; }} return 0; }}\n",
                t = ty.name
            ));
        }
    }
    for &x in &ty.vals {
        for &y in &ty.vals {
            if let Form::Var = form {
                let k = b.n;
                b.stmt(&format!("let x{k}: {t} = {x}; let y{k}: {t} = {y};", t = ty.name));
                for op in ops {
                    let r = b.slot("u8");
                    b.stmt(&format!("if x{k} {op} y{k} {{ {r} = 1; }}"));
                }
            } else {
                for (i, op) in ops.iter().enumerate() {
                    let r = b.slot("u8");
                    match form {
                        Form::Lit => b.stmt(&format!("if {x} {op} {y} {{ {r} = 1; }}")),
                        _ => b.stmt(&format!("{r} = c{i}({x}, {y});")),
                    }
                }
            }
        }
    }
    b.finish()
}

/// `&&` and `||` over comparison results, all four input combinations, with
/// the operands in variables (no `bool` values, no parentheses).
fn logic() -> String {
    let mut b = Bundle::new();
    for p in 0..2u8 {
        for q in 0..2u8 {
            let k = b.n;
            b.stmt(&format!("let p{k}: u8 = {p}; let q{k}: u8 = {q};"));
            let and = b.slot("u8");
            b.stmt(&format!("if p{k} == 1 && q{k} == 1 {{ {and} = 1; }}"));
            let or = b.slot("u8");
            b.stmt(&format!("if p{k} == 1 || q{k} == 1 {{ {or} = 1; }}"));
            let nand = b.slot("u8");
            b.stmt(&format!("if p{k} != 1 || q{k} != 1 {{ {nand} = 1; }}"));
            let nor = b.slot("u8");
            b.stmt(&format!("if p{k} != 1 && q{k} != 1 {{ {nor} = 1; }}"));
        }
    }
    b.finish()
}

/// Loop trip counts at and around the boundaries, plus the loop variable's
/// first, last and sum.
fn loops() -> String {
    let mut b = Bundle::new();
    for n in [0u16, 1, 2, 15, 16, 100, 255] {
        let r = b.slot("u8");
        b.stmt(&format!("for i: u8 in 0..{n} {{ {r} = {r} + 1; }}"));
    }
    for n in [0u16, 1, 8, 15] {
        let r = b.slot("u8");
        b.stmt(&format!("for i: u4 in 0..{n} {{ {r} = {r} + 1; }}"));
    }
    for n in [0u16, 1, 9] {
        let r = b.slot("u8");
        b.stmt(&format!("for i: bcd in 0..{n} {{ {r} = {r} + 1; }}"));
    }
    let last = b.slot("u8");
    b.stmt(&format!("for i: u8 in 0..255 {{ {last} = i; }}"));
    let sum = b.slot("u8");
    b.stmt(&format!("for i: u8 in 0..20 {{ {sum} = {sum} + i; }}"));
    let u4sum = b.slot("u4");
    b.stmt(&format!("for i: u4 in 0..15 {{ {u4sum} = {u4sum} + i; }}"));
    let rev = b.slot("u8");
    b.stmt(&format!("for i: u8 in 5..3 {{ {rev} = 1; }}"));
    let same = b.slot("u8");
    b.stmt(&format!("for i: u8 in 4..4 {{ {same} = 1; }}"));
    let hi = b.slot("u8");
    b.stmt(&format!("for i: u8 in 250..255 {{ {hi} = {hi} + 1; }}"));
    b.finish()
}

/// Every generated program, in a stable order.
pub fn programs() -> Vec<EdgeProgram> {
    let mut out = Vec::new();
    let mut push = |id: String, family: &'static str, features: Vec<&'static str>, what: String, src: String| {
        out.push(EdgeProgram { id, family, features, origin: format!("generated: {what}"), src });
    };
    let arith: [(&str, &str); 4] = [("add", "+"), ("wrap", "+%"), ("sat", "+?"), ("sub", "-")];
    for ty in [&U4, &U8] {
        let fam = if ty.name == "u4" { "arith-u4" } else { "arith-u8" };
        for (name, op) in arith {
            for form in Form::ALL {
                push(
                    format!("edge-{}-{name}-{}", ty.name, form.name()),
                    fam,
                    vec![],
                    format!("{} `{op}` over the 36 boundary pairs, {} form", ty.name, form.name()),
                    binary(ty, op, form),
                );
            }
        }
    }
    for (name, op) in [("add", "+"), ("sat", "+?")] {
        for form in Form::ALL {
            push(
                format!("edge-bcd-{name}-{}", form.name()),
                "bcd",
                vec!["bcd-arith"],
                format!("bcd `{op}` over the 36 boundary pairs, {} form", form.name()),
                binary(&BCD, op, form),
            );
        }
    }
    for ty in [&U4, &U8] {
        for (name, op) in [("and", "&"), ("or", "|"), ("xor", "^")] {
            for form in Form::ALL {
                push(
                    format!("edge-{}-{name}-{}", ty.name, form.name()),
                    "bitwise",
                    vec![],
                    format!("{} `{op}` over the 36 boundary pairs, {} form", ty.name, form.name()),
                    binary(ty, op, form),
                );
            }
        }
        for form in Form::ALL {
            push(
                format!("edge-{}-not-{}", ty.name, form.name()),
                "bitwise",
                vec![],
                format!("{} `~` over the boundary values, {} form", ty.name, form.name()),
                unary_not(ty, form),
            );
        }
        for (name, op) in [("shl", "<<"), ("shr", ">>")] {
            for form in Form::ALL {
                push(
                    format!("edge-{}-{name}-{}", ty.name, form.name()),
                    "shifts",
                    vec!["shift"],
                    format!("{} `{op}` over values and counts that cross the width, {} form", ty.name, form.name()),
                    shifts(ty, op, form),
                );
            }
        }
    }
    for ty in [&U4, &U8, &BCD] {
        for (gname, ops) in [("lt-le-eq", ["<", "<=", "=="]), ("gt-ge-ne", [">", ">=", "!="])] {
            for form in Form::ALL {
                // A literal comparison has no type of its own (N1: `3 < 4` is
                // compared as `u8`), so only `u8` gets the `lit` form.
                if matches!(form, Form::Lit) && ty.name != "u8" {
                    continue;
                }
                push(
                    format!("edge-{}-cmp-{gname}-{}", ty.name, form.name()),
                    "compare",
                    vec![],
                    format!("{} `{}` over the 36 boundary pairs, {} form", ty.name, ops.join("` `"), form.name()),
                    compares(ty, ops, form),
                );
            }
        }
    }
    push("edge-logic-truth-tables".into(), "logic", vec![], "`&&` and `||` truth tables".into(), logic());
    push("edge-loop-counts".into(), "loops", vec!["for-loop"], "for-loop trip counts at the boundaries".into(), loops());
    out
}
