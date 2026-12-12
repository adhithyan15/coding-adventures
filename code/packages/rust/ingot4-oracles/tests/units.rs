//! Unit tests of the table, the fault plan and the stimulus generator.

use gate_netlist_format::{Instance, Net, NetSlice, Netlist};
use ingot4_oracles::mutants::{apply, plan, Fault, Mutation};
use ingot4_oracles::opcodes::decode;
use ingot4_oracles::stimulus::{random_program, random_program_in_page, MAX_BODY};

/// The subset, restated from PF46 section 4.2 as a predicate (not from `decode`).
fn in_subset(b: u8) -> bool {
    match b >> 4 {
        0x0 => b <= 0x01,
        0x1 | 0x4 | 0x5 | 0x8..=0xD => true,
        0x2 => b & 1 == 0,
        0xF => matches!(b & 0xF, 0..=7 | 9),
        _ => false,
    }
}

#[test]
fn the_table_matches_the_subset_for_all_256_bytes() {
    let mut names = std::collections::BTreeSet::new();
    for b in 0..=255u8 {
        let d = decode(b);
        assert_eq!(d.is_some(), in_subset(b), "byte {b:#04x}");
        if let Some(d) = d {
            names.insert(d.mnemonic);
            let two = matches!(b >> 4, 0x1 | 0x4 | 0x5) || (b >> 4 == 2);
            assert_eq!(d.len, if two { 2 } else { 1 }, "{b:#04x}");
        }
    }
    assert_eq!(names.len(), 21, "21 distinct opcodes: {names:?}");
}

fn tiny() -> Netlist {
    let mut nl = Netlist::new("t");
    let mut m = gate_netlist_format::Module::new("t");
    for n in ["a", "b", "s", "y1", "y2", "y3", "q", "c", "k"] {
        m.nets.push(Net::new(n, 1));
    }
    let bit = |n: &str| NetSlice::single(n, 0);
    m.instances.push(
        Instance::new("g_and", "AND2")
            .connect("A", bit("a"))
            .connect("B", bit("b"))
            .connect("Y", bit("y1")),
    );
    m.instances.push(
        Instance::new("g_mux", "MUX2")
            .connect("A", bit("a"))
            .connect("B", bit("b"))
            .connect("S", bit("s"))
            .connect("Y", bit("y2")),
    );
    m.instances.push(
        Instance::new("g_ff", "DFF_R")
            .connect("D", bit("a"))
            .connect("CLK", bit("c"))
            .connect("R", bit("s"))
            .connect("Q", bit("q")),
    );
    m.instances
        .push(Instance::new("g_k", "CONST_1").connect("Y", bit("k")));
    m.instances.push(
        Instance::new("g_xor", "XOR3")
            .connect("A", bit("a"))
            .connect("B", bit("b"))
            .connect("C", bit("s"))
            .connect("Y", bit("y3")),
    );
    nl.modules.insert("t".into(), m);
    nl
}

#[test]
fn the_plan_lists_every_fault_kind_in_instance_order() {
    let p = plan(&tiny());
    let labels: Vec<String> = p.iter().map(Mutation::label).collect();
    assert_eq!(
        labels,
        [
            "g_and: AND2 -> OR2",
            "g_and: AND2 -> NAND2",
            "g_and: AND2 output stuck-at-0",
            "g_and: AND2 output stuck-at-1",
            "g_mux: MUX2 output stuck-at-0",
            "g_mux: MUX2 output stuck-at-1",
            "g_mux: MUX2 data inputs swapped",
            "g_ff: DFF_R reset dropped",
            "g_k: CONST_1 -> CONST_0",
            "g_xor: XOR3 output stuck-at-0",
            "g_xor: XOR3 output stuck-at-1",
        ]
    );
    assert!(p.windows(2).all(|w| w[0].cell <= w[1].cell));
}

#[test]
fn a_netlist_without_its_top_module_has_an_empty_plan() {
    assert!(plan(&Netlist::new("missing")).is_empty());
}

#[test]
fn each_fault_edits_exactly_its_cell() {
    let nl = tiny();
    let insts = &nl.modules["t"].instances;
    let mut and = insts[0].clone();
    assert!(apply(&mut and, Fault::Dual("OR2")));
    assert_eq!(and.cell_type, "OR2");
    assert_eq!(and.connections.len(), 3);
    let mut and = insts[0].clone();
    assert!(apply(&mut and, Fault::Stuck(true)));
    assert_eq!(and.cell_type, "CONST_1");
    assert_eq!(and.connections.keys().collect::<Vec<_>>(), ["Y"]);
    let mut mux = insts[1].clone();
    assert!(apply(&mut mux, Fault::SwapInputs));
    assert_eq!(mux.connections["A"].net, "b");
    assert_eq!(mux.connections["B"].net, "a");
    let mut ff = insts[2].clone();
    assert!(apply(&mut ff, Fault::DropReset));
    assert_eq!(
        (ff.cell_type.as_str(), ff.connections.contains_key("R")),
        ("DFF", false)
    );
    // Edits that do not apply to the cell say so.
    let mut k = insts[3].clone();
    assert!(!apply(&mut k, Fault::SwapInputs));
    let mut and = insts[0].clone();
    assert!(!apply(&mut and, Fault::DropReset));
}

#[test]
fn stimulus_is_deterministic_bounded_and_in_the_subset() {
    for seed in 0..200u64 {
        let a = random_program(seed, 40);
        assert_eq!(a, random_program(seed, 40));
        assert!(a.len() <= 256 && a.contains(&0x01));
        // Walk the instructions from the entry: every first byte is in the subset.
        let mut pc = 0;
        let mut seen = 0;
        while pc < a.len() && seen < 1_000 {
            let Some(d) = decode(a[pc]) else {
                panic!(
                    "seed {seed}: byte {:#04x} at {pc} is not in the subset",
                    a[pc]
                );
            };
            pc += usize::from(d.len);
            seen += 1;
            if a[pc - usize::from(d.len)] == 0x01 && pc > 2 {
                // after the body's HLT come the subs; keep walking
            }
        }
    }
    assert_ne!(random_program(1, 30), random_program(2, 30));
    // The body size is clamped.
    assert_eq!(random_program(5, 0), random_program(5, 1));
    assert_eq!(random_program(5, 10_000), random_program(5, MAX_BODY));
    // A higher page puts the code there, reached by a JUN at address 0.
    let r = random_program_in_page(9, 30, 5);
    assert_eq!(r[0], 0x45);
    assert_eq!(
        random_program_in_page(9, 30, 21),
        random_program_in_page(9, 30, 5)
    );
}
