//! # `receipts/structure.txt`: the claims that are not engine rows (P5s, P7's structure, P6d)
//!
//! The engine (`hw-proof`) writes a row only for a claim it proves: a SAT miter with a DRAT
//! certificate, an enumeration, a reset claim. Three claims of GPU00 section 7 are of another
//! kind and are **not** engine rows, and the evidence manifest (`hw-claims-v1`, read by
//! `ca-assurance-report`) has no kind for them, so they are not in `evidence/hw-claims.json`:
//!
//! | claim | kind | what it is |
//! |---|---|---|
//! | `gate/ingotg1/structural/noninterference` (P5s) | `structural` | a traversal of the flat netlist's graph ([`crate::noninterference::check_structure`]) |
//! | `gate/ingotg1/structural/budget` (P7, structure) | `structural` | `rom_addr`, `start` and `dload` are the nets B1 talks about; B1's last clause on the specification; B2 |
//! | `gate/ingotg1/top/pin-timing` (P6d) | `tested` | the chip from reset against the timing spec, every pin every clock ([`crate::timing_spec`]) |
//!
//! This file is their record, in the same discipline as a receipt: `gen-structure` runs the
//! three checks and writes it, `check-structure` runs them again and fails on any byte of
//! difference. Every line **binds** to what it is about: the hash of the netlist (the chip, for
//! all three), the hash of the source file that states the check, and, for P6d, the SHA-256 of the
//! whole pin trace, so a changed chip, a changed check or a changed pin cannot keep a line.
//!
//! ```text
//!   ingotg1-structure 1
//!   chip ingotg1
//!   claim <id> kind <structural|tested> netlist <hnlf-sha256:...> spec <sha256:...> result pass ...
//!   fact <one line of what was established>        (zero or more, belong to the claim above)
//!   end
//! ```
//!
//! The words are the ladder's: `structural` and `tested` are never `exhaustive` or `checked`
//! (the enumeration and the miter that back P7 are the rows `gate/ingotg1/top/budget/...` of
//! `receipts/top.txt`).

use crate::blocks::{Blocks, LANES, WIDTH};
use crate::{budget, noninterference, timing_spec};
use coding_adventures_sha256::sha256_hex;
use gate_netlist_format::Netlist;
use hnl_flat::{from_netlist, identity, write, FlatNetlist};

/// The record, relative to the program directory.
pub const STRUCTURE_RECEIPT: &str = "receipts/structure.txt";
/// P5s.
pub const NI_STRUCTURE_ID: &str = "gate/ingotg1/structural/noninterference";
/// P7, the structural part.
pub const BUDGET_STRUCTURE_ID: &str = "gate/ingotg1/structural/budget";
/// P6d.
pub const PIN_TIMING_ID: &str = "gate/ingotg1/top/pin-timing";

/// The hash of a flat netlist, as the receipts print it.
pub fn netlist_hash(net: &FlatNetlist) -> Result<String, String> {
    let bytes = write(net).map_err(|e| format!("cannot write the netlist: {e:?}"))?;
    Ok(identity(&bytes))
}

fn source_hash(text: &str) -> String {
    format!("sha256:{}", sha256_hex(text.as_bytes()))
}

/// The three claims, as the text of the record, run on `blocks` and on the simulated chip `nl`.
///
/// `Err` is a finding: a structural violation (the message lists them), a refused shape, or the
/// first pin mismatch of the simulation.
pub fn generate(blocks: &Blocks, nl: &Netlist) -> Result<String, String> {
    let sim_net = from_netlist(nl).map_err(|e| format!("the simulated chip: {e:?}"))?;
    if sim_net != blocks.top {
        return Err(
            "the chip that is simulated is not the chip the structural check was run on".into(),
        );
    }
    let chip = netlist_hash(&blocks.top)?;
    let mut out = String::new();
    out.push_str("ingotg1-structure 1\nchip ingotg1\n");

    // ---- P5s
    let s = noninterference::check_structure(&blocks.top)?;
    if !s.passes() {
        return Err(format!(
            "P5s: {} structural violations: {}",
            s.violations.len(),
            s.violations.join("; ")
        ));
    }
    out.push_str(&format!(
        "claim {NI_STRUCTURE_ID} kind structural netlist {chip} spec {} result pass flops {} lanes {LANES}\n",
        source_hash(include_str!("noninterference.rs")),
        blocks.top.flops.len(),
    ));
    for f in &s.facts {
        out.push_str(&format!("fact {f}\n"));
    }
    out.push_str(&format!(
        "fact the four miters are the rows {} of receipts/top.txt (checked); the display select is the rows {}..{} (exhaustive)\n",
        (0..LANES).map(noninterference::ni_id).collect::<Vec<_>>().join(" "),
        crate::display::display_id(0),
        crate::display::display_id(5),
    ));

    // ---- P7, the structural part
    if !budget::b1_holds() || !budget::b2_holds() {
        return Err("P7: B1 or B2 does not hold of the specification".into());
    }
    out.push_str(&format!(
        "claim {BUDGET_STRUCTURE_ID} kind structural netlist {} spec {} result pass legal-h 800 slots 16\n",
        netlist_hash(&blocks.budget.net)?,
        source_hash(include_str!("budget.rs")),
    ));
    out.push_str("fact uio_out[3:0] are the flops h[3:0] (through one buffer each), start is the one NOT of the one OR4 over h[3:0], dload is the D pin of the grp flop\n");
    out.push_str("fact B1: on all 800 legal h the specification's next low nibble is the low nibble plus one, modulo 16 (800 = 50 x 16)\n");
    out.push_str("fact B2: the chip has 16 slots, a 16-byte image is accepted and a 17-byte image is refused\n");
    out.push_str(&format!(
        "fact the chip's h, rom_addr, start and dload are the specification on all 1024 values of h: the row {} of receipts/top.txt (exhaustive)\n",
        budget::BUDGET_ID
    ));

    // ---- P6d
    let r = timing_spec::run(nl).map_err(|m| format!("P6d: {m}"))?;
    out.push_str(&format!(
        "claim {PIN_TIMING_ID} kind tested netlist {chip} spec {} result pass clocks {} shaders {} width {WIDTH} trace sha256:{}\n",
        source_hash(include_str!("timing_spec.rs")),
        r.clocks,
        r.shaders,
        r.trace,
    ));
    out.push_str(&format!(
        "fact from reset, every pin every clock for {} clocks (two frames and two lines), orbit closure of (h, v) at clocks {} and {}\n",
        r.clocks,
        timing_spec::FRAME,
        2 * timing_spec::FRAME
    ));
    out.push_str(&format!(
        "fact hsync_n low {} clocks, vsync_n low {} clocks, frm high {} clocks; {} colour comparisons against the closed forms of the 8 golden shaders\n",
        r.hsync_low, r.vsync_low, r.frm_high, r.colours
    ));
    out.push_str(
        "fact hold low through frame 0 and high from frame 1: f is 0, 1, 1 in the three frames\n",
    );
    out.push_str("end\n");
    Ok(out)
}
