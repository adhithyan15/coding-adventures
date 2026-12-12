//! End-to-end: JSON text -> `from_json` -> `validate` -> `flatten` -> `validate`
//! -> `to_json` -> `from_json`, on a realistic three-level design, plus a
//! functional check that the flat netlist still computes what the hierarchy
//! meant (a tiny evaluator interprets the flat primitives).

use std::collections::HashMap;

use gate_netlist_format::{Netlist, NetlistError};

/// `full_adder` -> `adder{n}` -> `alu` (three levels), generated as JSON text
/// the way an external tool would hand it to us.
fn adder_json(n: usize) -> String {
    let conn = |net: &str, bit: usize| format!(r#"{{"net":"{net}","bits":[{bit}]}}"#);
    let gate = |name: &str, ty: &str, pins: &[(&str, String)]| {
        let c: Vec<String> = pins.iter().map(|(p, s)| format!(r#""{p}":{s}"#)).collect();
        format!(
            r#"{{"name":"{name}","type":"{ty}","connections":{{{}}}}}"#,
            c.join(",")
        )
    };
    let fa = [
        gate(
            "x1",
            "XOR2",
            &[
                ("A", conn("a", 0)),
                ("B", conn("b", 0)),
                ("Y", conn("axb", 0)),
            ],
        ),
        gate(
            "x2",
            "XOR2",
            &[
                ("A", conn("axb", 0)),
                ("B", conn("cin", 0)),
                ("Y", conn("sum", 0)),
            ],
        ),
        gate(
            "a1",
            "AND2",
            &[
                ("A", conn("a", 0)),
                ("B", conn("b", 0)),
                ("Y", conn("ab", 0)),
            ],
        ),
        gate(
            "a2",
            "AND2",
            &[
                ("A", conn("axb", 0)),
                ("B", conn("cin", 0)),
                ("Y", conn("axbc", 0)),
            ],
        ),
        gate(
            "o1",
            "OR2",
            &[
                ("A", conn("ab", 0)),
                ("B", conn("axbc", 0)),
                ("Y", conn("cout", 0)),
            ],
        ),
    ]
    .join(",");
    let port = |name: &str, dir: &str, w: usize| {
        format!(r#"{{"name":"{name}","dir":"{dir}","width":{w}}}"#)
    };
    let full_adder = format!(
        r#""full_adder":{{"ports":[{},{},{},{},{}],"nets":[{{"name":"axb","width":1}},{{"name":"ab","width":1}},{{"name":"axbc","width":1}}],"instances":[{fa}]}}"#,
        port("a", "input", 1),
        port("b", "input", 1),
        port("cin", "input", 1),
        port("sum", "output", 1),
        port("cout", "output", 1)
    );

    // adder{n}: ripple carry
    let mut insts = vec![gate("k0", "CONST_0", &[("Y", conn("c", 0))])];
    for i in 0..n {
        insts.push(gate(
            &format!("u_fa{i}"),
            "full_adder",
            &[
                ("a", conn("a", i)),
                ("b", conn("b", i)),
                ("cin", conn("c", i)),
                ("sum", conn("sum", i)),
                ("cout", conn("c", i + 1)),
            ],
        ));
    }
    let adder = format!(
        r#""adder{n}":{{"ports":[{},{},{}],"nets":[{{"name":"c","width":{}}}],"instances":[{}]}}"#,
        port("a", "input", n),
        port("b", "input", n),
        port("sum", "output", n),
        n + 1,
        insts.join(",")
    );

    // alu: two adders in a row (x + y + z), so the same module is instantiated twice
    let bus = |net: &str| {
        format!(
            r#"{{"net":"{net}","bits":[{}]}}"#,
            (0..n).map(|i| i.to_string()).collect::<Vec<_>>().join(",")
        )
    };
    let alu = format!(
        r#""alu":{{"ports":[{},{},{},{}],"nets":[{{"name":"t","width":{n}}}],"instances":[{},{}]}}"#,
        port("x", "input", n),
        port("y", "input", n),
        port("z", "input", n),
        port("r", "output", n),
        gate(
            "add1",
            &format!("adder{n}"),
            &[("a", bus("x")), ("b", bus("y")), ("sum", bus("t"))]
        ),
        gate(
            "add2",
            &format!("adder{n}"),
            &[("a", bus("t")), ("b", bus("z")), ("sum", bus("r"))]
        ),
    );
    format!(
        r#"{{"format":"HNL","version":"0.1.0","level":"generic","top":"alu","modules":{{{full_adder},{adder},{alu}}}}}"#
    )
}

/// Evaluate a flat netlist of XOR2/AND2/OR2/CONST_0 gates for given inputs.
fn eval(flat: &Netlist, inputs: &[(&str, u64)]) -> HashMap<(String, u32), bool> {
    let top = &flat.modules[&flat.top];
    let mut v: HashMap<(String, u32), bool> = HashMap::new();
    for (name, val) in inputs {
        let w = top.port(name).unwrap().width;
        for b in 0..w {
            v.insert(((*name).to_string(), b), (val >> b) & 1 == 1);
        }
    }
    // Gates may be in any order: iterate to a fixed point.
    loop {
        let mut changed = false;
        for inst in &top.instances {
            let get = |pin: &str, v: &HashMap<(String, u32), bool>| {
                let s = &inst.connections[pin];
                v.get(&(s.net.clone(), s.bits[0])).copied()
            };
            let out = match inst.cell_type.as_str() {
                "CONST_0" => Some(false),
                ty => match (get("A", &v), get("B", &v)) {
                    (Some(a), Some(b)) => Some(match ty {
                        "XOR2" => a ^ b,
                        "AND2" => a & b,
                        "OR2" => a | b,
                        other => panic!("unexpected cell {other}"),
                    }),
                    _ => None,
                },
            };
            if let Some(o) = out {
                let y = &inst.connections["Y"];
                if v.insert((y.net.clone(), y.bits[0]), o).is_none() {
                    changed = true;
                }
            }
        }
        if !changed {
            return v;
        }
    }
}

#[test]
fn json_to_flat_to_json_pipeline() {
    let n = 4;
    let nl = Netlist::from_json(&adder_json(n)).expect("parse");
    let r = nl.validate();
    assert!(r.ok(), "{:?}", r.errors);
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);

    let flat = nl.flatten().expect("flatten");
    assert_eq!(flat.modules.len(), 1);
    let top = &flat.modules["alu"];
    // 2 adders x (1 const + 4 full adders x 5 gates)
    assert_eq!(top.instances.len(), 2 * (1 + n * 5));
    // hierarchical names, depth 3
    for name in ["add1_u_fa0_x1", "add2_u_fa3_o1", "add1_k0"] {
        assert!(
            top.instances.iter().any(|i| i.name == name),
            "missing {name}"
        );
    }
    assert!(top.nets.iter().any(|n| n.name == "add2_u_fa1_axb"));
    let fr = flat.validate();
    assert!(fr.ok(), "{:?}", fr.errors);
    assert!(fr.warnings.is_empty(), "{:?}", fr.warnings);

    // JSON out and back in, then flatten again: stable.
    let text = flat.to_json_pretty().unwrap();
    let back = Netlist::from_json(&text).unwrap();
    assert_eq!(back, flat);
    assert_eq!(back.flatten().unwrap(), flat);
    assert_eq!(back.stats().total_cells, top.instances.len());
}

#[test]
fn flat_netlist_computes_the_same_function() {
    let n = 4;
    let flat = Netlist::from_json(&adder_json(n))
        .unwrap()
        .flatten()
        .unwrap();
    for x in 0..16u64 {
        for y in (0..16u64).step_by(3) {
            for z in [0u64, 5, 15] {
                let v = eval(&flat, &[("x", x), ("y", y), ("z", z)]);
                let r: u64 = (0..n as u32)
                    .map(|b| u64::from(v[&("r".to_string(), b)]) << b)
                    .sum();
                assert_eq!(r, (x + y + z) & 0xF, "{x}+{y}+{z}");
            }
        }
    }
}

#[test]
fn larger_design_flattens_and_validates() {
    let nl = Netlist::from_json(&adder_json(32)).unwrap();
    assert!(nl.validate().ok());
    let flat = nl.flatten().unwrap();
    assert_eq!(flat.stats().total_cells, 2 * (1 + 32 * 5));
    assert!(flat.validate().ok());
}

#[test]
fn undriven_child_output_does_not_validate_as_driven_in_the_parent() {
    // Regression (found by the fuzzer): `half` leaves output bit y[1] undriven
    // (only the R13 warning in the child). The parent reads it; after flatten
    // it is a plain undriven net. validate() must flag that *before* flatten,
    // so "valid in => flat validates" holds.
    let json = r#"{"format":"HNL","version":"0.1.0","top":"top","modules":{
      "half":{"ports":[{"name":"a","dir":"input","width":1},{"name":"y","dir":"output","width":2}],
        "nets":[],"instances":[{"name":"b","type":"BUF","connections":{"A":{"net":"a","bits":[0]},"Y":{"net":"y","bits":[0]}}}]},
      "top":{"ports":[{"name":"i","dir":"input","width":1},{"name":"o","dir":"output","width":1}],
        "nets":[{"name":"w","width":2}],
        "instances":[
          {"name":"h","type":"half","connections":{"a":{"net":"i","bits":[0]},"y":{"net":"w","bits":[0,1]}}},
          {"name":"r","type":"BUF","connections":{"A":{"net":"w","bits":[1]},"Y":{"net":"o","bits":[0]}}}]}}}"#;
    let nl = Netlist::from_json(json).unwrap();
    let r = nl.validate();
    assert!(
        r.errors
            .iter()
            .any(|e| e.starts_with("R9") && e.contains("w[1]")),
        "{:?}",
        r.errors
    );
    assert!(r.warnings.iter().any(|w| w.starts_with("R13")));
    // and the flat view agrees
    let flat = nl.flatten().unwrap();
    assert!(flat.validate().errors.iter().any(|e| e.starts_with("R9")));
}

#[test]
fn errors_are_typed_and_displayable() {
    let e = Netlist::from_json("not json").unwrap_err();
    assert!(matches!(e, NetlistError::Json(_)) && !e.to_string().is_empty());
    let e = Netlist::from_json(r#"{"format":"X","top":"t","modules":{}}"#).unwrap_err();
    assert!(matches!(e, NetlistError::BadFormat(_)));
    let e = Netlist::from_json(r#"{"format":"HNL","version":"9.0.0","top":"t","modules":{}}"#)
        .unwrap_err();
    assert!(matches!(e, NetlistError::VersionMismatch { .. }));
}
