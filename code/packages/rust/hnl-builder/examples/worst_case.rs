//! Worst-case shapes at the limits: how long does each take and how much
//! memory (Linux `VmHWM`, the process high-water mark) does it need?
//!
//! One shape per process, so the high-water mark belongs to that shape:
//!
//! ```text
//! cargo run --release -p hnl-builder --example worst_case -- wires_1m
//! cargo run --release -p hnl-builder --example worst_case -- all     # re-runs itself per shape
//! ```
//!
//! Each line is `shape=<name> verdict=<ok|refused:why> secs=<f> hwm_kb=<n>`.
//! `tests/hostile_release.rs` runs every shape and asserts the 2 s / 256 MB
//! envelope (release builds only).  This example, not the library, reads the
//! clock and `/proc`: the library itself stays free of both.

use std::process::Command;
use std::time::Instant;

use hnl_builder::datapath::{clog2, regfile, RegFileCfg, WritePort};
use hnl_builder::{Bus, Limits, NetlistBuilder, HARD_MAX_NETS};

pub const SHAPES: &[&str] = &[
    "wires_250k",
    "wires_1m_raised",
    "cells_100k",
    "regfile_512x32",
    "ports_61x4096",
    "modules_4096",
    "ports_99k_instance",
    "ports_150k_instance",
    "fanout_outputs",
    "empty_instances",
    "gather_instances",
    "wide_instance_outputs",
    "hier_doubling",
    "total_bits",
    "long_names",
];

fn hwm_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        })
        .unwrap_or(0)
}

fn verdict<T>(r: Result<T, hnl_builder::BuildError>) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(e) => format!("refused:{}", e.to_string().replace(' ', "_")),
    }
}

fn run(shape: &str) -> String {
    match shape {
        "wires_250k" | "wires_1m_raised" => {
            // `wires_1m_raised` lifts the net-bit limit to the format ceiling.
            let (mut left, mut b) = if shape == "wires_250k" {
                (249_000, NetlistBuilder::new("top"))
            } else {
                (
                    999_000,
                    NetlistBuilder::with_limits(
                        "top",
                        Limits {
                            max_nets: HARD_MAX_NETS,
                            ..Limits::DEFAULT
                        },
                    ),
                )
            };
            while left > 0 {
                let w = left.min(4096);
                let _ = b.wires("w", w);
                left -= w;
            }
            verdict(b.finish())
        }
        "cells_100k" => {
            let mut b = NetlistBuilder::new("top");
            let a = b.input_bit("a");
            let mut x = a;
            for _ in 0..99_990 {
                x = b.not(x);
            }
            b.output_sig("y", x);
            verdict(b.finish())
        }
        "regfile_512x32" => {
            let mut b = NetlistBuilder::new("top");
            let clk = b.input("clk", 1)[0];
            let rst = b.input("rst", 1)[0];
            let cfg = RegFileCfg {
                regs: 512,
                width: 32,
                read_ports: 2,
                write_ports: 1,
            };
            let aw = clog2(cfg.regs);
            let we = b.input("we", 1)[0];
            let wa = b.input("wa", aw);
            let wd = b.input("wd", cfg.width);
            let ra0 = b.input("ra0", aw);
            let ra1 = b.input("ra1", aw);
            let outs = regfile(
                &mut b,
                cfg,
                clk,
                rst,
                &[WritePort {
                    we,
                    addr: wa,
                    data: wd,
                }],
                &[ra0, ra1],
            );
            for (i, o) in outs.iter().enumerate() {
                b.output_bus(&format!("rd{i}"), o);
            }
            verdict(b.finish())
        }
        "ports_61x4096" => {
            let mut b = NetlistBuilder::new("top");
            for p in 0..61 {
                let _ = b.input(&format!("i{p}"), 4096);
            }
            verdict(b.finish())
        }
        "modules_4096" => {
            let mut b = NetlistBuilder::new("top");
            for k in 0..4095 {
                b.define_module(&format!("m{k}"), |m| {
                    let a = m.input_bit("a");
                    let y = m.not(a);
                    m.output_sig("y", y);
                });
            }
            verdict(b.finish())
        }
        "ports_99k_instance" | "ports_150k_instance" => {
            let k = if shape == "ports_99k_instance" {
                99_000
            } else {
                150_000
            };
            let mut b = NetlistBuilder::new("top");
            b.define_module("wide", |m| {
                for p in 0..k {
                    m.input(&format!("i{p}"), 1);
                }
            });
            let x = b.input("x", 1);
            let names: Vec<String> = (0..k).map(|p| format!("i{p}")).collect();
            let conns: Vec<(&str, &Bus)> = names.iter().map(|n| (n.as_str(), &x)).collect();
            let _ = b.instance("u", "wide", &conns);
            verdict(b.finish())
        }
        "fanout_outputs" => {
            let mut b = NetlistBuilder::new("top");
            let a = b.input("a", 1);
            for i in 0..200_000 {
                b.output_bus(&format!("o{i}"), &a);
            }
            verdict(b.finish())
        }
        "empty_instances" => {
            let mut b = NetlistBuilder::new("top");
            b.define_module("e", |_| {});
            for _ in 0..2_000_000 {
                let _ = b.instance("u", "e", &[]);
            }
            verdict(b.finish())
        }
        "gather_instances" => {
            let mut b = NetlistBuilder::new("top");
            b.define_module("sink", |m| {
                let _ = m.input("d", 4096);
            });
            let a = b.input("a", 4096);
            let src = b.not_bus(&a);
            for i in 0..300 {
                let _ = b.instance(&format!("u{i}"), "sink", &[("d", &src)]);
            }
            verdict(b.finish())
        }
        "wide_instance_outputs" => {
            let mut b = NetlistBuilder::new("top");
            b.define_module("e", |m| {
                for p in 0..60 {
                    m.output(&format!("o{p}"), 4096);
                }
            });
            for i in 0..100_000 {
                let _ = b.instance(&format!("u{i}"), "e", &[]);
            }
            verdict(b.finish())
        }
        "hier_doubling" => {
            let mut b = NetlistBuilder::new("top");
            b.define_module("m0", |m| {
                let a = m.input("a", 1);
                m.output_bus("y0", &a);
                m.output_bus("y1", &a);
            });
            for i in 1..=30usize {
                let prev = format!("m{}", i - 1);
                b.define_module(&format!("m{i}"), |m| {
                    let a = m.input("a", 1);
                    let o1 = m.instance("u1", &prev, &[("a", &a)]);
                    let o2 = m.instance("u2", &prev, &[("a", &a)]);
                    let y0 = m.out_bus(&o1, "y0");
                    let y1 = m.out_bus(&o2, "y1");
                    m.output_bus("y0", &y0);
                    m.output_bus("y1", &y1);
                });
            }
            verdict(b.finish())
        }
        "total_bits" => {
            let mut b = NetlistBuilder::new("top");
            for k in 0..20 {
                b.define_module(&format!("m{k}"), |m| {
                    for p in 0..60 {
                        m.output(&format!("o{p}"), 4096);
                    }
                });
            }
            verdict(b.finish())
        }
        "long_names" => {
            let mut b = NetlistBuilder::new("top");
            for i in 0..5_000 {
                let n = format!("{}{i}", "n".repeat(100));
                let _ = b.input(&n, 8);
            }
            verdict(b.finish())
        }
        other => format!("unknown_shape:{other}"),
    }
}

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_else(|| "all".to_string());
    if arg == "all" {
        let me = std::env::current_exe().expect("current exe");
        for s in SHAPES {
            let out = Command::new(&me).arg(s).output().expect("spawn");
            print!("{}", String::from_utf8_lossy(&out.stdout));
        }
        return;
    }
    let t = Instant::now();
    let v = run(&arg);
    println!(
        "shape={arg} verdict={v} secs={:.3} hwm_kb={}",
        t.elapsed().as_secs_f64(),
        hwm_kb()
    );
}
