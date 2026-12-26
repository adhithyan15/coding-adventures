//! The two structural checks on small hand-made shapes.

mod common;

use common::module;
use common::slaves::{ram_bank, Plant};
use hnl_bricks_bus::*;
use hnl_builder::NetlistBuilder;
use hnl_flat::FlatNetlist;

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
