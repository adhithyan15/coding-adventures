//! The two structural checks on small hand-made shapes.

mod common;

use common::module;
use common::slaves::{ram_bank, Plant};
use hnl_bricks_bus::*;
use hnl_builder::NetlistBuilder;
use hnl_flat::{Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, OutputPort};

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

/// The eight checked master outputs.
const MASTER: [&str; 8] = [
    "opa",
    "rom_addr",
    "cm_ram",
    "exec",
    "src_strobe",
    "wdata",
    "src",
    "cm_rom",
];

#[test]
fn a_master_may_not_put_the_answer_in_the_question() {
    let i = ["rdata", "x"];
    check_cbus4_master(&net(&i, &[("opa", &["x"]), ("acc", &["rdata"])])).unwrap();
    for name in MASTER {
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

/// A netlist with inputs `clk x exec src_strobe opa cm_ram` plus `data`, one `DFF(d=1)` clocked
/// by the input `clock`, and `out = AND(exec, opa, cm_ram, src_strobe, q)` (or `q` alone).
fn clocked_by(clock: &str, data: &str, out: &str, gated: bool) -> FlatNetlist {
    module(|b: &mut NetlistBuilder| {
        b.define_module("clocked", |m| {
            let names = ["clk", "x", "exec", "src_strobe", "opa", "cm_ram", data];
            let sigs: Vec<_> = names.iter().map(|n| (*n, m.input_bit(n))).collect();
            let sig = |n: &str| sigs.iter().find(|(k, _)| *k == n).unwrap().1;
            let one = m.konst(true);
            let q = m.dff(one, sig(clock));
            let y = if gated {
                let from = [sig("exec"), sig("opa"), sig("cm_ram"), sig("src_strobe"), q];
                m.and_n(&from)
            } else {
                q
            };
            m.output_sig(out, y);
        });
        "clocked".to_string()
    })
}

/// A flop on another wire has edges inside a bus clock, which the cone walk cannot see.
#[test]
fn a_flop_not_clocked_by_the_bus_clk_is_refused() {
    check_cbus4_slave(&clocked_by("clk", "wdata", "rdata", true)).unwrap();
    let e = check_cbus4_slave(&clocked_by("wdata", "wdata", "rdata", true)).unwrap_err();
    assert_eq!(e, "flop 0 is clocked by `wdata[0]`, not the bus clk");

    check_cbus4_master(&clocked_by("clk", "rdata", "wdata", false)).unwrap();
    let e = check_cbus4_master(&clocked_by("rdata", "rdata", "wdata", false)).unwrap_err();
    assert_eq!(e, "flop 0 is clocked by `rdata[0]`, not the bus clk");
}

/// Hand-built: inputs in the order given (ids from 2), one flop on id `clock`, then one cell
/// `AND2(2, 3)`, and an output `opa` that reads the flop.
fn hand_clocked(inputs: &[(&str, u32)], clock: u32) -> FlatNetlist {
    let q = 2 + inputs.iter().map(|(_, w)| w).sum::<u32>();
    FlatNetlist {
        top: "hand".to_string(),
        inputs: inputs
            .iter()
            .map(|&(n, width)| InputPort {
                name: n.to_string(),
                width,
            })
            .collect(),
        outputs: vec![OutputPort {
            name: "opa".to_string(),
            bits: vec![q],
        }],
        flops: vec![Flop {
            kind: FlopKind::Dff,
            d: 1,
            clk: clock,
            r: None,
            s: None,
        }],
        cells: vec![Cell {
            kind: CellKind::And2,
            ins: vec![2, 3],
        }],
        ..FlatNetlist::default()
    }
}

#[test]
fn a_gated_or_derived_clock_and_a_missing_clk_are_refused() {
    let e = |i: &[(&str, u32)], c| check_cbus4_master(&hand_clocked(i, c)).unwrap_err();
    let i = [("clk", 1), ("x", 1), ("rdata", 1)];
    // The control: without the gate (which uses `clk` as data) the flop on `clk` is fine.
    let mut plain = hand_clocked(&i, 2);
    plain.cells.clear();
    check_cbus4_master(&plain).unwrap();
    // Ids: clk=2, x=3, rdata=4, q=5, AND(clk, x)=6.
    for (clock, what) in [
        (6, "the output of cell 0"),
        (5, "the output of flop 0"),
        (3, "`x[0]`"),
        (0, "the constant 0"),
    ] {
        assert_eq!(
            e(&i, clock),
            format!("flop 0 is clocked by {what}, not the bus clk")
        );
    }
    // No input `clk` at all, and a `clk` that is not one wire.
    let none = e(&[("x", 1), ("y", 1), ("rdata", 1)], 2);
    assert_eq!(none, "flop 0 is clocked by `x[0]`, not the bus clk");
    let wide = e(&[("clk", 2), ("rdata", 1)], 2);
    assert_eq!(wide, "flop 0 is clocked by `clk[0]`, not the bus clk");
}

/// `clk` used as data changes an answer partway through a bus clock, with no flop anywhere.
#[test]
fn a_slave_whose_answer_is_gated_by_clk_is_refused() {
    let with = ["clk", "exec", "src_strobe", "opa", "cm_rom", "cm_ram"];
    check_cbus4_slave(&net(&with, &[("rdata", &ALL)])).unwrap();
    let e = check_cbus4_slave(&net(&with, &[("rdata", &with)])).unwrap_err();
    assert_eq!(e, "rdata[0] depends on the bus clk as data");
}

#[test]
fn a_master_may_not_use_clk_as_data() {
    let i = ["clk", "rdata", "x"];
    check_cbus4_master(&net(&i, &[("exec", &["x"]), ("acc", &["clk"])])).unwrap();
    for name in MASTER {
        let e = check_cbus4_master(&net(&i, &[(name, &["x", "clk"])])).unwrap_err();
        assert_eq!(e, format!("{name}[0] depends on the bus clk as data"));
    }
}

/// With a flop on `clk`, the netlist format itself refuses `clk` as data.
#[test]
fn a_netlist_with_flops_that_reads_clk_as_data_is_not_valid() {
    let mut net = hand_clocked(&[("clk", 1), ("x", 1), ("rdata", 1)], 2);
    net.outputs[0].bits = vec![6]; // AND(clk, x)
    let e = check_cbus4_master(&net).unwrap_err();
    assert!(e.starts_with("not a valid netlist"), "{e}");
}

/// `clk` on a flop's `CLK` pin is its clock, not data: the flop's `Q` may be the answer.
#[test]
fn a_clk_clocked_flop_may_drive_the_answer() {
    check_cbus4_slave(&clocked_by("clk", "wdata", "rdata", true)).unwrap();
    check_cbus4_master(&clocked_by("clk", "rdata", "wdata", false)).unwrap();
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

/// A valid netlist with the looked-up inputs first, `x` fillers up to port 63, then `late`: the
/// names in `late` sit at port index 64 and beyond.  `output` reads `exec`; a master shape
/// (`output` other than `rdata`) also has the input `rdata`, unless `late` holds it.
fn wide_ports(output: &str, late: &[&str]) -> FlatNetlist {
    let mut early = vec!["exec", "opa", "src_strobe", "cm_ram"];
    if output != "rdata" && !late.contains(&"rdata") {
        early.push("rdata");
    }
    let mut names: Vec<String> = early.iter().map(|n| n.to_string()).collect();
    names.extend((early.len()..64).map(|k| format!("x{k}")));
    names.extend(late.iter().map(|n| n.to_string()));
    let net = FlatNetlist {
        top: "wide".to_string(),
        inputs: names
            .into_iter()
            .map(|name| InputPort { name, width: 1 })
            .collect(),
        outputs: vec![OutputPort {
            name: output.to_string(),
            bits: vec![2],
        }],
        ..FlatNetlist::default()
    };
    net.validate().expect("a valid netlist, only a wide one");
    net
}

/// A port's index is a mask bit, so there is no bit for port 64.  Both checks must say so before
/// looking any name up (tests run with overflow checks, so a shift by 64 would panic here).
#[test]
fn more_than_64_input_ports_are_refused_before_any_lookup() {
    const MANY: &str = "more than 64 input ports";
    let slave = |late: &[&str]| {
        let net = wide_ports("rdata", late);
        assert_eq!(net.inputs.len(), 64 + late.len());
        assert_eq!(check_cbus4_slave(&net).unwrap_err(), MANY, "{late:?}");
    };
    let master = |late: &[&str]| {
        let net = wide_ports("rom_addr", late);
        assert_eq!(net.inputs.len(), 64 + late.len());
        assert_eq!(check_cbus4_master(&net).unwrap_err(), MANY, "{late:?}");
    };
    // Exactly 65 ports, one of the looked-up names last; then all of them past the limit.
    slave(&["clk"]);
    slave(&["wdata"]);
    slave(&["clk", "wdata"]);
    master(&["clk"]);
    master(&["rdata"]);
    master(&["clk", "rdata", "wdata"]);
}

/// Inverting `clk`, or XORing it with something, does not stop it being `clk` as data.
#[test]
fn clk_reaching_rdata_through_not_and_xor_gates_is_refused() {
    let net = module(|b| {
        b.define_module("chain", |m| {
            let clk = m.input_bit("clk");
            let x = m.input_bit("x");
            let a = m.not(clk);
            let c = m.xor(a, x);
            let d = m.not(c);
            let from = [
                m.input_bit("exec"),
                m.input_bit("opa"),
                m.input_bit("cm_ram"),
                m.input_bit("src_strobe"),
                d,
            ];
            let y = m.and_n(&from);
            m.output_sig("rdata", y);
        });
        "chain".to_string()
    });
    let e = check_cbus4_slave(&net).unwrap_err();
    assert_eq!(e, "rdata[0] depends on the bus clk as data");
}

/// A ripple clock: the second flop's edges come from the first flop's `Q`.  Hand-built, since
/// the netlist converter itself will not make one.
#[test]
fn a_flop_clocked_by_another_flops_q_is_refused() {
    // Ids: clk=2, x=3, rdata=4, the first flop's Q=5.
    let mut net = hand_clocked(&[("clk", 1), ("x", 1), ("rdata", 1)], 2);
    net.cells.clear();
    let mut second = net.flops[0].clone();
    second.clk = 5;
    net.flops.push(second);
    net.outputs[0].bits = vec![6];
    let e = check_cbus4_master(&net).unwrap_err();
    assert_eq!(
        e,
        "flop 1 is clocked by the output of flop 0, not the bus clk"
    );
}

/// The ordinary register: `DFF_R` on `clk`, reset by `rst`, read back in the right clocks.
#[test]
fn a_dff_r_on_clk_reset_by_rst_is_accepted() {
    let net = flop_shape("DFF_R", Some("rst"), None, "rdata", true);
    assert_eq!(net.flops.len(), 1);
    assert_eq!(net.flops[0].kind, FlopKind::DffR);
    check_cbus4_slave(&net).unwrap();
}
