//! # ingot4-proofs: the first chip client of the hardware-proof engine
//!
//! `hw-proof` (VER18) knows no chip. This program is the chip: it supplies the Ingot-4 ALU,
//! instruction decoder and JCN condition netlists (`ingot4-netlist`), their specifications
//! (PF46, written here from the spec text and not from the netlist code), and the claim ids,
//! and asks the engine for evidence. Issues #20800 (exhaustive ALU and decoder) and #20801
//! (ALU SAT miter with a DRAT certificate and a sabotage control), part of epic #20816.
//!
//! ```text
//!   ingot4-netlist  --hnl_flat::from_netlist-->  FlatNetlist
//!                                                    |           alu_spec / decoder_spec /
//!                                                    v           jcn_spec  (BvDomain + native)
//!                                          hw_proof::prove  <---------------+
//!                         netlist -> AIG -> miter -> CNF -> cdcl-sat -> DRAT -> drat-check
//!                         + enumeration of every input + sabotage controls
//!                                                    |
//!                                       receipts/blocks.txt   (gen writes, check regenerates)
//! ```
//!
//! For each block the receipt has two rows. `<claim>/miter` is the SAT miter: UNSAT, with a
//! DRAT certificate that `drat-check` accepted (rung `checked`). `<claim>/exhaustive` is the
//! enumeration of **every** input pattern against the native-integer form of the
//! specification (`domain: full`, rung `exhaustive`). Both rows also carry the sabotage
//! control: a one-edit mutation of the netlist that the same pipeline must report SAT, with a
//! model that replays (`control sat`, and `conj-controls n/n` for the per-output controls).
//!
//! Nothing here says more than `checked` or `exhaustive`.

#![forbid(unsafe_code)]

pub mod alu_spec;
pub mod blocks;
pub mod cli;
pub mod decoder_spec;
pub mod jcn_spec;

use hw_proof::{Claim, Failure, Generated, Job, Limits};

pub use blocks::Blocks;

/// The chip name of the receipt (`gate/ingot4/...`).
pub const CHIP: &str = "ingot4";
/// The claim id of the ALU.
pub const ALU_ID: &str = "gate/ingot4/alu";
/// The claim id of the instruction decoder.
pub const DECODER_ID: &str = "gate/ingot4/decoder";
/// The claim id of the JCN condition.
pub const JCN_ID: &str = "gate/ingot4/jcn-condition";

/// The specifications the claims run. Only a test changes a field (a wrong ALU).
#[derive(Clone, Copy, Debug, Default)]
pub struct Specs {
    /// The ALU specification.
    pub alu: alu_spec::AluSpec,
    /// The decoder specification.
    pub decoder: decoder_spec::DecoderSpec,
    /// The JCN specification.
    pub jcn: jcn_spec::JcnSpec,
}

/// The ALU claim: `comb-equiv` with a native form, so the receipt gets a `domain: full` row.
pub fn alu_claim(spec: &alu_spec::AluSpec) -> Claim<'_> {
    Claim::comb(ALU_ID, include_str!("alu_spec.rs"), spec).with_native(alu_spec::alu_native)
}

/// The decoder claim.
pub fn decoder_claim(spec: &decoder_spec::DecoderSpec) -> Claim<'_> {
    Claim::comb(DECODER_ID, include_str!("decoder_spec.rs"), spec)
        .with_native(decoder_spec::decoder_native)
}

/// The JCN condition claim.
pub fn jcn_claim(spec: &jcn_spec::JcnSpec) -> Claim<'_> {
    Claim::comb(JCN_ID, include_str!("jcn_spec.rs"), spec).with_native(jcn_spec::jcn_native)
}

/// The three jobs, in receipt order: ALU, decoder, JCN condition.
pub fn jobs<'a>(blocks: &'a Blocks, specs: &'a Specs) -> Vec<Job<'a>> {
    vec![
        Job {
            claim: alu_claim(&specs.alu),
            net: &blocks.alu,
        },
        Job {
            claim: decoder_claim(&specs.decoder),
            net: &blocks.decoder,
        },
        Job {
            claim: jcn_claim(&specs.jcn),
            net: &blocks.jcn,
        },
    ]
}

/// Run every claim and render the receipt (the engine's `gen`, route budget).
pub fn generate(blocks: &Blocks, specs: &Specs) -> Result<Generated, Failure> {
    hw_proof::gen(CHIP, &Limits::default(), &jobs(blocks, specs))
}

/// Regenerate everything and compare with `committed` byte for byte. A committed text that is
/// not UTF-8 is refused as a stale receipt (`HW09`), the same code as any other difference.
pub fn check_bytes(blocks: &Blocks, specs: &Specs, committed: &[u8]) -> Result<Generated, Failure> {
    let Ok(text) = std::str::from_utf8(committed) else {
        return Err(Failure::finding(
            hw_proof::Code::Hw09,
            "the committed receipt is not UTF-8 text, so it cannot be the receipt this program writes",
        ));
    };
    hw_proof::check(CHIP, &Limits::default(), &jobs(blocks, specs), text)
}
