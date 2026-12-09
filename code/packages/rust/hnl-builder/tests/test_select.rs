//! Mux trees and decoders vs reference models.

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hnl_builder::datapath::*;
use hnl_builder::{Bus, NetlistBuilder};

fn mux_nl(f: Form, n: usize, w: usize) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let ins: Vec<Bus> = (0..n).map(|i| b.input(&format!("d{i}"), w)).collect();
    let k = clog2(n);
    let sel: Bus = if k > 0 { b.input("sel", k) } else { Vec::new() };
    let y = match f {
        Form::Inline => mux_tree(&mut b, &ins, &sel),
        Form::Module => mux_tree_inst(&mut b, "u_mux", &ins, &sel),
    };
    b.output_bus("y", &y);
    b.finish().unwrap()
}

#[test]
fn mux_tree_various_shapes() {
    // (N, W): power-of-two and odd N, narrow and wide.
    for (n, w) in [
        (1usize, 4usize),
        (2, 1),
        (3, 4),
        (4, 4),
        (5, 3),
        (8, 4),
        (13, 8),
        (16, 8),
    ] {
        let k = clog2(n) as u32;
        let names: Vec<String> = (0..n).map(|i| format!("d{i}")).collect();
        let mut ins: Vec<(&str, u32)> = names.iter().map(|s| (s.as_str(), w as u32)).collect();
        if k > 0 {
            ins.push(("sel", k));
        }
        let total: u32 = ins.iter().map(|x| x.1).sum();
        let v = if total <= 16 {
            Vectors::Exhaustive
        } else {
            Vectors::Random(10_000, n as u64)
        };
        let mut counts = Vec::new();
        for f in FORMS {
            let nl = mux_nl(f, n, w);
            assert_valid(&nl);
            // Out-of-range selects clamp to the last input.
            comb_check(&nl, &ins, &[("y", w as u32)], v, &|vals| {
                let sel = if k > 0 { vals[n] as usize } else { 0 };
                vec![vals[sel.min(n - 1)]]
            });
            counts.push(cell_count(&nl));
        }
        assert_eq!(counts[0], counts[1]);
        // N = 1 is a wire: the input port feeds the output port through BUFs.
        let expect = if n == 1 { w } else { (n - 1) * w };
        assert_eq!(counts[0], expect, "mux cell count N={n} W={w}");
    }
}

fn dec_nl(f: Form, bits: usize, with_en: bool) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let sel = b.input("sel", bits);
    let en = if with_en {
        Some(b.input("en", 1)[0])
    } else {
        None
    };
    let y = match f {
        Form::Inline => decoder(&mut b, &sel, en),
        Form::Module => decoder_inst(&mut b, "u_dec", &sel, en),
    };
    b.output_bus("y", &y);
    b.finish().unwrap()
}

#[test]
fn decoder_one_hot_with_and_without_enable() {
    for bits in [1usize, 2, 3, 5] {
        for with_en in [true, false] {
            let mut ins = vec![("sel", bits as u32)];
            if with_en {
                ins.push(("en", 1));
            }
            let mut counts = Vec::new();
            for f in FORMS {
                let nl = dec_nl(f, bits, with_en);
                assert_valid(&nl);
                comb_check(&nl, &ins, &[("y", 1 << bits)], Vectors::Exhaustive, &|v| {
                    let en = if with_en { v[1] } else { 1 };
                    vec![if en == 1 { 1u64 << v[0] } else { 0 }]
                });
                counts.push(cell_count(&nl));
            }
            // Module form ties en to a constant, costing one CONST cell.
            if with_en {
                assert_eq!(counts[0], counts[1]);
            }
        }
    }
}

#[test]
fn partial_decoder_drops_high_outputs() {
    let mut b = NetlistBuilder::new("top");
    let sel = b.input("sel", 3);
    let y = decoder_n(&mut b, &sel, None, 5);
    b.output_bus("y", &y);
    let nl = b.finish().unwrap();
    assert_valid(&nl);
    comb_check(&nl, &[("sel", 3)], &[("y", 5)], Vectors::Exhaustive, &|v| {
        vec![if v[0] < 5 { 1 << v[0] } else { 0 }]
    });
}
