//! # The physical-boundary receipt: `receipts/boundary.txt` (A5, #22228)
//!
//! The proofs of `blocks.txt` and `cpu.txt` reason about a cut model of each netlist: one
//! clock, ideal flip-flops, asynchronous controls that depend only on the reset input. Until
//! this receipt those two structural facts (`gate.single-clock-domain` and
//! `gate.reset.async-controls-state-independent`) were *declared*. `hw_proof::boundary` checks
//! them on the netlist value, and this module runs that check on **every netlist the two
//! receipts cite** and writes what it saw:
//!
//! ```text
//!   Blocks::build()  (11 netlists)  --+
//!                                     +--> hw_proof::check_boundary(net, "clk", "rst")
//!   Cpus::build()    (4 netlists)   --+          |
//!                                                v
//!                                    receipts/boundary.txt   (gen-boundary writes,
//!                                                             check-boundary regenerates)
//!   receipts/blocks.txt + receipts/cpu.txt --> the set of cited `hnlf-sha256:` ids
//!                                              (must equal the set checked here)
//! ```
//!
//! ## Why the cited set is compared, not just listed
//!
//! A boundary receipt for fifteen netlists says nothing about a sixteenth. So
//! `check-boundary` reads the two proof receipts, collects every `netlist hnlf-sha256:<hex>`
//! they cite, and requires that set to equal the set of netlists checked here, in both
//! directions: a proof about a netlist with no boundary row, and a boundary row about a netlist
//! no proof cites, are both refused. The netlist is named by the digest of its HNLF bytes, the
//! same digest the proof rows carry, so the row is bound to the very netlist the proof is about.
//!
//! ## The rows
//!
//! ```text
//!   claim gate/ingot4/boundary/<label>/single-clock-domain netlist <id> module <top>
//!         assumption gate.single-clock-domain method structural rung checked
//!         flops <n> async-pins - vacuous <yes|no>
//!   claim gate/ingot4/boundary/<label>/async-controls-state-independent ... async-pins <p> ...
//! ```
//!
//! `vacuous yes` means the netlist has no flop (the combinational blocks, and the CPU netlists
//! with their state cut to inputs for the `dbg` claim): the check passed because there was
//! nothing to be wrong about, and the row says so instead of looking like a result. The rung is
//! `checked`: a deterministic decision over the whole netlist. It is a rung about the
//! **netlist**; the physical clock tree, the board's reset timing and the synchronisation of
//! the reset input stay declared (`gate.reset.single-clock`).

use crate::{blocks::Blocks, cpu::Cpus};
use hnl_flat::{identity, write, FlatNetlist};
use hw_proof::check_boundary;
use std::collections::BTreeSet;
use std::fmt::Write as _;

/// The receipt, relative to the program directory.
pub const DEFAULT_RECEIPT: &str = "receipts/boundary.txt";
/// The clock input every Ingot-4 netlist with a flop has.
pub const CLOCK: &str = "clk";
/// The reset input every Ingot-4 netlist with a flop has.
pub const RESET: &str = "rst";
/// The chip name (the proof receipts' chip).
pub const CHIP: &str = crate::CHIP;

/// A netlist under check: the label that names its rows, and the value.
pub type Labelled<'a> = (&'static str, &'a FlatNetlist);

/// Every netlist the proof receipts cite, in receipt order: the eleven blocks, then the two
/// CPUs and the two state-cut copies of them (`dbg`).
pub fn netlists<'a>(blocks: &'a Blocks, cpus: &'a Cpus) -> Vec<Labelled<'a>> {
    vec![
        ("alu", &blocks.alu),
        ("decoder", &blocks.decoder),
        ("jcn", &blocks.jcn),
        ("pc-w8", &blocks.pc8),
        ("pc-w12", &blocks.pc12),
        ("acc", &blocks.acc),
        ("stack-w8", &blocks.stack8),
        ("stack-w12", &blocks.stack12),
        ("stack-w3", &blocks.stack3),
        ("regs-16x4", &blocks.regs),
        ("regs-4x1", &blocks.regs4x1),
        ("cpu-w8", &cpus.w8),
        ("cpu-w12", &cpus.w12),
        ("cpu-w8-dbg", &cpus.dbg8),
        ("cpu-w12-dbg", &cpus.dbg12),
    ]
}

/// The netlist ids (`hnlf-sha256:<hex>`) that proof receipts cite: the word after `netlist` on
/// every `claim` line. A receipt that is not text with `claim` lines contributes nothing, and
/// the caller's equality check then fails, which is the right outcome.
pub fn cited_netlists(receipts: &[&str]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for text in receipts {
        for line in text.lines().filter(|l| l.starts_with("claim ")) {
            let mut words = line.split(' ');
            while let Some(w) = words.next() {
                if w == "netlist" {
                    if let Some(id) = words.next() {
                        out.insert(id.to_string());
                    }
                    break;
                }
            }
        }
    }
    out
}

/// Check every netlist and render the receipt. A refusal names the netlist and the rule.
pub fn generate(nets: &[Labelled<'_>]) -> Result<String, String> {
    let mut out = String::new();
    let mut put = |s: String| {
        out.push_str(&s);
        out.push('\n');
    };
    put("hw-boundary 1".to_string());
    put(format!("chip {CHIP}"));
    put(format!("ports clock {CLOCK} reset {RESET}"));
    for (label, net) in nets {
        let (clock, reset) = check_boundary(net, CLOCK, RESET)
            .map_err(|e| format!("{label}: the netlist is refused: {e}"))?;
        let bytes = write(net).map_err(|e| format!("{label}: cannot write the netlist: {e}"))?;
        let id = identity(&bytes);
        let vacuous = if clock.vacuous() { "yes" } else { "no" };
        let async_pins = if reset.async_pins == 0 && clock.vacuous() {
            "-".to_string()
        } else {
            reset.async_pins.to_string()
        };
        for (slug, assumption, pins) in [
            (
                "single-clock-domain",
                hw_proof::boundary::SINGLE_CLOCK_DOMAIN,
                "-".to_string(),
            ),
            (
                "async-controls-state-independent",
                hw_proof::boundary::ASYNC_CONTROLS,
                async_pins,
            ),
        ] {
            let mut row = String::new();
            let _ = write!(
                row,
                "claim gate/{CHIP}/boundary/{label}/{slug} netlist {id} module {top} \
                 assumption {assumption} method structural rung checked flops {flops} \
                 async-pins {pins} vacuous {vacuous}",
                top = net.top,
                flops = clock.flops,
            );
            put(row);
        }
    }
    put("end".to_string());
    Ok(out)
}

/// The netlist ids of a generated boundary receipt (the word after `netlist` on each row).
fn checked_netlists(text: &str) -> BTreeSet<String> {
    cited_netlists(&[text])
}

/// Require the checked set to equal the cited set, both ways.
pub fn coverage(boundary: &str, cited: &BTreeSet<String>) -> Result<(), String> {
    let checked = checked_netlists(boundary);
    if let Some(id) = cited.difference(&checked).next() {
        return Err(format!(
            "a proof receipt cites {id}, which has no boundary row"
        ));
    }
    if let Some(id) = checked.difference(cited).next() {
        return Err(format!(
            "the boundary receipt checks {id}, which no proof receipt cites"
        ));
    }
    Ok(())
}

/// [`generate`], then [`coverage`] against the proof receipts' text.
pub fn generate_covering(nets: &[Labelled<'_>], proofs: &[&str]) -> Result<String, String> {
    let text = generate(nets)?;
    coverage(&text, &cited_netlists(proofs))?;
    Ok(text)
}
