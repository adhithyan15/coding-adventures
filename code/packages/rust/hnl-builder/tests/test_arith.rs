//! Arithmetic and comparison blocks vs integer reference models, inline and
//! sub-module forms.

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hnl_builder::datapath::*;
use hnl_builder::NetlistBuilder;

fn w32(w: usize) -> u32 {
    w as u32
}

/// Check both forms; also that hierarchy flattens to the same cell count.
fn both(
    build: impl Fn(Form) -> Netlist,
    ins: &[(&str, u32)],
    outs: &[(&str, u32)],
    v: Vectors,
    model: &dyn Fn(&[u64]) -> Vec<u64>,
) {
    let mut counts = Vec::new();
    for f in FORMS {
        let nl = build(f);
        assert_valid(&nl);
        comb_check(&nl, ins, outs, v, model);
        // The explicitly flattened netlist behaves identically too.
        comb_check(&nl.flatten().unwrap(), ins, outs, v, model);
        counts.push(cell_count(&nl));
    }
    assert_eq!(counts[0], counts[1], "inline vs module cell count");
}

fn vecs(total_bits: u32, seed: u64) -> Vectors {
    if total_bits <= 16 {
        Vectors::Exhaustive
    } else {
        Vectors::Random(10_000, seed)
    }
}

#[test]
fn half_adder_truth_table() {
    let build = |f| {
        let mut b = NetlistBuilder::new("top");
        let a = b.input("a", 1)[0];
        let x = b.input("b", 1)[0];
        let (s, c) = match f {
            Form::Inline => half_adder(&mut b, a, x),
            Form::Module => half_adder_inst(&mut b, "u_ha", a, x),
        };
        b.output_sig("sum", s);
        b.output_sig("carry", c);
        b.finish().unwrap()
    };
    both(
        build,
        &[("a", 1), ("b", 1)],
        &[("sum", 1), ("carry", 1)],
        Vectors::Exhaustive,
        &|v| vec![(v[0] + v[1]) & 1, (v[0] + v[1]) >> 1],
    );
    assert_eq!(cell_count(&build(Form::Inline)), 2);
}

#[test]
fn full_adder_truth_table() {
    let build = |f| {
        let mut b = NetlistBuilder::new("top");
        let a = b.input("a", 1)[0];
        let x = b.input("b", 1)[0];
        let c = b.input("cin", 1)[0];
        let (s, co) = match f {
            Form::Inline => full_adder(&mut b, a, x, c),
            Form::Module => full_adder_inst(&mut b, "u_fa", a, x, c),
        };
        b.output_sig("sum", s);
        b.output_sig("cout", co);
        b.finish().unwrap()
    };
    both(
        build,
        &[("a", 1), ("b", 1), ("cin", 1)],
        &[("sum", 1), ("cout", 1)],
        Vectors::Exhaustive,
        &|v| {
            let t = v[0] + v[1] + v[2];
            vec![t & 1, t >> 1]
        },
    );
    assert_eq!(cell_count(&build(Form::Inline)), 5);
}

fn adder(f: Form, w: usize) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", w);
    let x = b.input("b", w);
    let c = b.input("cin", 1)[0];
    let (s, co) = match f {
        Form::Inline => ripple_adder(&mut b, &a, &x, c),
        Form::Module => ripple_adder_inst(&mut b, "u_add", &a, &x, c),
    };
    b.output_bus("sum", &s);
    b.output_sig("cout", co);
    b.finish().unwrap()
}

#[test]
fn ripple_adder_all_widths() {
    for w in [1usize, 4, 7, 16, 32] {
        let m = mask(w32(w));
        both(
            |f| adder(f, w),
            &[("a", w32(w)), ("b", w32(w)), ("cin", 1)],
            &[("sum", w32(w)), ("cout", 1)],
            vecs(2 * w32(w) + 1, w as u64),
            &move |v| {
                let t = v[0] + v[1] + v[2];
                vec![t & m, t >> w]
            },
        );
        assert_eq!(cell_count(&adder(Form::Inline, w)), 5 * w);
    }
}

#[test]
fn ripple_adder_module_is_hierarchical() {
    let nl = adder(Form::Module, 4);
    assert!(nl.modules.contains_key("ripple_adder_w4"));
    assert!(nl.modules.contains_key("full_adder"));
    assert_eq!(nl.modules.len(), 3);
}

fn inc(f: Form, w: usize) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", w);
    let c = b.input("cin", 1)[0];
    let (s, co) = match f {
        Form::Inline => incrementer(&mut b, &a, c),
        Form::Module => incrementer_inst(&mut b, "u_inc", &a, c),
    };
    b.output_bus("sum", &s);
    b.output_sig("cout", co);
    b.finish().unwrap()
}

#[test]
fn incrementer_all_widths() {
    for w in [1usize, 4, 8, 20, 33] {
        let m = mask(w32(w));
        both(
            |f| inc(f, w),
            &[("a", w32(w)), ("cin", 1)],
            &[("sum", w32(w)), ("cout", 1)],
            vecs(w32(w) + 1, w as u64),
            &move |v| {
                let t = v[0] + v[1];
                vec![t & m, (t >> w) & 1]
            },
        );
        assert_eq!(cell_count(&inc(Form::Inline, w)), 2 * w);
    }
}

fn dec(f: Form, w: usize) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", w);
    let c = b.input("bin", 1)[0];
    let (s, bo) = match f {
        Form::Inline => decrementer(&mut b, &a, c),
        Form::Module => decrementer_inst(&mut b, "u_dec", &a, c),
    };
    b.output_bus("diff", &s);
    b.output_sig("bout", bo);
    b.finish().unwrap()
}

#[test]
fn decrementer_all_widths() {
    for w in [1usize, 4, 8, 20, 33] {
        let m = mask(w32(w));
        both(
            |f| dec(f, w),
            &[("a", w32(w)), ("bin", 1)],
            &[("diff", w32(w)), ("bout", 1)],
            vecs(w32(w) + 1, w as u64),
            &move |v| vec![v[0].wrapping_sub(v[1]) & m, u64::from(v[0] < v[1])],
        );
        assert_eq!(cell_count(&dec(Form::Inline, w)), 3 * w);
    }
}

fn sub(f: Form, w: usize) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", w);
    let x = b.input("b", w);
    let c = b.input("bin", 1)[0];
    let (s, bo) = match f {
        Form::Inline => subtractor(&mut b, &a, &x, c),
        Form::Module => subtractor_inst(&mut b, "u_sub", &a, &x, c),
    };
    b.output_bus("diff", &s);
    b.output_sig("bout", bo);
    b.finish().unwrap()
}

#[test]
fn subtractor_all_widths() {
    for w in [1usize, 4, 8, 16, 32] {
        let m = mask(w32(w));
        both(
            |f| sub(f, w),
            &[("a", w32(w)), ("b", w32(w)), ("bin", 1)],
            &[("diff", w32(w)), ("bout", 1)],
            if w <= 8 {
                Vectors::Exhaustive
            } else {
                Vectors::Random(10_000, w as u64)
            },
            &move |v| {
                let t = v[1] + v[2];
                vec![v[0].wrapping_sub(t) & m, u64::from(v[0] < t)]
            },
        );
        assert_eq!(cell_count(&sub(Form::Inline, w)), 6 * w + 2);
    }
}

#[test]
fn equal_and_zero_and_const() {
    for w in [1usize, 4, 8, 24] {
        let m = mask(w32(w));
        let eq = |f| {
            let mut b = NetlistBuilder::new("top");
            let a = b.input("a", w);
            let x = b.input("b", w);
            let e = match f {
                Form::Inline => equal(&mut b, &a, &x),
                Form::Module => equal_inst(&mut b, "u_eq", &a, &x),
            };
            b.output_sig("eq", e);
            b.finish().unwrap()
        };
        both(
            eq,
            &[("a", w32(w)), ("b", w32(w))],
            &[("eq", 1)],
            vecs(2 * w32(w), 7),
            &|v| vec![u64::from(v[0] == v[1])],
        );
        let z = |f| {
            let mut b = NetlistBuilder::new("top");
            let a = b.input("a", w);
            let e = match f {
                Form::Inline => is_zero(&mut b, &a),
                Form::Module => is_zero_inst(&mut b, "u_z", &a),
            };
            b.output_sig("z", e);
            b.finish().unwrap()
        };
        both(z, &[("a", w32(w))], &[("z", 1)], vecs(w32(w), 9), &|v| {
            vec![u64::from(v[0] == 0)]
        });
        // Random vectors rarely hit zero/equal: also pin the edge cases.
        let nl = z(Form::Inline);
        comb_check(
            &nl,
            &[("a", w32(w))],
            &[("z", 1)],
            Vectors::Random(2000, 3),
            &move |v| vec![u64::from(v[0] & m == 0)],
        );
        let c = |_f| {
            let mut b = NetlistBuilder::new("top");
            let a = b.input("a", w);
            let e = equals_const(&mut b, &a, m & 0x5A5A5);
            b.output_sig("y", e);
            b.finish().unwrap()
        };
        both(
            c,
            &[("a", w32(w))],
            &[("y", 1)],
            vecs(w32(w), 11),
            &move |v| vec![u64::from(v[0] == m & 0x5A5A5)],
        );
    }
}

#[test]
fn equal_exercises_the_true_case_at_wide_widths() {
    // 10_000 random 24-bit pairs almost never match; force matches.
    let w = 24usize;
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", w);
    let e = equal(&mut b, &a, &a);
    b.output_sig("eq", e);
    let nl = b.finish().unwrap();
    comb_check(
        &nl,
        &[("a", 24)],
        &[("eq", 1)],
        Vectors::Random(1000, 5),
        &|_| vec![1],
    );
}

#[test]
fn clog2_values() {
    assert_eq!(clog2(1), 0);
    assert_eq!(clog2(2), 1);
    assert_eq!(clog2(3), 2);
    assert_eq!(clog2(8), 3);
    assert_eq!(clog2(9), 4);
}
