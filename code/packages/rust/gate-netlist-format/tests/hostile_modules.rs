//! Round 8: module-count limit. About 4 MB of `"1a2b":{}` entries describes
//! roughly 360 000 empty modules, which parsed into ~108 MB (a 27x blowup) and
//! then made `flatten`/`validate` build a per-module pin table before any
//! budget was charged. `MAX_MODULES` is enforced as entries arrive in the
//! reader and again in `check_limits`.
//!
//! Also an OBSERVED capacity test: a representative design of 50 000 four-pin
//! cells with ~30-byte names still flattens (the byte budget, not
//! `MAX_FLAT_CELLS`, binds first for pin-heavy designs; see the README).

use gate_netlist_format::{
    Direction, Instance, Module, Net, NetSlice, Netlist, NetlistError, Port, MAX_MODULES,
};

fn empty_modules_doc(n: usize) -> String {
    let mut mods = vec![r#""t":{"instances":[{"name":"c","type":"CONST_0"}]}"#.to_string()];
    for i in 0..n {
        mods.push(format!(r#""{i:x}":{{}}"#));
    }
    format!(
        r#"{{"format":"HNL","top":"t","modules":{{{}}}}}"#,
        mods.join(",")
    )
}

#[test]
fn the_module_cap_is_exact_at_parse_time() {
    // t + (MAX_MODULES - 1) empty modules = exactly MAX_MODULES
    let ok = Netlist::from_json(&empty_modules_doc(MAX_MODULES - 1)).unwrap();
    assert_eq!(ok.modules.len(), MAX_MODULES);
    assert!(ok.validate().ok());
    assert!(ok.flatten().is_ok());
    let e = Netlist::from_json(&empty_modules_doc(MAX_MODULES)).unwrap_err();
    assert!(matches!(e, NetlistError::Json(_)), "{e}");
    assert!(e.to_string().contains("modules"), "{e}");
}

#[test]
fn hundreds_of_thousands_of_empty_modules_are_refused_while_reading() {
    let text = empty_modules_doc(360_000);
    assert!(text.len() <= gate_netlist_format::MAX_JSON_BYTES);
    assert!(Netlist::from_json(&text).is_err());
}

#[test]
fn programmatic_netlists_over_the_cap_are_refused_everywhere() {
    let mut nl = Netlist::new("t");
    nl.modules.insert("t".into(), Module::new("t"));
    for i in 0..MAX_MODULES {
        nl.modules
            .insert(format!("m{i}"), Module::new(format!("m{i}")));
    }
    assert!(matches!(
        nl.flatten().unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
    let r = nl.validate();
    assert!(r.errors.iter().any(|e| e.contains("modules exceed")));
    assert!(r.errors.len() <= 2);
}

#[test]
fn observed_a_50k_cell_four_pin_design_with_30_byte_names_flattens() {
    // 50 blocks x 1 000 MUX2 cells (A, B, S, Y), flat names about 30 bytes.
    // OBSERVED capacity: about 90 000 MUX2 (95 000 hits the byte budget) and
    // about 75 000 DFF_RS; the largest planned chip is well under 10 000.
    let mut blk = Module::new("block");
    blk.ports.push(Port::new("clk_in", Direction::Input, 1));
    blk.ports.push(Port::new("data_in", Direction::Input, 1));
    for k in 0..1_000 {
        blk.nets.push(Net::new(format!("n_stage_{k:05}_y"), 1));
    }
    for k in 0..1_000 {
        let mut g = Instance::new(format!("mux_stage_{k:05}_q"), "MUX2");
        for pin in ["A", "B", "S"] {
            g = g.connect(pin, NetSlice::single("data_in", 0));
        }
        g = g.connect("Y", NetSlice::single(format!("n_stage_{k:05}_y"), 0));
        blk.instances.push(g);
    }
    let mut top = Module::new("t");
    top.ports.push(Port::new("clk", Direction::Input, 1));
    top.ports.push(Port::new("d", Direction::Input, 1));
    for b in 0..50 {
        top.instances.push(
            Instance::new(format!("blk_{b:02}"), "block")
                .connect("clk_in", NetSlice::single("clk", 0))
                .connect("data_in", NetSlice::single("d", 0)),
        );
    }
    let mut nl = Netlist::new("t");
    nl.modules.insert("block".into(), blk);
    nl.modules.insert("t".into(), top);
    let flat = nl.flatten().expect("50 000 four-pin cells must flatten");
    assert_eq!(flat.modules["t"].instances.len(), 50_000);
}
