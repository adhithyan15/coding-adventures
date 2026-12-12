//! G3 integration: JSON text -> `Netlist::from_json` -> `validate` ->
//! `HnlSimulator` -> run, on a small hierarchical sequential design, with
//! every cycle's outputs checked against an integer model.
//!
//! The design is a 4-bit synchronous counter with enable and asynchronous
//! reset, built from a one-bit toggle stage used four times:
//!
//! ```text
//!   tbit:  d = q XOR t        (toggle when t = 1)
//!          tout = t AND q     (carry to the next stage)
//!          q   <= DFF_R(d)    (async reset)
//!
//!   counter4:  en -> t0 -> t1 -> t2 -> t3      q[i] = stage i's q
//!                      c1    c2    c3
//! ```
//!
//! The counter counts clock edges while `en = 1`, holds when `en = 0`, and
//! `rst = 1` forces 0 immediately (no clock needed).

mod common;

use common::Rng;
use gate_netlist_format::Netlist;
use hardware_vm::hnl::{HnlSimulator, HnlSimulator64};

/// The whole design as a JSON document, the way an upstream tool would hand
/// it over.  Submodule connections use named pins; the top-level output bus
/// `q` is filled one bit per stage with single-bit slices.
fn counter_json() -> String {
    let stage = |i: usize, t: &str, tout: &str| {
        format!(
            r#"{{"name":"t{i}","type":"tbit","connections":{{
                 "clk":{{"net":"clk","bits":[0]}},
                 "rst":{{"net":"rst","bits":[0]}},
                 "t":{{"net":"{t}","bits":[0]}},
                 "q":{{"net":"q","bits":[{i}]}},
                 "tout":{{"net":"{tout}","bits":[0]}}}}}}"#
        )
    };
    format!(
        r#"{{
  "format": "HNL", "version": "0.1.0", "level": "generic", "top": "counter4",
  "modules": {{
    "tbit": {{
      "ports": [
        {{"name":"clk","dir":"input","width":1}},
        {{"name":"rst","dir":"input","width":1}},
        {{"name":"t","dir":"input","width":1}},
        {{"name":"q","dir":"output","width":1}},
        {{"name":"tout","dir":"output","width":1}}
      ],
      "nets": [{{"name":"d","width":1}}],
      "instances": [
        {{"name":"x","type":"XOR2","connections":{{
            "A":{{"net":"q","bits":[0]}},"B":{{"net":"t","bits":[0]}},"Y":{{"net":"d","bits":[0]}}}}}},
        {{"name":"a","type":"AND2","connections":{{
            "A":{{"net":"t","bits":[0]}},"B":{{"net":"q","bits":[0]}},"Y":{{"net":"tout","bits":[0]}}}}}},
        {{"name":"ff","type":"DFF_R","connections":{{
            "D":{{"net":"d","bits":[0]}},"CLK":{{"net":"clk","bits":[0]}},
            "R":{{"net":"rst","bits":[0]}},"Q":{{"net":"q","bits":[0]}}}}}}
      ]
    }},
    "counter4": {{
      "ports": [
        {{"name":"clk","dir":"input","width":1}},
        {{"name":"rst","dir":"input","width":1}},
        {{"name":"en","dir":"input","width":1}},
        {{"name":"q","dir":"output","width":4}}
      ],
      "nets": [{{"name":"c1","width":1}},{{"name":"c2","width":1}},
               {{"name":"c3","width":1}},{{"name":"c4","width":1}}],
      "instances": [{}, {}, {}, {}]
    }}
  }}
}}"#,
        stage(0, "en", "c1"),
        stage(1, "c1", "c2"),
        stage(2, "c2", "c3"),
        stage(3, "c3", "c4"),
    )
}

/// The integer model: what the 4-bit counter must read after each step.
#[derive(Clone, Copy)]
struct Model {
    q: u64,
}

impl Model {
    /// One full clock cycle with enable `en` and reset level `rst`.
    fn cycle(&mut self, en: bool, rst: bool) {
        if rst {
            self.q = 0; // asynchronous reset wins over the edge
        } else if en {
            self.q = (self.q + 1) % 16;
        }
    }
}

#[test]
fn json_to_validate_to_simulator_runs_a_hierarchical_counter() {
    // 1. JSON -> Netlist
    let nl = Netlist::from_json(&counter_json()).expect("document parses");
    assert_eq!(nl.modules.len(), 2);

    // 2. validate: hierarchy as written, and again after flattening
    let report = nl.validate();
    assert!(report.ok(), "hierarchical validate: {:?}", report.errors);
    let flat = nl.flatten().expect("flattens");
    assert_eq!(flat.modules.len(), 1, "only the top module remains");
    let flat_report = flat.validate();
    assert!(flat_report.ok(), "flat validate: {:?}", flat_report.errors);
    // 4 stages x (XOR2 + AND2 + DFF_R)
    assert_eq!(flat.modules["counter4"].instances.len(), 12);

    // 3. simulate
    let mut sim = HnlSimulator::new(&nl).expect("simulator builds");
    assert_eq!((sim.flop_count(), sim.cell_count()), (4, 12));
    assert_eq!(sim.flop_names(), vec!["t0_ff", "t1_ff", "t2_ff", "t3_ff"]);
    let mut model = Model { q: 0 };
    assert_eq!(sim.read("q").unwrap(), 0, "power-up");

    // 4. a scripted prefix, then a long pseudo-random session; compare
    //    after every single cycle.
    let mut script: Vec<(bool, bool)> = vec![(true, false); 18]; // wraps past 15
    script.extend([(false, false); 3]); // hold
    script.push((true, true)); // reset while enabled
    script.extend([(true, false); 5]);
    let mut rng = Rng(0xC0FF_EE04);
    for _ in 0..400 {
        script.push((rng.chance(3, 4), rng.chance(1, 12)));
    }
    sim.set_input("en", 0).unwrap();
    for (n, &(en, rst)) in script.iter().enumerate() {
        sim.set_input("en", u64::from(en)).unwrap();
        sim.set_input("rst", u64::from(rst)).unwrap();
        if rst {
            // asynchronous: visible before any clock edge
            assert_eq!(
                sim.read("q").unwrap(),
                0,
                "cycle {n}: reset acts without a clock"
            );
        }
        sim.tick("clk").unwrap();
        model.cycle(en, rst);
        assert_eq!(
            sim.read("q").unwrap(),
            model.q,
            "cycle {n} (en={en}, rst={rst})"
        );
        // the carry chain is observable as ordinary nets
        let carry = u64::from(en && !rst && model.q & 0b1 == 1);
        assert_eq!(sim.read("c1").unwrap(), carry, "cycle {n}: c1 = en & q0");
    }
}

#[test]
fn the_same_document_in_64_lanes_matches_64_independent_integer_models() {
    let nl = Netlist::from_json(&counter_json()).unwrap();
    assert!(nl.validate().ok());
    let mut wide = HnlSimulator64::new(&nl).unwrap();
    let mut models = [Model { q: 0 }; 64];
    let mut rng = Rng(0x0064_6464);
    for cycle in 0..200 {
        // each lane gets its own en / rst bit
        let en = rng.next();
        let rst = if cycle % 17 == 16 { rng.next() } else { 0 };
        wide.set_input_lanes("en", &[en]).unwrap();
        wide.set_input_lanes("rst", &[rst]).unwrap();
        wide.tick("clk").unwrap();
        for (k, m) in models.iter_mut().enumerate() {
            m.cycle((en >> k) & 1 == 1, (rst >> k) & 1 == 1);
            assert_eq!(
                wide.read_lane("q", k).unwrap(),
                m.q,
                "cycle {cycle} lane {k}"
            );
        }
    }
}

#[test]
fn round_tripping_the_document_does_not_change_the_simulation() {
    // JSON -> Netlist -> JSON -> Netlist behaves identically cycle by cycle.
    let a = Netlist::from_json(&counter_json()).unwrap();
    let b = Netlist::from_json(&a.to_json().unwrap()).unwrap();
    assert_eq!(
        a.to_json().unwrap(),
        b.to_json().unwrap(),
        "canonical form is stable"
    );
    let (mut sa, mut sb) = (
        HnlSimulator::new(&a).unwrap(),
        HnlSimulator::new(&b).unwrap(),
    );
    sa.set_input("en", 1).unwrap();
    sb.set_input("en", 1).unwrap();
    for _ in 0..40 {
        sa.tick("clk").unwrap();
        sb.tick("clk").unwrap();
        assert_eq!(sa.read("q").unwrap(), sb.read("q").unwrap());
    }
}

#[test]
fn state_can_be_saved_and_restored_mid_run() {
    // load_state_named uses the flattened hierarchical flop names.
    let nl = Netlist::from_json(&counter_json()).unwrap();
    let mut sim = HnlSimulator::new(&nl).unwrap();
    sim.set_input("en", 1).unwrap();
    for _ in 0..6 {
        sim.tick("clk").unwrap();
    }
    assert_eq!(sim.read("q").unwrap(), 6);
    let saved = sim.state();
    for _ in 0..5 {
        sim.tick("clk").unwrap();
    }
    sim.load_state(&saved).unwrap();
    assert_eq!(sim.read("q").unwrap(), 6);
    sim.load_state_named(&[
        ("t3_ff", true),
        ("t0_ff", false),
        ("t1_ff", false),
        ("t2_ff", true),
    ])
    .unwrap();
    assert_eq!(sim.read("q").unwrap(), 0b1100);
    sim.tick("clk").unwrap();
    assert_eq!(sim.read("q").unwrap(), 13);
}
