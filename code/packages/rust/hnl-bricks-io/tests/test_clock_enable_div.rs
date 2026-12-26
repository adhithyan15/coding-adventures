//! `clock-enable-div` in the cycle simulator against plain in-test arithmetic, in inline and
//! instance form, with `div` held and changing; hostile parameters.

use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator64;
use hnl_bricks_io::{
    clock_enable_div, clock_enable_div_inst, clock_enable_div_module, ClockEnableDivCfg,
    CLOCK_DIV_MAX_W,
};
use hnl_builder::{BuildError, NetlistBuilder};

fn netlist(div_w: usize, instance: bool) -> Netlist {
    let cfg = ClockEnableDivCfg { div_w };
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let div = b.input("div", div_w);
    let tick = if instance {
        clock_enable_div_inst(&mut b, "u0", &cfg, &div, clk, rst).unwrap()
    } else {
        clock_enable_div(&mut b, &cfg, &div, clk, rst).unwrap()
    };
    b.output_sig("tick", tick);
    b.finish().expect("builds")
}

fn reset(sim: &mut HnlSimulator64) {
    sim.set_input("rst", 1).unwrap();
    sim.tick("clk").unwrap();
    sim.set_input("rst", 0).unwrap();
}

#[test]
fn a_held_divisor_pulses_once_every_div_clocks() {
    for div_w in 1..=4 {
        for instance in [false, true] {
            let nl = netlist(div_w, instance);
            let mut sim = HnlSimulator64::new(&nl).unwrap();
            for div in 0..(1u64 << div_w) {
                sim.set_input("div", div).unwrap();
                reset(&mut sim);
                for t in 0..3 * (div + 1) {
                    let want = u64::from(div != 0 && t % div == div - 1);
                    assert_eq!(sim.read_lane("tick", 0).unwrap(), want, "{div_w} {div} {t}");
                    sim.tick("clk").unwrap();
                }
            }
        }
    }
}

#[test]
fn a_changing_divisor_matches_the_rule_and_the_wide_divider_counts_far() {
    for div_w in [3usize, 16] {
        let nl = netlist(div_w, false);
        let mut sim = HnlSimulator64::new(&nl).unwrap();
        reset(&mut sim);
        let mut count = 0u64;
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut div = 5;
        for t in 0..5000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            if seed.is_multiple_of(17) {
                div = (seed >> 20) % 8;
            }
            sim.set_input("div", div).unwrap();
            let wrap = count + 1 >= div;
            assert_eq!(
                sim.read_lane("tick", 0).unwrap(),
                u64::from(wrap && div != 0),
                "{div_w} {t} {div}"
            );
            count = if wrap { 0 } else { count + 1 };
            sim.tick("clk").unwrap();
        }
    }
    // 1000 does not fit a small divider: one full period of the 16-bit one
    let nl = netlist(16, false);
    let mut sim = HnlSimulator64::new(&nl).unwrap();
    sim.set_input("div", 1000).unwrap();
    reset(&mut sim);
    let pulses: Vec<u64> = (0..2500)
        .filter(|_| {
            let t = sim.read_lane("tick", 0).unwrap() == 1;
            sim.tick("clk").unwrap();
            t
        })
        .collect();
    assert_eq!(pulses.len(), 2);
}

#[test]
fn hostile_parameters_and_widths_are_typed_errors() {
    for div_w in [0, CLOCK_DIV_MAX_W + 1, usize::MAX] {
        let cfg = ClockEnableDivCfg { div_w };
        assert!(!cfg.is_valid());
        let mut b = NetlistBuilder::new("top");
        clock_enable_div_module(&mut b, &cfg);
        assert!(b.finish().is_err(), "{div_w}");
        for instance in [false, true] {
            let mut b = NetlistBuilder::new("top");
            let clk = b.input_bit("clk");
            let rst = b.input_bit("rst");
            let div = b.input("div", 2);
            let out = if instance {
                clock_enable_div_inst(&mut b, "u0", &cfg, &div, clk, rst)
            } else {
                clock_enable_div(&mut b, &cfg, &div, clk, rst)
            };
            assert!(out.is_none());
            assert!(b.finish().is_err(), "{div_w}");
        }
    }
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let div = b.input("div", 3);
    let cfg = ClockEnableDivCfg { div_w: 4 };
    assert!(clock_enable_div(&mut b, &cfg, &div, clk, rst).is_none());
    assert!(b.finish().is_err());
}

#[test]
fn module_names_are_injective_and_defined_once() {
    let mut b = NetlistBuilder::new("top");
    let a = clock_enable_div_module(&mut b, &ClockEnableDivCfg { div_w: 4 });
    let c = clock_enable_div_module(&mut b, &ClockEnableDivCfg { div_w: 16 });
    assert_ne!(a, c);
    assert_eq!(
        a,
        clock_enable_div_module(&mut b, &ClockEnableDivCfg { div_w: 4 })
    );
    assert_eq!(a, "clock_enable_div_w4");
}

#[test]
fn a_foreign_module_of_the_dividers_name_is_refused() {
    let cfg = ClockEnableDivCfg { div_w: 4 };
    let mut b = NetlistBuilder::new("top");
    b.define_module("clock_enable_div_w4", |m| {
        let a = m.input_bit("a");
        m.output_sig("y", a);
    });
    assert!(b.is_ok());
    clock_enable_div_module(&mut b, &cfg);
    assert_eq!(
        b.error(),
        Some(&BuildError::ModuleExists("clock_enable_div_w4".to_string()))
    );
    let mut b = NetlistBuilder::new("top");
    let first = clock_enable_div_module(&mut b, &cfg);
    assert_eq!(clock_enable_div_module(&mut b, &cfg), first);
    assert!(b.is_ok(), "{:?}", b.error());
}
