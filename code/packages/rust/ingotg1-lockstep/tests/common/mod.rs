//! Shared helpers of the integration tests.
#![allow(dead_code)]

use gate_netlist_format::Netlist;
use ingotg1_lockstep::mutation::{plan, Fault, Mutation};
use ingotg1_lockstep::scenario::Batch;
use ingotg1_lockstep::{corpus, Reference};
use ingotg1_netlist::build_top;

/// The healthy chip, `build_top(4, 8)`.
pub fn chip() -> Netlist {
    build_top(4, 8).expect("the chip builds")
}

/// The healthy chip, flattened.
pub fn flat() -> Netlist {
    chip().flatten().expect("flattens")
}

/// The references of some batches.
pub fn refs(batches: Vec<Batch>) -> Vec<Reference> {
    batches
        .into_iter()
        .map(|b| Reference::build(b).expect("the models agree"))
        .collect()
}

/// A small, fast reference set: one acceptance batch and one mixed batch.
pub fn small_refs() -> Vec<Reference> {
    let mut b = corpus::acceptance().expect("acceptance");
    b.truncate(1);
    let mut r = refs(b);
    r.push(Reference::build(corpus::mixed(1, 900).expect("mixed")).expect("reference"));
    r
}

/// The plan index of the fault `fault` on the cell called `name`.
pub fn index_of(flat: &Netlist, name: &str, fault: Fault) -> usize {
    plan(flat)
        .iter()
        .position(|m| m.name == name && m.fault == fault)
        .unwrap_or_else(|| panic!("no mutation {fault:?} on {name}"))
}

/// The plan entry at `index`.
pub fn mutation(flat: &Netlist, index: usize) -> Mutation {
    plan(flat)[index].clone()
}

/// The name of the instance that drives pin `pin` of instance `inst` (one hop upstream).
pub fn driver_of(flat: &Netlist, inst: &str, pin: &str) -> String {
    let top = &flat.modules[&flat.top];
    let i = top
        .instances
        .iter()
        .find(|i| i.name == inst)
        .unwrap_or_else(|| panic!("no instance {inst}"));
    let s = &i.connections[pin];
    top.instances
        .iter()
        .find(|j| {
            ["Y", "Q"].iter().any(|p| {
                j.connections
                    .get(*p)
                    .is_some_and(|o| o.net == s.net && o.bits == s.bits)
            })
        })
        .map(|j| j.name.clone())
        .unwrap_or_else(|| panic!("nothing drives {inst}.{pin}"))
}

/// The name of the instance that drives bit `bit` of the output port `port`.
pub fn driver_of_port(flat: &Netlist, port: &str, bit: u32) -> String {
    let top = &flat.modules[&flat.top];
    top.instances
        .iter()
        .find(|j| {
            ["Y", "Q"].iter().any(|p| {
                j.connections
                    .get(*p)
                    .is_some_and(|o| o.net == port && o.bits.contains(&bit))
            })
        })
        .map(|j| j.name.clone())
        .unwrap_or_else(|| panic!("nothing drives {port}[{bit}]"))
}
