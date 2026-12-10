//! Spec 5.3: `from_netlist` is deterministic. The same design built with
//! different insertion orders (modules, nets, instances, connections) gives
//! the same `FlatNetlist`, the same bytes and the same identity.
//!
//! `HashMap` iteration order differs between *runs* (random seed per map),
//! and the shuffles here change it between *builds* inside one run, so a
//! conversion that let map order leak into the output would fail here
//! with overwhelming probability.
#![cfg(feature = "hnl")]

mod common;
mod hnl_common;

use common::Rng;
use gate_netlist_format::{Instance, Module, NetSlice, Netlist};
use hnl_common::*;
use hnl_flat::{from_netlist, identity, write};

const SHUFFLES: usize = 30;

fn canonical(nl: &Netlist) -> (Vec<u8>, String) {
    let bytes = write(&from_netlist(nl).unwrap()).unwrap();
    let id = identity(&bytes);
    (bytes, id)
}

fn all_designs() -> Vec<(&'static str, Netlist)> {
    vec![
        ("spec", spec_counter_hnl()),
        ("counter", designs::counter()),
        ("hier", designs::hierarchy()),
        ("rf", designs::register_file()),
        ("consts", designs::constants_and_bufs()),
        ("rs", rs_flops_hnl()),
        ("bus_clk", clock_in_a_bus_hnl()),
    ]
}

#[test]
fn shuffled_insertion_orders_give_identical_bytes_and_identity() {
    let mut rng = Rng::new(0xD37);
    for (name, nl) in all_designs() {
        let (bytes, id) = canonical(&nl);
        for round in 0..SHUFFLES {
            let s = shuffled(&nl, &mut rng);
            let (b2, id2) = canonical(&s);
            assert_eq!(b2, bytes, "{name}: shuffle {round} changed the bytes");
            assert_eq!(id2, id, "{name}: shuffle {round} changed the identity");
        }
    }
}

#[test]
fn a_json_round_trip_does_not_change_the_identity() {
    for (name, nl) in all_designs() {
        let (_, id) = canonical(&nl);
        let json = nl.to_json().unwrap();
        let back = Netlist::from_json(&json).unwrap();
        assert_eq!(canonical(&back).1, id, "{name}");
        // ... and neither does a shuffled copy that went through JSON.
        let mut rng = Rng::new(7);
        let s = shuffled(&back, &mut rng);
        let json2 = s.to_json().unwrap();
        assert_eq!(
            canonical(&Netlist::from_json(&json2).unwrap()).1,
            id,
            "{name}"
        );
    }
}

/// Two cells whose flattened names are the same string, `a_b_c`, from two
/// different hierarchy paths (`a_b` + `c` and `a` + `b_c`). `flatten` makes
/// them unique by appending `_1` to the one it meets *second*, and it meets
/// instances in declaration order. So here, and only here, the order of the
/// `instances` list is part of the design.
fn clashing_names(first_is_not: bool) -> Netlist {
    let leaf = |ty: &str, inst_name: &str| {
        let mut m = Module::new("m");
        m.ports = vec![input("i", 1), output("o", 1)];
        m.instances = vec![inst(inst_name, ty, &[("A", "i", 0), ("Y", "o", 0)])];
        m
    };
    let (ty0, ty1) = if first_is_not {
        ("NOT", "BUF")
    } else {
        ("BUF", "NOT")
    };
    let mut nl = Netlist::new("top");
    nl.modules.insert("m0".to_string(), leaf(ty0, "c"));
    nl.modules.insert("m1".to_string(), leaf(ty1, "b_c"));
    let mut top = Module::new("top");
    top.ports = vec![input("x", 1), output("y", 2)];
    let call = |name: &str, module: &str, out_bit: u32| {
        Instance::new(name, module)
            .connect("i", NetSlice::single("x", 0))
            .connect("o", NetSlice::single("y", out_bit))
    };
    top.instances = vec![call("a_b", "m0", 0), call("a", "m1", 1)];
    nl.modules.insert("top".to_string(), top);
    nl
}

/// Known limitation, pinned so that nobody mistakes it for a guarantee: the
/// determinism of spec 5.3 holds for netlists whose flattened instance names
/// are already distinct. When two hierarchy paths flatten to the same string,
/// `flatten()` itself picks the survivor by declaration order, and
/// `from_netlist` inherits that. (The name `a_b_c` below is produced twice.)
#[test]
fn flatten_name_clashes_make_the_result_depend_on_declaration_order() {
    // The same two instances, declared in the opposite order.
    let mut a = clashing_names(true);
    let mut b = clashing_names(true);
    b.modules.get_mut("top").unwrap().instances.reverse();
    let (ba, _) = canonical(&a);
    let (bb, _) = canonical(&b);
    assert_ne!(
        ba, bb,
        "if this starts to pass equal, flatten changed: update the docs"
    );
    // Still deterministic for one fixed declaration order.
    a.modules.get_mut("top").unwrap().instances.reverse();
    assert_eq!(canonical(&a).0, bb);
}
