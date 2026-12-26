//! Every `*_module` builder of the peripheral bricks refuses a foreign module under a name it uses
//! (its own, or one it instantiates) and still reuses its own (#23056).
//!
//! The impostor has exactly the ports of the genuine module, every output tied to 0, so only a
//! comparison of bodies can tell the two apart.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use gate_netlist_format::{Direction, Module, Netlist};
use hnl_bricks_io::*;
use hnl_builder::{BuildError, NetlistBuilder};

/// One builder under test: ask for its module.
type Ask = Box<dyn Fn(&mut NetlistBuilder)>;

fn ask(f: impl Fn(&mut NetlistBuilder) -> String + 'static) -> Ask {
    Box::new(move |b| {
        f(b);
    })
}

fn bricks() -> Vec<Ask> {
    vec![
        ask(|b| {
            gpio_module(
                b,
                &GpioCfg {
                    width: 4,
                    dir: true,
                },
            )
        }),
        ask(|b| input_sync_module(b, &InputSyncCfg { width: 4 })),
        ask(|b| {
            port_latch_module(
                b,
                &PortLatchCfg {
                    width: 4,
                    readback: true,
                },
            )
        }),
        ask(|b| vga_timing_module(b, &VgaTimingCfg::vga_640x480())),
        ask(|b| reset_sync_module(b, &ResetSyncCfg { stages: 3 })),
        ask(|b| {
            let cfg = TimerCfg {
                cnt_w: 4,
                pre_w: 2,
                compare: true,
                reload: true,
            };
            timer_module(b, &cfg)
        }),
        ask(|b| clock_enable_div_module(b, &ClockEnableDivCfg { div_w: 4 })),
    ]
}

fn genuine(brick: &Ask) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    brick(&mut b);
    b.finish().expect("the genuine brick builds")
}

fn impostor(b: &mut NetlistBuilder, name: &str, like: &Module) {
    b.define_module(name, |m| {
        for p in &like.ports {
            if p.direction == Direction::Input {
                m.input(&p.name, p.width as usize);
            } else {
                let zero = m.konst_bus(0, p.width as usize);
                m.output_bus(&p.name, &zero);
            }
        }
    });
    assert!(b.is_ok(), "impostor {name}: {:?}", b.error());
}

#[test]
fn a_foreign_module_with_the_right_ports_is_refused() {
    for brick in bricks() {
        for (name, module) in genuine(&brick).modules.iter().filter(|(n, _)| *n != "top") {
            let mut b = NetlistBuilder::new("top");
            impostor(&mut b, name, module);
            brick(&mut b);
            assert_eq!(b.error(), Some(&BuildError::ModuleExists(name.clone())));
        }
    }
}

#[test]
fn the_genuine_module_is_reused_here_and_from_a_child_scope() {
    for brick in bricks() {
        let once = genuine(&brick);
        let mut b = NetlistBuilder::new("top");
        brick(&mut b);
        brick(&mut b);
        b.define_module("wrapper", |m| brick(m));
        let mut nl = b.finish().expect("reuse builds");
        assert!(nl.modules.remove("wrapper").is_some());
        assert_eq!(nl.modules, once.modules);
    }
}
