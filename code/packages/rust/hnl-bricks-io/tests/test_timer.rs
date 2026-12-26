//! `timer` in the cycle simulator against plain in-test arithmetic, in inline and instance form;
//! the set-beats-clear rule and the write-beats-count rule at the pins; hostile parameters.

use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator64;
use hnl_bricks_io::{
    timer, timer_inst, timer_module, TimerCfg, TimerIn, TIMER_MAX_CNT_W, TIMER_MAX_PRE_W,
};
use hnl_builder::{BuildError, NetlistBuilder};

fn cfg(cnt_w: usize, pre_w: usize, compare: bool, reload: bool) -> TimerCfg {
    TimerCfg {
        cnt_w,
        pre_w,
        compare,
        reload,
    }
}

fn inputs(b: &mut NetlistBuilder, c: &TimerCfg) -> TimerIn {
    TimerIn {
        en: b.input_bit("en"),
        wr_ctl: b.input_bit("wr_ctl"),
        ctl_d: b.input("ctl_d", c.ctl_bits()),
        wr_cnt: b.input_bit("wr_cnt"),
        wdata: b.input("wdata", c.cnt_w),
        cmp: c.compare.then(|| b.input("cmp", c.cnt_w)),
        clear_flag: b.input_bit("clear_flag"),
    }
}

fn netlist(c: TimerCfg, instance: bool) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let io = inputs(&mut b, &c);
    let o = if instance {
        timer_inst(&mut b, "u0", &c, &io, clk, rst).unwrap()
    } else {
        timer(&mut b, &c, &io, clk, rst).unwrap()
    };
    b.output_bus("cnt", &o.cnt);
    b.output_sig("overflow", o.overflow);
    if let Some(m) = o.matched {
        b.output_sig("match", m);
    }
    b.output_sig("flag", o.flag);
    b.finish().expect("builds")
}

#[derive(Clone, Copy, Default)]
struct Drive {
    rst: u64,
    en: u64,
    wr_ctl: u64,
    ctl_d: u64,
    wr_cnt: u64,
    wdata: u64,
    cmp: u64,
    clear: u64,
}

fn apply(sim: &mut HnlSimulator64, c: &TimerCfg, d: Drive) {
    for (n, v) in [
        ("rst", d.rst),
        ("en", d.en),
        ("wr_ctl", d.wr_ctl),
        ("ctl_d", d.ctl_d),
        ("wr_cnt", d.wr_cnt),
        ("wdata", d.wdata),
        ("clear_flag", d.clear),
    ] {
        sim.set_input(n, v).unwrap();
    }
    if c.compare {
        sim.set_input("cmp", d.cmp).unwrap();
    }
}

/// The part described in words, for the test.
#[derive(Clone, Copy, Default)]
struct Ref {
    enable: bool,
    mode: bool,
    pre: u64,
    cnt: u64,
    flag: bool,
}

impl Ref {
    /// The pins of this clock, then the edge.
    fn clock(&mut self, c: &TimerCfg, d: Drive) -> (u64, u64, u64, u64) {
        if d.rst == 1 {
            *self = Ref::default();
            return (0, 0, 0, 0);
        }
        let (max, pmax) = ((1u64 << c.cnt_w) - 1, (1u64 << c.pre_w) - 1);
        let run = self.enable && d.en == 1;
        let tick = run && self.pre == pmax;
        let real = tick && d.wr_cnt == 0;
        let overflow = real && self.cnt == max;
        let matched = c.compare && real && self.cnt == d.cmp;
        let pins = (
            self.cnt,
            u64::from(overflow),
            u64::from(matched),
            u64::from(self.flag),
        );
        if d.wr_cnt == 1 {
            self.cnt = d.wdata;
        } else if matched && self.mode {
            self.cnt = 0;
        } else if tick {
            self.cnt = (self.cnt + 1) & max;
        }
        if run {
            self.pre = (self.pre + 1) & pmax;
        }
        self.flag = overflow || matched || (self.flag && d.clear == 0);
        if d.wr_ctl == 1 {
            self.enable = d.ctl_d & 1 == 1;
            self.mode = c.reload && d.ctl_d & 2 == 2;
        }
        pins
    }
}

fn read(sim: &mut HnlSimulator64, c: &TimerCfg) -> (u64, u64, u64, u64) {
    let get = |s: &mut HnlSimulator64, n: &str| s.read_lane(n, 0).unwrap();
    (
        get(sim, "cnt"),
        get(sim, "overflow"),
        if c.compare { get(sim, "match") } else { 0 },
        get(sim, "flag"),
    )
}

#[test]
fn a_long_random_run_matches_the_in_test_reference() {
    for c in [
        cfg(1, 0, false, false),
        cfg(3, 0, true, true),
        cfg(2, 2, true, false),
        cfg(8, 4, true, true),
        cfg(10, 1, false, false),
    ] {
        for instance in [false, true] {
            let nl = netlist(c, instance);
            let mut sim = HnlSimulator64::new(&nl).unwrap();
            let mut r = Ref::default();
            let mut seed = 0x9e37_79b9_7f4a_7c15u64;
            for t in 0..6000 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let max = (1u64 << c.cnt_w) - 1;
                let d = Drive {
                    rst: u64::from(t == 0 || seed.is_multiple_of(331)),
                    en: u64::from((seed >> 8) & 7 != 0),
                    wr_ctl: u64::from((seed >> 11) & 31 == 0),
                    ctl_d: ((seed >> 16) | 1) & ((1 << c.ctl_bits()) - 1),
                    wr_cnt: u64::from((seed >> 20) & 31 == 0),
                    wdata: (seed >> 25) & max,
                    cmp: 2 & max,
                    clear: u64::from((seed >> 40) & 3 == 0),
                };
                apply(&mut sim, &c, d);
                let got = read(&mut sim, &c);
                assert_eq!(got, r.clock(&c, d), "{c:?} instance={instance} clock {t}");
                sim.tick("clk").unwrap();
            }
        }
    }
}

#[test]
fn set_beats_clear_and_a_write_beats_the_count() {
    let c = cfg(2, 0, true, true);
    let nl = netlist(c, false);
    let mut sim = HnlSimulator64::new(&nl).unwrap();
    let on = Drive {
        en: 1,
        cmp: 2,
        clear: 1,
        ..Drive::default()
    };
    apply(&mut sim, &c, Drive { rst: 1, ..on });
    apply(
        &mut sim,
        &c,
        Drive {
            wr_ctl: 1,
            ctl_d: 3,
            ..on
        },
    );
    sim.tick("clk").unwrap();
    // enabled in reload mode with clear_flag held: counts 0, 1, 2, then back to 0
    apply(&mut sim, &c, on);
    for want in [(0, 0, 0, 0), (1, 0, 0, 0), (2, 0, 1, 0), (0, 0, 0, 1)] {
        assert_eq!(read(&mut sim, &c), want);
        sim.tick("clk").unwrap();
    }
    // the flag set by the event survived one clock, then clear_flag took it
    assert_eq!(sim.read_lane("flag", 0).unwrap(), 0);
    // a write in a counting clock takes wdata and raises no event
    apply(
        &mut sim,
        &c,
        Drive {
            wr_cnt: 1,
            wdata: 3,
            ..on
        },
    );
    assert_eq!(sim.read_lane("match", 0).unwrap(), 0);
    sim.tick("clk").unwrap();
    apply(&mut sim, &c, on);
    assert_eq!(read(&mut sim, &c), (3, 1, 0, 0), "3 wraps and reports it");
    // reset shows at once, with no clock
    apply(&mut sim, &c, Drive { rst: 1, ..on });
    assert_eq!(read(&mut sim, &c), (0, 0, 0, 0));
}

fn refused(c: TimerCfg, build: impl Fn(&mut NetlistBuilder, &TimerCfg)) {
    let mut b = NetlistBuilder::new("top");
    build(&mut b, &c);
    assert!(b.finish().is_err(), "{c:?}");
}

#[test]
fn hostile_parameters_and_widths_are_typed_errors() {
    for c in [
        cfg(0, 0, false, false),
        cfg(TIMER_MAX_CNT_W + 1, 0, false, false),
        cfg(1, TIMER_MAX_PRE_W + 1, false, false),
        cfg(usize::MAX, usize::MAX, false, false),
        cfg(4, 0, false, true),
    ] {
        assert!(!c.is_valid());
        refused(c, |b, c| {
            timer_module(b, c);
        });
        for instance in [false, true] {
            refused(c, |b, c| {
                let clk = b.input_bit("clk");
                let rst = b.input_bit("rst");
                let io = inputs(b, &cfg(1, 0, false, false));
                if instance {
                    assert!(timer_inst(b, "u0", c, &io, clk, rst).is_none());
                } else {
                    assert!(timer(b, c, &io, clk, rst).is_none());
                }
            });
        }
    }
    // a valid configuration fed buses of another one
    let want = cfg(4, 1, true, true);
    for other in [
        cfg(3, 1, true, true),
        cfg(4, 1, false, false),
        cfg(4, 1, true, false),
    ] {
        for instance in [false, true] {
            refused(want, |b, c| {
                let clk = b.input_bit("clk");
                let rst = b.input_bit("rst");
                let io = inputs(b, &other);
                if instance {
                    assert!(timer_inst(b, "u0", c, &io, clk, rst).is_none());
                } else {
                    assert!(timer(b, c, &io, clk, rst).is_none());
                }
            });
        }
    }
}

#[test]
fn module_names_are_injective_and_defined_once() {
    let mut b = NetlistBuilder::new("top");
    let names: Vec<String> = [
        cfg(4, 2, true, true),
        cfg(4, 2, true, false),
        cfg(4, 2, false, false),
        cfg(2, 4, true, true),
    ]
    .iter()
    .map(|c| timer_module(&mut b, c))
    .collect();
    for (i, n) in names.iter().enumerate() {
        assert!(names.iter().skip(i + 1).all(|m| m != n));
    }
    assert_eq!(names[0], timer_module(&mut b, &cfg(4, 2, true, true)));
    assert_eq!(names[0], "timer_w4_p2_c1_r1");
    assert!(b.has_module("up_counter_w4") && b.has_module("up_counter_w2"));
    assert!(b.has_module("port_latch_w2_r0"));
}

#[test]
fn a_foreign_module_of_a_name_the_timer_uses_is_refused() {
    // the timer itself, then each module it instantiates
    for name in [
        "timer_w4_p2_c1_r1",
        "port_latch_w2_r0",
        "up_counter_w2",
        "up_counter_w4",
    ] {
        let cfg = TimerCfg {
            cnt_w: 4,
            pre_w: 2,
            compare: true,
            reload: true,
        };
        let mut b = NetlistBuilder::new("top");
        b.define_module(name, |m| {
            let a = m.input_bit("a");
            m.output_sig("y", a);
        });
        assert!(b.is_ok());
        timer_module(&mut b, &cfg);
        assert!(b.finish().is_err(), "{name}");
        // the inline form instantiates the children too
        if name.starts_with("timer_") {
            continue;
        }
        let mut b = NetlistBuilder::new("top");
        b.define_module(name, |m| {
            let a = m.input_bit("a");
            m.output_sig("y", a);
        });
        let (clk, rst) = (b.input_bit("clk"), b.input_bit("rst"));
        let io = TimerIn {
            en: b.input_bit("en"),
            wr_ctl: b.input_bit("wr_ctl"),
            ctl_d: b.input("ctl_d", 2),
            wr_cnt: b.input_bit("wr_cnt"),
            wdata: b.input("wdata", 4),
            cmp: Some(b.input("cmp", 4)),
            clear_flag: b.input_bit("clear_flag"),
        };
        assert!(timer(&mut b, &cfg, &io, clk, rst).is_none(), "{name}");
        assert_eq!(
            b.error(),
            Some(&hnl_builder::BuildError::ModuleExists(name.to_string()))
        );
    }
    // its own modules, already there, are reused
    let cfg = TimerCfg {
        cnt_w: 4,
        pre_w: 2,
        compare: true,
        reload: true,
    };
    let mut b = NetlistBuilder::new("top");
    let first = timer_module(&mut b, &cfg);
    assert_eq!(timer_module(&mut b, &cfg), first);
    assert!(b.is_ok(), "{:?}", b.error());
}

#[test]
fn ten_bits_of_counter_and_prescaler_is_the_widest_timer() {
    assert_eq!((TIMER_MAX_CNT_W, TIMER_MAX_PRE_W), (10, 10));
    for c in [cfg(11, 10, true, true), cfg(10, 11, true, true)] {
        let mut b = NetlistBuilder::new("top");
        timer_module(&mut b, &c);
        assert!(
            matches!(b.finish(), Err(BuildError::BadParameter(_))),
            "{c:?}"
        );
    }

    // At the maximum: load the counter near the top and run through several prescaler periods
    // of 1024 clocks, over the compare value and the wrap.
    let c = cfg(10, 10, true, true);
    for instance in [false, true] {
        let nl = netlist(c, instance);
        let mut sim = HnlSimulator64::new(&nl).unwrap();
        let mut r = Ref::default();
        let (mut overflows, mut matches) = (0, 0);
        for t in 0..6000u64 {
            let d = Drive {
                rst: u64::from(t == 0),
                en: 1,
                wr_ctl: u64::from(t == 1),
                ctl_d: 1,
                wr_cnt: u64::from(t == 2),
                wdata: 1021,
                cmp: 1022,
                clear: 0,
            };
            apply(&mut sim, &c, d);
            let got = read(&mut sim, &c);
            assert_eq!(got, r.clock(&c, d), "instance={instance} clock {t}");
            overflows += got.1;
            matches += got.2;
            sim.tick("clk").unwrap();
        }
        assert_eq!((overflows, matches), (1, 1), "instance={instance}");
    }
}

#[test]
fn at_the_widest_the_flat_flop_order_is_the_bit_order() {
    // A flat netlist ranks flip-flops by flattened instance name, as strings.
    let flat = netlist(cfg(10, 10, true, true), false)
        .flatten()
        .expect("flattens");
    let top = &flat.modules[&flat.top];
    let mut flops: Vec<_> = top
        .instances
        .iter()
        .filter(|i| i.cell_type == "DFF_R")
        .collect();
    flops.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
    // rank -> (instance, the net bit its flop drives)
    let q: Vec<(&str, u32)> = flops
        .iter()
        .map(|i| (i.name.as_str(), i.connections["Q"].bits[0]))
        .collect();
    // control (2), prescaler (10), counter (10), flag
    assert_eq!(q.len(), 23, "{q:?}");
    for (from, part) in [(2, "u1_pre"), (12, "u2_cnt")] {
        for (bit, (name, drives)) in q[from..from + 10].iter().enumerate() {
            assert!(
                name.starts_with(part) && *drives == bit as u32,
                "rank {} is {name} (bit {drives}), not bit {bit} of {part}: {q:?}",
                from + bit
            );
        }
    }
    assert!(q[..2].iter().all(|(n, _)| n.starts_with("u0_ctl")), "{q:?}");
    assert!(q[22].0.starts_with("u_u3_flag"), "{q:?}");
}
