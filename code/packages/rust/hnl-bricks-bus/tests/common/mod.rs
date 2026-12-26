//! Shared test equipment: a netlist driver by port name, and netlist builder helpers.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

pub mod bus;
pub mod slaves;

use gate_netlist_format::Netlist;
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist, Machine};

/// Make module `name` the top and flatten it.
pub fn flatten(mut nl: Netlist, name: &str) -> FlatNetlist {
    nl.top = name.to_string();
    from_netlist(&nl).expect("converts")
}

/// Build one module and flatten it.
pub fn module(name: impl FnOnce(&mut NetlistBuilder) -> String) -> FlatNetlist {
    let mut b = NetlistBuilder::new("unused_root");
    let n = name(&mut b);
    let nl = b.finish().expect("builds");
    flatten(nl, &n)
}

fn bits(net: &FlatNetlist, input: &dyn Fn(&str) -> u64) -> Vec<bool> {
    net.inputs
        .iter()
        .flat_map(|p| {
            let v = if p.name == "clk" { 0 } else { input(&p.name) };
            (0..p.width).map(move |k| (v >> k) & 1 == 1)
        })
        .collect()
}

fn named(net: &FlatNetlist, out: &[bool]) -> Vec<(String, u64)> {
    let mut at = 0;
    net.outputs
        .iter()
        .map(|p| {
            let w = p.bits.len();
            let v = out[at..at + w]
                .iter()
                .enumerate()
                .map(|(k, &b)| u64::from(b) << k)
                .sum();
            at += w;
            (p.name.clone(), v)
        })
        .collect()
}

/// One clock: every input by port name, outputs back as `(name, value)`.
pub fn clock(
    net: &FlatNetlist,
    m: &mut Machine<'_>,
    input: &dyn Fn(&str) -> u64,
) -> Vec<(String, u64)> {
    named(net, &m.step(&bits(net, input)).unwrap())
}

/// The outputs for these inputs without a clock edge.
pub fn peek(net: &FlatNetlist, m: &Machine<'_>, input: &dyn Fn(&str) -> u64) -> Vec<(String, u64)> {
    named(net, &m.outputs(&bits(net, input)).unwrap())
}

/// The value of the output `name`, 0 if the netlist has none.
pub fn out(o: &[(String, u64)], name: &str) -> u64 {
    o.iter().find(|(n, _)| n == name).map_or(0, |(_, v)| *v)
}
