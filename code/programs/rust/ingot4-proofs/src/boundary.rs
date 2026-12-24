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
//! `check-boundary` reads the two proof receipts, collects every `hnlf-sha256:<hex>` token
//! they contain (the `netlist` field, `module-sha` and any brick line), and requires that set to equal the set of netlists checked here, in both
//! directions: a proof about a netlist with no boundary row, and a boundary row about a netlist
//! no proof cites, are both refused. The netlist is named by the digest of its HNLF bytes, the
//! same digest the proof rows carry, so the row is bound to the very netlist the proof is about.
//!
//! ## The rows
//!
//! ```text
//!   claim gate/ingot4/boundary/<label>/single-clock-domain netlist <id> module <top>
//!         assumption gate.single-clock-domain method structural rung checked
//!         label assumes-the-boundary-checker flops <n> async-pins - vacuous <yes|no>
//!   claim gate/ingot4/boundary/<label>/async-controls-state-independent ... async-pins <p> ...
//! ```
//!
//! `vacuous yes` is **per claim**. On the single-clock row it means the netlist has no flop
//! (the combinational blocks, and the CPU netlists with their state cut to inputs for the `dbg`
//! claim). On the async-controls row it means the netlist has no `R` or `S` pin at all (so a
//! netlist of plain `DFF`s is vacuous there and not on the clock row). The check passed because
//! there was nothing to be wrong about, and the row says so instead of looking like a result.
//!
//! The rung word `checked` is used in a **structural** sense here, not the sense of a SAT row:
//! a total, deterministic decision by our own (uncertified) structural checker; no certificate
//! and no independent checker. Every row therefore carries `label assumes-the-boundary-checker`
//! (the id `tcb.hw-proof.boundary-check-correct`), the way a proof row says it assumes the
//! encoder and the checker. It is a rung about the **netlist**; the physical clock tree, the
//! board's reset timing and the synchronisation of the reset input stay declared
//! (`gate.reset.single-clock`).

use crate::{blocks::Blocks, cpu::Cpus};
use hnl_flat::{escape_token, identity, write, FlatNetlist};
use hw_proof::check_boundary;
use std::collections::BTreeSet;
use std::fmt::Write as _;

/// The receipt, relative to the program directory.
pub const DEFAULT_RECEIPT: &str = "receipts/boundary.txt";
/// The clock input every Ingot-4 netlist with a flop has.
pub const CLOCK: &str = "clk";
/// The reset input every Ingot-4 netlist with a flop has.
pub const RESET: &str = "rst";
/// What each row says it is worth, in the style of the proof rows' label: the structural
/// checker is our own and has no independent checker, so a row assumes it
/// (`tcb.hw-proof.boundary-check-correct`).
pub const LABEL: &str = "assumes-the-boundary-checker";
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

/// The netlist ids (`hnlf-sha256:<64 lowercase hex>`) that proof receipts cite: **every**
/// such token anywhere in the text, not only the word after `netlist` on a `claim` line. A
/// `module-sha`, a `brick-claim` or a `brick-cite` line that names a netlist the `netlist` field
/// does not is then covered as well, and a boundary row can never be satisfied by the wrong
/// field. A receipt with no such token contributes nothing, and the caller's equality check then
/// fails, which is the right outcome (fail closed in both directions).
pub fn cited_netlists(receipts: &[&str]) -> BTreeSet<String> {
    const PREFIX: &str = "hnlf-sha256:";
    const HEX: usize = 64;
    let mut out = BTreeSet::new();
    for text in receipts {
        let mut rest: &str = text;
        while let Some(at) = rest.find(PREFIX) {
            let tail = &rest[at + PREFIX.len()..];
            let digest: String = tail
                .bytes()
                .take_while(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                .map(char::from)
                .collect();
            if digest.len() == HEX {
                out.insert(format!("{PREFIX}{digest}"));
            }
            // Resume just after the prefix so overlapping garbage cannot hide a later token.
            rest = tail;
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
        // Vacuity is per claim: the clock claim has nothing to say about a netlist with no
        // flop; the reset claim has nothing to say about one with no R or S pin (a plain DFF).
        let yes_no = |v: bool| if v { "yes" } else { "no" };
        let top = escape_token(net.top.as_bytes());
        for (slug, assumption, pins, vacuous) in [
            (
                "single-clock-domain",
                hw_proof::boundary::SINGLE_CLOCK_DOMAIN,
                "-".to_string(),
                clock.single_clock_vacuous(),
            ),
            (
                "async-controls-state-independent",
                hw_proof::boundary::ASYNC_CONTROLS,
                if reset.async_vacuous() {
                    "-".to_string()
                } else {
                    reset.async_pins.to_string()
                },
                reset.async_vacuous(),
            ),
        ] {
            let mut row = String::new();
            let _ = write!(
                row,
                "claim gate/{CHIP}/boundary/{label}/{slug} netlist {id} module {top} \
                 assumption {assumption} method structural rung checked label {LABEL} \
                 flops {flops} async-pins {pins} vacuous {v}",
                flops = clock.flops,
                v = yes_no(vacuous),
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
