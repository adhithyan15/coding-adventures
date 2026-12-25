//! The three port bricks of slice B4, simulated against plain arithmetic in every small
//! configuration, in inline and instance form, plus hostile parameters and injective names.

use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator64;
use hnl_bricks_io::{
    gpio, gpio_inst, gpio_module, input_sync, input_sync_inst, input_sync_module, port_latch,
    port_latch_inst, port_latch_module, GpioCfg, GpioIn, InputSyncCfg, PortLatchCfg,
    PORT_MAX_WIDTH,
};
use hnl_builder::NetlistBuilder;

/// A deterministic pseudo-random stream (xorshift), so a failure reproduces.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn set(sim: &mut HnlSimulator64, name: &str, width: usize, v: u64) {
    let lanes: Vec<u64> = (0..width)
        .map(|i| u64::from((v >> i) & 1 == 1) * u64::MAX)
        .collect();
    sim.set_input_lanes(name, &lanes).unwrap();
}

fn read(sim: &HnlSimulator64, name: &str) -> u64 {
    sim.read_lane(name, 0).unwrap()
}

fn latch_netlist(cfg: PortLatchCfg, instance: bool) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let we = b.input_bit("we");
    let d = b.input("d", cfg.width);
    let o = if instance {
        port_latch_inst(&mut b, "u0", &cfg, &d, we, clk, rst).unwrap()
    } else {
        port_latch(&mut b, &cfg, &d, we, clk, rst).unwrap()
    };
    b.output_bus("q", &o.q);
    assert_eq!(o.rd.is_some(), cfg.readback);
    if let Some(rd) = &o.rd {
        b.output_bus("rd", rd);
    }
    b.finish().expect("builds")
}

#[test]
fn port_latch_follows_the_last_write_in_both_forms() {
    for width in [1, 3, 4, 16] {
        for readback in [false, true] {
            for instance in [false, true] {
                let cfg = PortLatchCfg { width, readback };
                let nl = latch_netlist(cfg, instance);
                let mut sim = HnlSimulator64::new(&nl).unwrap();
                let mut rng = Rng(0x9e37_79b9 + width as u64);
                let mut q = 0u64;
                let mask = (1u64 << width) - 1;
                for t in 0..200u64 {
                    let rst = u64::from(t == 0 || (rng.next() & 15) == 0);
                    let we = rng.next() & 1;
                    let d = rng.next() & mask;
                    set(&mut sim, "rst", 1, rst);
                    set(&mut sim, "we", 1, we);
                    set(&mut sim, "d", width, d);
                    let shown = if rst == 1 { 0 } else { q };
                    assert_eq!(read(&sim, "q"), shown, "w={width} t={t}");
                    if readback {
                        assert_eq!(read(&sim, "rd"), shown);
                    }
                    sim.tick("clk").unwrap();
                    q = match (rst, we) {
                        (1, _) => 0,
                        (0, 1) => d,
                        _ => q,
                    };
                }
            }
        }
    }
}

#[test]
fn input_sync_shows_the_pin_two_clocks_late() {
    for width in [1, 3, 8, 16] {
        for instance in [false, true] {
            let cfg = InputSyncCfg { width };
            let mut b = NetlistBuilder::new("top");
            let clk = b.input_bit("clk");
            let rst = b.input_bit("rst");
            let pin = b.input("pin_in", width);
            let q = if instance {
                input_sync_inst(&mut b, "u0", &cfg, &pin, clk, rst).unwrap()
            } else {
                input_sync(&mut b, &cfg, &pin, clk, rst).unwrap()
            };
            b.output_bus("q", &q);
            let nl = b.finish().unwrap();
            let mut sim = HnlSimulator64::new(&nl).unwrap();
            let mut rng = Rng(77 + width as u64);
            let mask = (1u64 << width) - 1;
            let (mut s1, mut s2) = (0u64, 0u64);
            for t in 0..200u64 {
                let rst = u64::from(t == 0 || (rng.next() & 31) == 0);
                let pin = rng.next() & mask;
                set(&mut sim, "rst", 1, rst);
                set(&mut sim, "pin_in", width, pin);
                assert_eq!(read(&sim, "q"), if rst == 1 { 0 } else { s2 }, "t={t}");
                sim.tick("clk").unwrap();
                (s1, s2) = if rst == 1 { (0, 0) } else { (pin, s1) };
            }
        }
    }
}

fn gpio_netlist(cfg: GpioCfg, instance: bool) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let io = GpioIn {
        sel: b.input_bit("sel"),
        we: b.input_bit("we"),
        reg_addr: b.input("reg_addr", 2),
        wdata: b.input("wdata", cfg.width),
        pin_in: b.input("pin_in", cfg.width),
    };
    let o = if instance {
        gpio_inst(&mut b, "u0", &cfg, &io, clk, rst).unwrap()
    } else {
        gpio(&mut b, &cfg, &io, clk, rst).unwrap()
    };
    b.output_bus("rdata", &o.rdata);
    b.output_bus("pin_out", &o.pin_out);
    b.output_bus("pin_oe", &o.pin_oe);
    b.finish().expect("builds")
}

#[test]
fn gpio_register_map_in_both_forms_and_both_directions() {
    for width in [1, 3, 4, 16] {
        for dir in [false, true] {
            for instance in [false, true] {
                let cfg = GpioCfg { width, dir };
                let nl = gpio_netlist(cfg, instance);
                let mut sim = HnlSimulator64::new(&nl).unwrap();
                let mask = (1u64 << width) - 1;
                let mut rng = Rng(5 + width as u64);
                let (mut out, mut dirr, mut s1, mut s2) = (0u64, 0u64, 0u64, 0u64);
                for t in 0..300u64 {
                    let rst = u64::from(t == 0 || (rng.next() & 63) == 0);
                    let sel = rng.next() & 1;
                    let we = rng.next() & 1;
                    let a = rng.next() & 3;
                    let wd = rng.next() & mask;
                    let pin = rng.next() & mask;
                    for (n, w, v) in [
                        ("rst", 1, rst),
                        ("sel", 1, sel),
                        ("we", 1, we),
                        ("reg_addr", 2, a),
                        ("wdata", width, wd),
                        ("pin_in", width, pin),
                    ] {
                        set(&mut sim, n, w, v);
                    }
                    let held = |v: u64| if rst == 1 { 0 } else { v };
                    let dir_read = if dir { held(dirr) } else { 0 };
                    let want = [held(out), dir_read, held(s2), 0][a as usize];
                    assert_eq!(read(&sim, "rdata"), want, "w={width} dir={dir} t={t}");
                    assert_eq!(read(&sim, "pin_out"), held(out));
                    assert_eq!(read(&sim, "pin_oe"), if dir { held(dirr) } else { mask });
                    sim.tick("clk").unwrap();
                    if rst == 1 {
                        (out, dirr, s1, s2) = (0, 0, 0, 0);
                    } else {
                        if sel & we == 1 && a == 0 {
                            out = wd;
                        }
                        if sel & we == 1 && a == 1 {
                            dirr = wd;
                        }
                        (s1, s2) = (pin, s1);
                    }
                }
            }
        }
    }
}

#[test]
fn module_names_carry_every_parameter() {
    let mut b = NetlistBuilder::new("top");
    let mut names = Vec::new();
    for width in 1..=PORT_MAX_WIDTH {
        for flag in [false, true] {
            names.push(port_latch_module(
                &mut b,
                &PortLatchCfg {
                    width,
                    readback: flag,
                },
            ));
            names.push(gpio_module(&mut b, &GpioCfg { width, dir: flag }));
        }
        names.push(input_sync_module(&mut b, &InputSyncCfg { width }));
    }
    assert!(b.is_ok());
    let unique: std::collections::BTreeSet<&String> = names.iter().collect();
    assert_eq!(unique.len(), names.len());
    assert!(names.contains(&"port_latch_w4_r1".to_string()));
    assert!(names.contains(&"input_sync_w4".to_string()));
    assert!(names.contains(&"gpio_w4_d1".to_string()));
}

#[test]
fn hostile_widths_are_typed_errors_never_panics() {
    for width in [0, PORT_MAX_WIDTH + 1, 64, usize::MAX] {
        let cfg_l = PortLatchCfg {
            width,
            readback: true,
        };
        let cfg_s = InputSyncCfg { width };
        let cfg_g = GpioCfg { width, dir: true };
        assert!(!cfg_l.is_valid() && !cfg_s.is_valid() && !cfg_g.is_valid());
        for which in 0..3 {
            let mut b = NetlistBuilder::new("top");
            match which {
                0 => drop(port_latch_module(&mut b, &cfg_l)),
                1 => drop(input_sync_module(&mut b, &cfg_s)),
                _ => drop(gpio_module(&mut b, &cfg_g)),
            }
            assert!(!b.is_ok());
            assert!(b.finish().is_err());
        }
        let mut b = NetlistBuilder::new("top");
        let s = b.input_bit("s");
        let d = b.input("d", 1);
        assert!(port_latch(&mut b, &cfg_l, &d, s, s, s).is_none());
        let mut b = NetlistBuilder::new("top");
        let s = b.input_bit("s");
        let d = b.input("d", 1);
        assert!(input_sync(&mut b, &cfg_s, &d, s, s).is_none());
        let mut b = NetlistBuilder::new("top");
        let s = b.input_bit("s");
        let a = b.input("a", 2);
        let d = b.input("d", 1);
        let io = GpioIn {
            sel: s,
            we: s,
            reg_addr: a,
            wdata: d.clone(),
            pin_in: d,
        };
        assert!(gpio(&mut b, &cfg_g, &io, s, s).is_none());
    }
}

#[test]
fn a_bus_of_the_wrong_width_is_refused() {
    let mut b = NetlistBuilder::new("top");
    let s = b.input_bit("s");
    let d = b.input("d", 3);
    let cfg = PortLatchCfg {
        width: 4,
        readback: false,
    };
    assert!(port_latch(&mut b, &cfg, &d, s, s, s).is_none());
    assert!(!b.is_ok());
    let mut b = NetlistBuilder::new("top");
    let s = b.input_bit("s");
    let d = b.input("d", 3);
    assert!(input_sync(&mut b, &InputSyncCfg { width: 4 }, &d, s, s).is_none());
    let mut b = NetlistBuilder::new("top");
    let s = b.input_bit("s");
    let d = b.input("d", 4);
    let a = b.input("a", 1);
    let io = GpioIn {
        sel: s,
        we: s,
        reg_addr: a,
        wdata: d.clone(),
        pin_in: d,
    };
    assert!(gpio(
        &mut b,
        &GpioCfg {
            width: 4,
            dir: true
        },
        &io,
        s,
        s
    )
    .is_none());
    assert!(!b.is_ok());
}
