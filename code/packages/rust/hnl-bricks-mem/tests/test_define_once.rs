//! Every `*_module` builder of the storage bricks refuses a foreign module under a name it uses
//! (its own, or one it instantiates) and still reuses its own (#23056).
//!
//! The impostor has exactly the ports of the genuine module, every output tied to 0, so only a
//! comparison of bodies can tell the two apart.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use gate_netlist_format::{Direction, Module, Netlist};
use hnl_bricks_mem::*;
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
        ask(|b| read_reg_module(b, 4)),
        ask(|b| {
            let cfg = RomImageCfg {
                addr_w: 2,
                data_w: 3,
                image: vec![1, 5, 2, 7],
                read: RomRead::Sync1,
            };
            rom_image_module(b, &cfg)
        }),
        ask(|b| register_module(b, 4)),
        ask(|b| {
            let cfg = RegFileCfg {
                regs: 3,
                width: 2,
                read_ports: 2,
                write_ports: 1,
            };
            regfile_module(b, cfg)
        }),
        ask(|b| up_counter_module(b, 4)),
        ask(|b| stack_module(b, StackCfg { depth: 3, width: 4 })),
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
