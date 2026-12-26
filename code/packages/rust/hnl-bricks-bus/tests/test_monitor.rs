//! The monitor netlist itself: each rule by a directed clock, the sticky flags and reset, the
//! parameter range, the instance form and define-once.

mod common;

use common::{clock, module, out};
use gate_netlist_format::{Direction, Netlist};
use hnl_bricks_bus::*;
use hnl_builder::{BuildError, NetlistBuilder};
use hnl_flat::Machine;

/// A clock of the real bus, unset signals 0 (which is a quiet bus).
fn one(net: &hnl_flat::FlatNetlist, m: &mut Machine<'_>, set: &[(&str, u64)]) -> (u64, u64) {
    let o = clock(net, m, &|n| {
        set.iter().find(|(k, _)| *k == n).map_or(0, |(_, v)| *v)
    });
    (out(&o, "bad"), out(&o, "seen"))
}

const fn bit(k: usize) -> u64 {
    1 << k
}

#[test]
fn each_rule_fires_on_its_own_clock() {
    let net = module(|b| cbus4_monitor_module(b, &Cbus4Cfg::REAL));
    let cases: [(&[(&str, u64)], u64); 12] = [
        (&[("exec", 1), ("cm_ram", 1), ("opa", 9), ("rdata", 5)], 0),
        (&[("exec", 1), ("cm_rom", 1), ("opa", 0xA), ("rdata", 5)], 0),
        (&[("exec", 1), ("cm_ram", 6), ("opa", 0xC), ("rdata", 1)], 0),
        (
            &[("exec", 1), ("src_strobe", 1), ("cm_ram", 2), ("opa", 9)],
            0,
        ),
        (
            &[("exec", 1), ("cm_ram", 1), ("opa", 0), ("rdata", 1)],
            bit(0),
        ),
        (&[("rdata", 8)], bit(0)),
        (
            &[("exec", 1), ("src_strobe", 1), ("cm_ram", 1), ("cm_rom", 1)],
            bit(1) | bit(4),
        ),
        (&[("exec", 1), ("src_strobe", 1)], bit(2)),
        (&[("src_strobe", 1), ("cm_ram", 1)], bit(3)),
        (&[("cm_rom", 1), ("opa", 2)], bit(3)),
        (&[("exec", 1), ("cm_rom", 1), ("opa", 9)], bit(5)),
        (&[("exec", 1), ("cm_ram", 8), ("opa", 3)], bit(5)),
    ];
    for (set, want) in cases {
        let mut m = Machine::new(&net).unwrap();
        one(&net, &mut m, &[("rst", 1)]);
        assert_eq!(one(&net, &mut m, set), (want, 0), "{set:?}");
        assert_eq!(one(&net, &mut m, &[]), (0, want), "{set:?} sticks");
    }
}

#[test]
fn flags_are_sticky_until_reset_and_reset_silences_this_clock() {
    let net = module(|b| cbus4_monitor_module(b, &Cbus4Cfg::REAL));
    let mut m = Machine::new(&net).unwrap();
    one(&net, &mut m, &[("rst", 1)]);
    one(&net, &mut m, &[("rdata", 1)]);
    one(&net, &mut m, &[("src_strobe", 1), ("exec", 1)]);
    assert_eq!(one(&net, &mut m, &[]), (0, bit(0) | bit(2)));
    assert_eq!(one(&net, &mut m, &[("rst", 1), ("rdata", 1)]), (0, 0));
    assert_eq!(one(&net, &mut m, &[]), (0, 0));
}

#[test]
fn small_monitors_build_and_names_carry_the_widths() {
    let mut b = NetlistBuilder::new("top");
    let name = cbus4_monitor_module(
        &mut b,
        &Cbus4Cfg {
            banks: 2,
            data_w: 2,
        },
    );
    assert_eq!(name, "cbus4_mon_b2_d2");
    assert!(Cbus4Cfg::REAL.is_valid());
    b.finish().expect("builds");
}

#[test]
fn out_of_range_widths_are_a_typed_error() {
    for (banks, data_w) in [(0, 4), (5, 4), (4, 0), (4, 5), (usize::MAX, 1)] {
        let mut b = NetlistBuilder::new("top");
        cbus4_monitor_module(&mut b, &Cbus4Cfg { banks, data_w });
        assert!(
            matches!(b.error(), Some(BuildError::BadParameter(_))),
            "{banks} {data_w}"
        );
    }
}

fn wrap(b: &mut NetlistBuilder, cfg: Cbus4Cfg, cm_ram_w: usize, inst: bool) -> bool {
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let src_strobe = b.input_bit("src_strobe");
    let src = b.input("src", 2 * cfg.data_w);
    let cm_rom = b.input_bit("cm_rom");
    let cm_ram = b.input("cm_ram", cm_ram_w);
    let opa = b.input("opa", 4);
    let wdata = b.input("wdata", cfg.data_w);
    let rdata = b.input("rdata", cfg.data_w);
    let exec = b.input_bit("exec");
    let o = if inst {
        let s = Cbus4Buses {
            clk,
            rst,
            src_strobe,
            src: &src,
            cm_rom,
            cm_ram: &cm_ram,
            opa: &opa,
            wdata: &wdata,
            rdata: &rdata,
            exec,
        };
        cbus4_monitor_inst(b, "mon", &cfg, &s)
    } else {
        let s = Cbus4Sigs {
            clk,
            rst,
            src_strobe,
            cm_rom,
            cm_ram: &cm_ram,
            opa: &opa,
            rdata: &rdata,
            exec,
        };
        cbus4_monitor(b, &cfg, &s)
    };
    let Some(o) = o else { return false };
    b.output_bus("bad", &o.bad);
    b.output_bus("seen", &o.seen);
    true
}

fn built(inst: bool) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    assert!(wrap(&mut b, Cbus4Cfg::REAL, 4, inst));
    b.finish().expect("builds")
}

#[test]
fn inline_and_instance_forms_behave_the_same() {
    let flat = |nl: Netlist| hnl_flat::from_netlist(&nl).expect("converts");
    let (a, b) = (flat(built(false)), flat(built(true)));
    for net in [&a, &b] {
        let mut m = Machine::new(net).unwrap();
        one(net, &mut m, &[("rst", 1)]);
        assert_eq!(one(net, &mut m, &[("rdata", 1)]), (1, 0));
        assert_eq!(one(net, &mut m, &[]), (0, 1));
    }
}

#[test]
fn wrong_bus_widths_and_bad_configs_are_refused_by_both_forms() {
    for inst in [false, true] {
        let mut b = NetlistBuilder::new("top");
        assert!(!wrap(&mut b, Cbus4Cfg::REAL, 3, inst) || !b.is_ok());
        assert!(!b.is_ok());
        let mut b = NetlistBuilder::new("top");
        wrap(
            &mut b,
            Cbus4Cfg {
                banks: 9,
                data_w: 4,
            },
            4,
            inst,
        );
        assert!(!b.is_ok());
    }
}

#[test]
fn a_foreign_module_under_the_name_is_refused_and_the_genuine_one_reused() {
    let mut g = NetlistBuilder::new("top");
    let name = cbus4_monitor_module(&mut g, &Cbus4Cfg::REAL);
    cbus4_monitor_module(&mut g, &Cbus4Cfg::REAL);
    let genuine = g.finish().expect("reuse builds");
    let like = &genuine.modules[&name];
    let mut b = NetlistBuilder::new("top");
    b.define_module(&name, |m| {
        for p in &like.ports {
            if p.direction == Direction::Input {
                m.input(&p.name, p.width as usize);
            } else {
                let zero = m.konst_bus(0, p.width as usize);
                m.output_bus(&p.name, &zero);
            }
        }
    });
    assert!(b.is_ok());
    cbus4_monitor_module(&mut b, &Cbus4Cfg::REAL);
    assert_eq!(b.error(), Some(&BuildError::ModuleExists(name)));
}
