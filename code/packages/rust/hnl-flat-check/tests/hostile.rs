//! Hostile sources and hostile names: things a reviewer found, and the refusals that answer them.
//!
//! * a source port whose name looks like a list of flat ports (`x[1] y`) must not be accepted
//!   against two flat ports `x` and `y`, whatever the comparison does with strings;
//! * a source that makes the walk exponential must stop at a bound, not run for ever;
//! * a source the converter would refuse for its declarations must be refused here too.

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hnl_flat::{write, Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, OutputPort, Symbol};
use hnl_flat_check::{check, check_bytes, elab_limits, Refusal, SourceDefect};

fn one(m: gate_netlist_format::Module) -> Netlist {
    netlist("t", vec![m])
}

fn defect(nl: &Netlist) -> SourceDefect {
    match check(nl, &FlatNetlist::default()) {
        Err(Refusal::Source(d)) => d,
        other => panic!("expected a source defect, got {other:?}"),
    }
}

/// `o = NOT <input named name>`.
fn inverter_on(name: &str) -> Netlist {
    one(module(
        "t",
        &[(name, IN, 1), ("o", OUT, 1)],
        &[],
        vec![inst("u0", "NOT", &[("A", name, 0), ("Y", "o", 0)])],
    ))
}

#[test]
fn a_source_port_named_like_two_flat_ports_is_refused() {
    // The source has ONE input `x[1] y`.  The flat file has TWO inputs `x` and `y` and an output
    // that reads `y` instead of the inverter.  Compared as text the port lists were equal.
    let nl = inverter_on("x[1] y");
    let flat = FlatNetlist {
        top: "t".into(),
        inputs: vec![
            InputPort {
                name: "x".into(),
                width: 1,
            },
            InputPort {
                name: "y".into(),
                width: 1,
            },
        ],
        outputs: vec![OutputPort {
            name: "o".into(),
            bits: vec![3],
        }],
        cells: vec![Cell {
            kind: CellKind::Not,
            ins: vec![2],
        }],
        ..FlatNetlist::default()
    };
    let bytes = write(&flat).unwrap();
    let r = check_bytes(&nl, &bytes).unwrap_err();
    assert!(
        matches!(
            r,
            Refusal::Source(SourceDefect::BadName { what: "port", .. })
        ),
        "{r:?}"
    );
    assert!(r.to_string().contains("name grammar"), "{r}");
}

#[test]
fn port_lists_are_compared_as_lists_not_as_text() {
    // Even with legal names, one source input `a` against flat inputs `a` and a second port whose
    // name would read as `a"[1] "b` in a message: the lists differ in length and in names.
    let nl = inverter_on("a");
    let mut flat = flat_of(&nl);
    flat.inputs.push(InputPort {
        name: "b".into(),
        width: 1,
    });
    let r = check(&nl, &flat).unwrap_err();
    assert!(matches!(
        r,
        Refusal::Ports {
            direction: "input",
            ..
        }
    ));
    // The message quotes the names, so a name cannot pose as two.
    assert!(r.to_string().contains("\"a\"[1]"), "{r}");
}

#[test]
fn an_extra_output_in_the_file_is_refused_not_ignored() {
    // The old `zip` stopped at the shorter list, so a file with one more output than the source
    // had its extra output unchecked.
    let nl = inverter_on("a");
    let mut flat = flat_of(&nl);
    flat.outputs.push(OutputPort {
        name: "extra".into(),
        bits: vec![0],
    });
    assert!(matches!(
        check(&nl, &flat),
        Err(Refusal::Ports {
            direction: "output",
            ..
        })
    ));
}

#[test]
fn an_output_with_a_different_width_is_refused_before_any_bit_is_read() {
    let nl = inverter_on("a");
    let mut flat = flat_of(&nl);
    flat.outputs[0].bits.push(0);
    assert!(matches!(
        check(&nl, &flat),
        Err(Refusal::Ports {
            direction: "output",
            ..
        })
    ));
    flat.outputs[0].bits.clear();
    assert!(matches!(
        check(&nl, &flat),
        Err(Refusal::Ports {
            direction: "output",
            ..
        })
    ));
}

#[test]
fn names_outside_the_hnlf_grammar_are_source_defects() {
    // top, output port, and the Q net of a flip-flop (the symbol the flat file would carry).
    let mut nl = inverter_on("a");
    nl.top = "bad name".into();
    let m = nl.modules.remove("t").unwrap();
    nl.modules.insert("bad name".into(), m);
    assert!(matches!(
        defect(&nl),
        SourceDefect::BadName { what: "top", .. }
    ));

    let nl = one(module(
        "t",
        &[("a", IN, 1), ("o p", OUT, 1)],
        &[],
        vec![inst("u0", "NOT", &[("A", "a", 0), ("Y", "o p", 0)])],
    ));
    assert!(matches!(
        defect(&nl),
        SourceDefect::BadName { what: "port", .. }
    ));

    let nl = one(module(
        "t",
        &[("clk", IN, 1), ("d", IN, 1), ("o", OUT, 1)],
        &[("q n", 1)],
        vec![
            inst(
                "f",
                "DFF",
                &[("D", "d", 0), ("CLK", "clk", 0), ("Q", "q n", 0)],
            ),
            inst("b", "BUF", &[("A", "q n", 0), ("Y", "o", 0)]),
        ],
    ));
    let d = defect(&nl);
    assert!(matches!(d, SourceDefect::BadName { what: "symbol", .. }));
    assert!(d.to_string().contains("symbol name"));

    let long = "n".repeat(elab_limits::MAX_NAME_LEN + 1);
    assert!(matches!(
        defect(&inverter_on(&long)),
        SourceDefect::BadName { what: "port", .. }
    ));
    // A leading digit is outside the grammar; `.` and `$` inside are not.
    assert!(matches!(
        defect(&inverter_on("1a")),
        SourceDefect::BadName { .. }
    ));
    assert!(check(&inverter_on("a.b$c"), &flat_of(&inverter_on("a.b$c"))).is_ok());
}

#[test]
fn an_exponential_hierarchy_stops_at_the_instance_bound() {
    // Forty modules, each instantiating the next one twice, and no primitive at all: 2^40
    // instances.  Counting instances makes this a refusal in milliseconds.
    let mut mods = Vec::new();
    for i in 0..40 {
        let next = format!("m{}", i + 1);
        let insts = if i < 39 {
            vec![
                sub("x", &next, &[("a", "a", &[0])]),
                sub("y", &next, &[("a", "a", &[0])]),
            ]
        } else {
            vec![]
        };
        mods.push(module(&format!("m{i}"), &[("a", IN, 1)], &[], insts));
    }
    let nl = netlist("m0", mods);
    // Termination is the assertion: without the bound this would not return.
    // (Whichever bound trips first: the instance count or the work, which counts path bytes.)
    assert!(matches!(
        defect(&nl),
        SourceDefect::TooBig("instances" | "elaboration steps")
    ));
    assert!(defect(&nl).to_string().contains("too many"));
}

#[test]
fn name_clashes_are_bounded() {
    // `m` holds N leaves all called `g`, so all N want the name `i_g`; the k-th probes k names.
    let n = 2_200;
    let mut insts = Vec::new();
    let mut nets = Vec::new();
    let names: Vec<String> = (0..n).map(|i| format!("n{i}")).collect();
    for name in &names {
        nets.push((name.as_str(), 1));
        insts.push(inst("g", "NOT", &[("A", "a", 0), ("Y", name, 0)]));
    }
    let m = module("m", &[("a", IN, 1)], &nets, insts);
    let top = module(
        "t",
        &[("a", IN, 1)],
        &[],
        vec![sub("i", "m", &[("a", "a", &[0])])],
    );
    let nl = netlist("t", vec![top, m]);
    // Each probe is also charged to the work budget (its name's bytes), so on these short names
    // the work bound trips before the probe count does; either bound refusing is the point.
    assert!(matches!(
        defect(&nl),
        SourceDefect::TooBig("name clashes" | "elaboration steps")
    ));
}

#[test]
fn repeated_declarations_are_source_defects() {
    // One name as an input and as an output.
    let nl = one(module("t", &[("a", IN, 1), ("a", OUT, 1)], &[], vec![]));
    assert_eq!(
        defect(&nl),
        SourceDefect::DuplicateDeclaration {
            module: "t".into(),
            name: "a".into()
        }
    );
    // A net that repeats a port.
    let nl = one(module("t", &[("a", IN, 1)], &[("a", 1)], vec![]));
    assert!(matches!(
        defect(&nl),
        SourceDefect::DuplicateDeclaration { .. }
    ));
    // Two nets of one name, in a module below the top.
    let child = module("c", &[("p", IN, 1)], &[("n", 1), ("n", 2)], vec![]);
    let top = module(
        "t",
        &[("a", IN, 1)],
        &[],
        vec![sub("u", "c", &[("p", "a", &[0])])],
    );
    let nl = netlist("t", vec![top, child]);
    let d = defect(&nl);
    assert!(matches!(d, SourceDefect::DuplicateDeclaration { .. }));
    assert!(d.to_string().contains("more than once"));
}

#[test]
fn a_connection_to_an_undeclared_net_of_a_module_instance_is_refused() {
    let child = module("c", &[("p", IN, 1)], &[], vec![]);
    let top = module(
        "t",
        &[("a", IN, 1)],
        &[],
        vec![sub("u", "c", &[("p", "nope", &[0])])],
    );
    let nl = netlist("t", vec![top, child]);
    assert!(matches!(defect(&nl), SourceDefect::BadConnection { .. }));
}

#[test]
fn zero_width_declarations_are_source_defects() {
    // `Port::new` and `Net::new` assert on width 0, so build the records directly.
    let mut m = module("t", &[("a", IN, 1)], &[], vec![]);
    m.ports.push(gate_netlist_format::Port {
        name: "z".into(),
        direction: OUT,
        width: 0,
    });
    let nl = one(m);
    let d = defect(&nl);
    assert!(matches!(d, SourceDefect::ZeroWidth { .. }));
    assert!(d.to_string().contains("width 0"));
    // A zero-width net below the top costs a name per instance; it is refused all the same.
    let mut child = module("c", &[("p", IN, 1)], &[], vec![]);
    child.nets.push(gate_netlist_format::Net {
        name: "n".into(),
        width: 0,
    });
    let top = module(
        "t",
        &[("a", IN, 1)],
        &[],
        vec![sub("u", "c", &[("p", "a", &[0])])],
    );
    assert!(matches!(
        defect(&netlist("t", vec![top, child])),
        SourceDefect::ZeroWidth { .. }
    ));
}

#[test]
fn elaboration_work_is_bounded_not_only_instance_count() {
    // One module with a very wide port, instantiated a few thousand times, each connecting every
    // bit: well under the instance bound, far over the work bound.
    let w = 4_000u32;
    let child = module("c", &[("p", IN, w)], &[], vec![]);
    let bits: Vec<u32> = (0..w).collect();
    let insts = (0..2_100)
        .map(|i| {
            let mut i = gate_netlist_format::Instance::new(format!("u{i}"), "c");
            i = i.connect(
                "p",
                gate_netlist_format::NetSlice {
                    net: "a".into(),
                    bits: bits.clone(),
                },
            );
            i
        })
        .collect();
    let top = module("t", &[("a", IN, w)], &[], insts);
    let d = defect(&netlist("t", vec![top, child]));
    assert_eq!(d, SourceDefect::TooBig("elaboration steps"));
}

#[test]
fn instance_names_outside_the_grammar_or_too_long_are_refused() {
    for bad in [
        "bad name",
        "1x",
        "",
        &"n".repeat(elab_limits::MAX_NAME_LEN + 1),
    ] {
        let nl = one(module(
            "t",
            &[("a", IN, 1), ("o", OUT, 1)],
            &[],
            vec![inst(bad, "NOT", &[("A", "a", 0), ("Y", "o", 0)])],
        ));
        assert!(
            matches!(
                defect(&nl),
                SourceDefect::BadName {
                    what: "instance",
                    ..
                }
            ),
            "{bad:?}"
        );
    }
    // A module instance is checked too, and so is one deep in the hierarchy.
    let child = module(
        "c",
        &[("p", IN, 1)],
        &[],
        vec![inst("a b", "NOT", &[("A", "p", 0)])],
    );
    let top = module(
        "t",
        &[("a", IN, 1)],
        &[],
        vec![sub("u", "c", &[("p", "a", &[0])])],
    );
    assert!(matches!(
        defect(&netlist("t", vec![top, child])),
        SourceDefect::BadName {
            what: "instance",
            ..
        }
    ));
}

#[test]
fn a_flat_file_that_matches_the_source_but_is_not_valid_hnlf_is_refused() {
    // The source reads its clock as data (`o = NOT clk`).  The converter refuses it, but a flat
    // file built by hand matches it exactly; only `validate` (HNLF 5.1 step 8) says no.
    let nl = one(module(
        "t",
        &[("clk", IN, 1), ("d", IN, 1), ("o", OUT, 1)],
        &[("q", 1)],
        vec![
            inst(
                "f",
                "DFF",
                &[("D", "d", 0), ("CLK", "clk", 0), ("Q", "q", 0)],
            ),
            inst("n", "NOT", &[("A", "clk", 0), ("Y", "o", 0)]),
        ],
    ));
    assert!(hnl_flat::from_netlist(&nl).is_err());
    let flat = FlatNetlist {
        top: "t".into(),
        inputs: vec![
            InputPort {
                name: "clk".into(),
                width: 1,
            },
            InputPort {
                name: "d".into(),
                width: 1,
            },
        ],
        outputs: vec![OutputPort {
            name: "o".into(),
            bits: vec![5],
        }],
        flops: vec![Flop {
            kind: FlopKind::Dff,
            d: 3,
            clk: 2,
            r: None,
            s: None,
        }],
        cells: vec![Cell {
            kind: CellKind::Not,
            ins: vec![2],
        }],
        symbols: vec![Symbol {
            id: 4,
            name: "q".into(),
            bit: 0,
        }],
    };
    let r = check(&nl, &flat).unwrap_err();
    assert!(matches!(r, Refusal::Invalid(_)), "{r:?}");
    assert!(r.to_string().contains("ClockUsedAsData"), "{r}");
}

#[test]
fn a_flat_fan_of_empty_module_instances_stops_at_the_instance_bound() {
    // No bits, no names to speak of: only the count can stop this.
    let empty = module("e", &[], &[], vec![]);
    let insts = (0..=elab_limits::MAX_INSTANCES)
        .map(|i| sub(&format!("u{i}"), "e", &[]))
        .collect();
    let top = module("t", &[("a", IN, 1)], &[], insts);
    assert_eq!(
        defect(&netlist("t", vec![top, empty])),
        SourceDefect::TooBig("instances")
    );
}
