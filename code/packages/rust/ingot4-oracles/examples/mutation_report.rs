//! The single-cell mutation sweep of the Ingot-4 netlist, as a report.
//!
//! ```text
//! cargo run --release -p ingot4-oracles --example mutation_report -- [WIDTH] [PROGRAM ...]
//! ```
//!
//! For each golden program it runs `cpu_lockstep::mutation_sweep` (healthy
//! baseline first, then every mutant, each checked for `active_mutation`) with
//! `intel4004-simulator` as the reference, prints the per-program kill rate, and
//! then the *union* over the programs: a mutant is killed if any program catches
//! it.  Survivors of the union are listed, with whether the cell is structurally
//! dead (its output reaches no flip-flop and no output port).
//!
//! A program id is a golden name (`G1` ... `U1`) or `randN` for the seeded random
//! program `N` of `ingot4_oracles::stimulus` (the corpus alone leaves registers and
//! conditions unexercised; the random programs show which survivors are corpus gaps).
//!
//! It is a reporting tool, not a test: the same sweep runs, bounded, in
//! `tests/mutation.rs`.

use cpu_lockstep::adapters::SimulatorOracle;
use cpu_lockstep::{mutation_sweep, run_lockstep, GateMutable, Oracle, Verdict};
use gate_netlist_format::{Direction, Netlist};
use ingot4_oracles::stimulus::random_program_in_page;
use ingot4_oracles::NetlistOracle;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

const ALL: [&str; 9] = ["G1", "G2", "G3", "G4", "G5", "G5e", "G6", "G7", "U1"];

/// The code page for seed `seed`: page 0 at W = 8, any of 16 at W = 12.
fn page(seed: u64, width: usize) -> usize {
    if width >= 12 {
        (seed % 16) as usize
    } else {
        0
    }
}

/// A golden program by id, or `randN`: the seeded random program `N` (60 instructions).
fn image(name: &str, width: usize) -> Vec<u8> {
    if let Some(seed) = name.strip_prefix("rand") {
        let seed: u64 = seed.parse().expect("seed");
        return random_program_in_page(seed, 60, page(seed, width));
    }
    let path = format!(
        "{}/../../../specs/data/ingot4/golden/{name}.expect.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).expect("golden expect.json");
    let at = text.find("\"image\": \"").expect("image field") + 10;
    let hex = &text[at..];
    let hex = &hex[..hex.find('"').expect("closing quote")];
    (0..hex.len() / 2)
        .map(|k| u8::from_str_radix(&hex[2 * k..2 * k + 2], 16).expect("hex"))
        .collect()
}

/// Instances whose output reaches no flip-flop input and no output port.
fn dead_cells(flat: &Netlist) -> HashSet<usize> {
    let m = &flat.modules[&flat.top];
    let outputs = |pin: &str| matches!(pin, "Y" | "Q");
    // net bit -> instances reading it
    let mut readers: HashMap<(String, u32), Vec<usize>> = HashMap::new();
    for (i, inst) in m.instances.iter().enumerate() {
        for (pin, sl) in &inst.connections {
            if !outputs(pin) {
                for &b in &sl.bits {
                    readers.entry((sl.net.clone(), b)).or_default().push(i);
                }
            }
        }
    }
    let ports: HashSet<&str> = m
        .ports
        .iter()
        .filter(|p| p.direction == Direction::Output)
        .map(|p| p.name.as_str())
        .collect();
    // Live = reaches an output port, or is a flop (state is observed), or feeds a live cell.
    let mut live: HashSet<usize> = HashSet::new();
    let mut changed = true;
    while changed {
        changed = false;
        for (i, inst) in m.instances.iter().enumerate() {
            if live.contains(&i) {
                continue;
            }
            let is_flop = inst.cell_type.starts_with("DFF");
            let drives = inst
                .connections
                .iter()
                .filter(|(pin, _)| outputs(pin))
                .flat_map(|(_, sl)| sl.bits.iter().map(move |&b| (sl.net.clone(), b)))
                .any(|key| {
                    ports.contains(key.0.as_str())
                        || readers
                            .get(&key)
                            .is_some_and(|rs| rs.iter().any(|r| live.contains(r)))
                });
            if is_flop || drives {
                live.insert(i);
                changed = true;
            }
        }
    }
    (0..m.instances.len())
        .filter(|i| !live.contains(i))
        .collect()
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // `--extra N`: after the sweeps, run N more random programs (seeds 1000..) against the survivors only.
    let extra: u64 = match args.iter().position(|a| a == "--extra") {
        Some(at) => {
            let n = args
                .get(at + 1)
                .and_then(|n| n.parse().ok())
                .expect("--extra N");
            args.drain(at..at + 2);
            n
        }
        None => 0,
    };
    let width: usize = args.first().map_or(8, |w| w.parse().expect("width"));
    let programs: Vec<&str> = if args.len() > 1 {
        args[1..].iter().map(String::as_str).collect()
    } else {
        ALL.to_vec()
    };
    let mut net = NetlistOracle::new(width).expect("netlist oracle");
    let total = net.mutation_count();
    let dead = dead_cells(net.netlist());
    println!(
        "W={width}: {total} single-cell mutants, {} structurally dead cells",
        dead.len()
    );
    let mut killed_by: Vec<Vec<&str>> = vec![Vec::new(); total];
    let mut corpus_union = vec![false; total];
    for name in &programs {
        let start = Instant::now();
        let mut sim = SimulatorOracle::new();
        let outcomes = mutation_sweep(
            &mut sim as &mut dyn Oracle,
            &mut net,
            &image(name, width),
            400,
        )
        .expect("sweep");
        let kills = outcomes.iter().filter(|o| o.killed()).count();
        println!(
            "  {name:<4} killed {kills:>4} of {total} ({:.1}%) in {:.1?}",
            100.0 * kills as f64 / total as f64,
            start.elapsed()
        );
        for o in outcomes.iter().filter(|o| o.killed()) {
            killed_by[o.index].push(name);
            corpus_union[o.index] |= ALL.contains(name);
        }
    }
    println!(
        "golden programs alone: killed {} of {total}",
        corpus_union.iter().filter(|k| **k).count()
    );
    // Survivors of the sweeps meet `extra` more random programs, each mutant built once.
    let mut extra_kills: Vec<Option<u64>> = vec![None; total];
    if extra > 0 {
        let rom: Vec<Vec<u8>> = (0..extra)
            .map(|k| random_program_in_page(1000 + k, 60, page(1000 + k, width)))
            .collect();
        let mut sim = SimulatorOracle::new();
        let start = Instant::now();
        for i in (0..total).filter(|&i| killed_by[i].is_empty()) {
            net.set_mutation(Some(i)).expect("mutant");
            for (k, image) in rom.iter().enumerate() {
                net.reset();
                assert_eq!(net.active_mutation(), Some(i));
                let verdict =
                    run_lockstep(&mut [&mut sim as &mut dyn Oracle, &mut net], image, 400)
                        .expect("run");
                if matches!(verdict, Verdict::Diverged(_)) {
                    extra_kills[i] = Some(1000 + k as u64);
                    break;
                }
            }
        }
        net.set_mutation(None).expect("restore");
        let n = extra_kills.iter().flatten().count();
        println!(
            "{extra} extra random programs killed {n} more survivors in {:.1?}",
            start.elapsed()
        );
    }
    for (k, e) in killed_by.iter_mut().zip(&extra_kills) {
        if e.is_some() {
            k.push("extra");
        }
    }
    let union = killed_by.iter().filter(|k| !k.is_empty()).count();
    println!(
        "union of {} program(s): killed {union} of {total} ({:.1}%), {} survive",
        programs.len(),
        100.0 * union as f64 / total as f64,
        total - union
    );
    for (i, k) in killed_by.iter().enumerate() {
        if k.is_empty() {
            let cell = net.mutation(i).map_or(usize::MAX, |m| m.cell);
            let note = if dead.contains(&cell) {
                "  [dead cell]"
            } else {
                ""
            };
            println!(
                "SURVIVOR {}{note}",
                net.mutation_label(i).unwrap_or_default()
            );
        } else if !corpus_union[i] {
            println!(
                "GAP      {} (killed only by {})",
                net.mutation_label(i).unwrap_or_default(),
                k.join(" ")
            );
        }
    }
}
