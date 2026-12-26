//! The two structural checks on small hand-made shapes.

mod common;

use common::module;
use common::slaves::{ram_bank, Plant};
use hnl_bricks_bus::*;
use hnl_builder::NetlistBuilder;
use hnl_flat::{FlatNetlist, InputPort, OutputPort};

/// A netlist with the named 1-bit inputs and one output per `(name, inputs ANDed)`.
fn net(inputs: &[&str], outputs: &[(&str, &[&str])]) -> FlatNetlist {
    module(|b: &mut NetlistBuilder| {
        b.define_module("shape", |m| {
            let sigs: Vec<(String, hnl_builder::Sig)> = inputs
                .iter()
                .map(|n| (n.to_string(), m.input_bit(n)))
                .collect();
            for (name, from) in outputs {
                let xs: Vec<_> = from
                    .iter()
                    .map(|f| sigs.iter().find(|(n, _)| n == f).unwrap().1)
                    .collect();
                let y = if xs.is_empty() {
                    m.konst(false)
                } else {
                    m.and_n(&xs)
                };
                m.output_sig(name, y);
            }
        });
        "shape".to_string()
    })
}

const ALL: [&str; 5] = ["exec", "src_strobe", "opa", "cm_rom", "cm_ram"];

#[test]
fn a_slave_that_looks_at_the_request_passes_and_the_others_do_not() {
    check_cbus4_slave(&net(&ALL, &[("rdata", &ALL)])).unwrap();
    check_cbus4_slave(&net(&ALL, &[("rdata", &["exec", "opa", "cm_rom"])])).unwrap();
    check_cbus4_slave(&net(&ALL, &[("rdata", &[])])).unwrap();
    let e = |i: &[&str], o: &[(&str, &[&str])]| check_cbus4_slave(&net(i, o)).unwrap_err();
    assert!(e(&ALL, &[("other", &[])]).contains("rdata"));
    assert!(e(&ALL, &[("wdata", &[]), ("rdata", &[])]).contains("drives `wdata`"));
    assert!(e(&["opa", "cm_rom", "src_strobe"], &[("rdata", &[])]).contains("no input `exec`"));
    assert!(e(&["exec", "src_strobe", "cm_rom"], &[("rdata", &[])]).contains("no input `opa`"));
    assert!(e(&["exec", "opa", "src_strobe"], &[("rdata", &[])]).contains("command line"));
    assert!(e(&ALL, &[("rdata", &["exec", "opa"])]).contains("combinationally"));
    assert!(e(&ALL, &[("rdata", &["exec", "cm_rom"])]).contains("combinationally"));
    assert!(e(&ALL, &[("rdata", &["opa", "cm_rom"])]).contains("combinationally"));
    assert!(e(&ALL, &[("rdata", &["exec", "opa", "cm_ram"])]).contains("not src_strobe"));
}

#[test]
fn a_slave_may_not_answer_with_the_masters_data() {
    let with = ["exec", "src_strobe", "opa", "cm_rom", "cm_ram", "wdata"];
    // Taking `wdata` (to write it) is fine; so is having no such input at all.
    check_cbus4_slave(&net(&with, &[("rdata", &ALL)])).unwrap();
    let e = check_cbus4_slave(&net(&with, &[("rdata", &with)])).unwrap_err();
    assert!(e.starts_with("rdata[0] depends on wdata"), "{e}");
    let e = check_cbus4_slave(&net(&with, &[("rdata", &["wdata"])])).unwrap_err();
    assert!(e.contains("depends on wdata"), "{e}");
}

#[test]
fn the_planted_ram_bank_that_reads_wdata_is_refused_by_name() {
    for bank in 0..4 {
        let net = module(|b| ram_bank(b, bank, Plant::ReadsWdata));
        let e = check_cbus4_slave(&net).unwrap_err();
        assert!(e.contains("depends on wdata"), "{e}");
    }
    check_cbus4_slave(&module(|b| ram_bank(b, 0, Plant::None))).unwrap();
}

#[test]
fn a_master_may_not_put_the_answer_in_the_question() {
    let i = ["rdata", "x"];
    check_cbus4_master(&net(&i, &[("opa", &["x"]), ("acc", &["rdata"])])).unwrap();
    for name in [
        "opa",
        "rom_addr",
        "cm_ram",
        "exec",
        "src_strobe",
        "wdata",
        "src",
        "cm_rom",
    ] {
        let e = check_cbus4_master(&net(&i, &[(name, &["x", "rdata"])])).unwrap_err();
        assert!(e.starts_with(&format!("{name}[0]")), "{e}");
    }
    let e = check_cbus4_master(&net(&["x"], &[("opa", &["x"])])).unwrap_err();
    assert!(e.contains("rdata"));
}

#[test]
fn a_registered_value_cuts_the_cone() {
    let net = module(|b| {
        b.define_module("reg", |m| {
            let clk = m.input_bit("clk");
            let rdata = m.input_bit("rdata");
            let q = m.dff(rdata, clk);
            m.output_sig("opa", q);
        });
        "reg".to_string()
    });
    check_cbus4_master(&net).unwrap();
}

/// A netlist with inputs `clk rst x rdata wdata` and the slave strobes, plus one flop whose pins
/// are picked by name; `out` is `AND(exec, opa, cm_ram, src_strobe, q)` (or `q` alone).
fn flop_shape(kind: &str, r: Option<&str>, s: Option<&str>, out: &str, gated: bool) -> FlatNetlist {
    module(|b: &mut NetlistBuilder| {
        b.define_module("shape", |m| {
            let sigs: Vec<(&str, hnl_builder::Sig)> = [
                "clk",
                "rst",
                "x",
                "rdata",
                "wdata",
                "exec",
                "src_strobe",
                "opa",
                "cm_ram",
            ]
            .iter()
            .filter(|n| **n != out) // a port name may not be both
            .map(|n| (*n, m.input_bit(n)))
            .collect();
            let sig = |n: &str| sigs.iter().find(|(k, _)| *k == n).unwrap().1;
            // Each pin is the named input behind a gate, so the walk must cross cells to find it.
            let mut pins = vec![m.konst(true), sig("clk")];
            for name in [r, s].into_iter().flatten() {
                let rst = sig("rst");
                pins.push(m.or(sig(name), rst));
            }
            let q = m.cell(kind, &pins);
            let y = if gated {
                let from = [sig("exec"), sig("opa"), sig("cm_ram"), sig("src_strobe"), q];
                m.and_n(&from)
            } else {
                q
            };
            m.output_sig(out, y);
        });
        "shape".to_string()
    })
}

/// The three flop kinds with asynchronous pins, with `name` on each pin in turn and `rst` on the
/// other.
fn async_shapes(name: &str, out: &str, gated: bool) -> Vec<FlatNetlist> {
    let n = Some(name);
    let rst = Some("rst");
    [
        ("DFF_R", n, None),
        ("DFF_S", None, n),
        ("DFF_RS", n, rst),
        ("DFF_RS", rst, n),
    ]
    .iter()
    .map(|&(kind, r, s)| flop_shape(kind, r, s, out, gated))
    .collect()
}

#[test]
fn a_slave_may_not_answer_with_the_masters_data_through_a_reset_or_set() {
    for (k, net) in async_shapes("wdata", "rdata", true).iter().enumerate() {
        let e = check_cbus4_slave(net).unwrap_err();
        assert!(e.starts_with("rdata[0] depends on wdata"), "{k}: {e}");
    }
    for plant in [
        Plant::WdataThroughReset,
        Plant::WdataThroughSet,
        Plant::WdataThroughSetReset,
    ] {
        for bank in 0..4 {
            let e = check_cbus4_slave(&module(|b| ram_bank(b, bank, plant))).unwrap_err();
            assert!(e.contains("depends on wdata"), "{plant:?}: {e}");
        }
    }
}

#[test]
fn a_slave_whose_flops_are_reset_or_set_by_rst_is_accepted() {
    for net in async_shapes("rst", "rdata", true) {
        check_cbus4_slave(&net).unwrap();
    }
    // `wdata` on the `D` pin is a write: it arrives a clock later.
    let stored = module(|b| {
        b.define_module("stored", |m| {
            let (clk, rst) = (m.input_bit("clk"), m.input_bit("rst"));
            let wdata = m.input_bit("wdata");
            let q = m.dff_r(wdata, clk, rst);
            let from = [
                m.input_bit("exec"),
                m.input_bit("opa"),
                m.input_bit("cm_ram"),
                m.input_bit("src_strobe"),
                q,
            ];
            let y = m.and_n(&from);
            m.output_sig("rdata", y);
        });
        "stored".to_string()
    });
    check_cbus4_slave(&stored).unwrap();
}

#[test]
fn a_master_may_not_put_the_answer_in_the_question_through_a_reset_or_set() {
    for name in ["exec", "opa", "rom_addr", "wdata"] {
        for (k, net) in async_shapes("rdata", name, false).iter().enumerate() {
            let e = check_cbus4_master(net).unwrap_err();
            assert!(e.starts_with(&format!("{name}[0]")), "{k}: {e}");
        }
        for net in async_shapes("x", name, false) {
            check_cbus4_master(&net).unwrap();
        }
    }
}

const TOO_LARGE: &str = "netlist too large for the structural check";

/// A hand-built value may *claim* any width.  It is refused before anything is allocated for it
/// (the claimed widths here would need tens of gigabytes).
#[test]
fn a_netlist_that_claims_a_huge_width_is_refused() {
    let input = |name: &str, width: u32| InputPort {
        name: name.to_string(),
        width,
    };
    let output = |name: &str| OutputPort {
        name: name.to_string(),
        bits: vec![2],
    };
    for width in [(1 << 20) + 1, u32::MAX] {
        let master = FlatNetlist {
            top: "huge".to_string(),
            inputs: vec![input("rdata", width), input("x", u32::MAX)],
            outputs: vec![output("exec")],
            ..FlatNetlist::default()
        };
        assert_eq!(check_cbus4_master(&master).unwrap_err(), TOO_LARGE);
        let slave = FlatNetlist {
            top: "huge".to_string(),
            inputs: ["exec", "opa", "src_strobe", "cm_ram"]
                .iter()
                .map(|n| input(n, width))
                .collect(),
            outputs: vec![output("rdata")],
            ..FlatNetlist::default()
        };
        assert_eq!(check_cbus4_slave(&slave).unwrap_err(), TOO_LARGE);
    }
}

/// The cone walk relies on `R` and `S` not depending on stored state, so a hand-built netlist
/// that breaks the rule is refused, not analysed.
#[test]
fn an_invalid_netlist_is_refused() {
    let mut net = flop_shape("DFF_R", Some("x"), None, "exec", false);
    net.inputs.push(InputPort {
        name: "rdata2".to_string(),
        width: 0,
    });
    let e = check_cbus4_master(&net).unwrap_err();
    assert!(e.starts_with("not a valid netlist"), "{e}");
    let mut net = flop_shape("DFF_R", Some("x"), None, "exec", false);
    let q0 = u32::try_from(net.first_flop_id()).unwrap();
    net.flops[0].r = Some(q0);
    let e = check_cbus4_master(&net).unwrap_err();
    assert!(e.starts_with("not a valid netlist"), "{e}");
}
