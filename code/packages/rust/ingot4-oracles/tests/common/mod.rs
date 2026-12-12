//! Shared helpers for the integration tests: the golden images and the three-way run.
#![allow(dead_code)]

use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use cpu_lockstep::{run_lockstep, LockstepError, Oracle, Verdict};
use ingot4_oracles::NetlistOracle;

/// Program ids of the golden corpus (PF46 section 10.3).
pub const CORPUS: [&str; 9] = ["G1", "G2", "G3", "G4", "G5", "G5e", "G6", "G7", "U1"];

/// The committed image of a golden program, read from its `.expect.json`.
pub fn golden(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../../specs/data/ingot4/golden/{name}.expect.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let at = text.find("\"image\": \"").expect("image field") + 10;
    let hex = &text[at..];
    let hex = &hex[..hex.find('"').expect("closing quote")];
    (0..hex.len() / 2)
        .map(|k| u8::from_str_radix(&hex[2 * k..2 * k + 2], 16).expect("hex digit"))
        .collect()
}

/// Run simulator, gate-level model and the netlist (width `w`) in lock step.
pub fn three_way(w: usize, rom: &[u8], bound: u64) -> Result<Verdict, LockstepError> {
    let mut sim = SimulatorOracle::new();
    let mut gate = GateLevelOracle::new();
    let mut net = NetlistOracle::new(w).expect("netlist oracle");
    run_lockstep(
        &mut [&mut sim as &mut dyn Oracle, &mut gate, &mut net],
        rom,
        bound,
    )
}
