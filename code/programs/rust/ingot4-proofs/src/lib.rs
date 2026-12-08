//! # ingot4-proofs: the first chip client of the hardware-proof engine
//!
//! `hw-proof` (VER18) knows no chip. This program is the chip: it supplies the Ingot-4 ALU,
//! instruction decoder, JCN condition, program counter (W = 8 and W = 12), accumulator + carry,
//! return stack (W = 8 and W = 12) and 16 x 4 register file netlists (`ingot4-netlist`), their specifications (PF46, written here from the spec
//! text and not from the netlist code), and the claim ids, and asks the engine for evidence.
//! Issues #20800 (exhaustive ALU and decoder), #20801 (ALU SAT miter with a DRAT certificate
//! and a sabotage control) and #20802 (one-clock `step-equiv` claims for the sequential
//! blocks) and #20804 (the return stack and the register file), part of epic #20816.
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
//! Each claim has a `<claim>/miter` row: the SAT miter, UNSAT, with a DRAT certificate that
//! `drat-check` accepted (rung `checked`). A claim whose block is small enough also has a
//! `<claim>/exhaustive` row: the enumeration of **every** input pattern (and, for a sequential
//! block, every state) against the native-integer form of the specification (`domain: full`,
//! rung `exhaustive`). A block above `enum_bits` (the `W = 12` counter, the two return stacks,
//! the 16 x 4 register file) has one form of its specification and so one row; the stack at a
//! scaled width and the register file at a scaled size stand in for it with an enumerated
//! sibling. So the receipt has eleven claims and eighteen rows.
//! Every row also carries the sabotage control: a one-edit mutation of the netlist that the
//! same pipeline must report SAT, with a model that replays (`control sat`, and
//! `conj-controls n/n` for the per-output controls).
//!
//! Nothing here says more than `checked` or `exhaustive`.

#![forbid(unsafe_code)]

pub mod acc_spec;
pub mod alu_spec;
pub mod blocks;
pub mod cli;
pub mod decoder_spec;
pub mod jcn_spec;
pub mod pc_spec;
pub mod regs_spec;
pub mod stack_spec;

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

/// The claim id of the program counter at `W = 8` (Tiny Tapeout profile).
pub const PC8_ID: &str = "gate/ingot4/pc-w8";
/// The claim id of the program counter at `W = 12` (architectural width).
pub const PC12_ID: &str = "gate/ingot4/pc-w12";
/// The claim id of the accumulator and carry flag.
pub const ACC_ID: &str = "gate/ingot4/acc-cy";
/// The claim id of the return stack at `W = 8`.
pub const STACK8_ID: &str = "gate/ingot4/stack-w8";
/// The claim id of the return stack at `W = 12`.
pub const STACK12_ID: &str = "gate/ingot4/stack-w12";
/// The claim id of the return stack generator at the scaled width 3 (a model, see the README).
pub const STACK3_ID: &str = "gate/ingot4/model/stack-d3-w3";
/// The claim id of the 16 x 4 register file.
pub const REGS_ID: &str = "gate/ingot4/regfile-16x4";
/// The claim id of the register-file generator at the scaled size 4 x 1 (a model).
pub const REGS4X1_ID: &str = "gate/ingot4/model/regfile-4x1";

/// The budgets of this receipt: the route budget with `enum_bits` 24. The `W = 12` program
/// counter has 27 AIG input bits (12 + 3 inputs, 12 state), so it is **not** enumerated
/// (measured, release: 2^27 patterns take about 49 s, against about 0.15 s for the whole
/// `check`; W = 11 with 2^25 about 12 s, W = 13 with 2^29 about 224 s); its claim is written
/// once, without a native form, and gets the `/miter` row only. Everything else in the
/// receipt (at most 19 bits) is enumerated as before.
pub fn limits() -> Limits {
    Limits {
        enum_bits: 24,
        ..Limits::default()
    }
}

/// The specifications the claims run. Only a test changes a field (a wrong ALU).
#[derive(Clone, Copy, Debug)]
pub struct Specs {
    /// The ALU specification.
    pub alu: alu_spec::AluSpec,
    /// The decoder specification.
    pub decoder: decoder_spec::DecoderSpec,
    /// The JCN specification.
    pub jcn: jcn_spec::JcnSpec,
    /// The program counter specification at `W = 8`.
    pub pc8: pc_spec::PcSpec,
    /// The program counter specification at `W = 12`.
    pub pc12: pc_spec::PcSpec,
    /// The accumulator and carry specification.
    pub acc: acc_spec::AccSpec,
    /// The return stack specification at `W = 8`.
    pub stack8: stack_spec::StackSpec,
    /// The return stack specification at `W = 12`.
    pub stack12: stack_spec::StackSpec,
    /// The return stack specification at the scaled width 3.
    pub stack3: stack_spec::StackSpec,
    /// The register file specification, 16 x 4.
    pub regs: regs_spec::RegsSpec,
    /// The register file specification at the scaled size 4 x 1.
    pub regs4x1: regs_spec::RegsSpec,
}

impl Default for Specs {
    fn default() -> Specs {
        Specs {
            alu: alu_spec::AluSpec::default(),
            decoder: decoder_spec::DecoderSpec,
            jcn: jcn_spec::JcnSpec,
            pc8: pc_spec::PcSpec::new(8),
            pc12: pc_spec::PcSpec::new(12),
            acc: acc_spec::AccSpec,
            stack8: stack_spec::StackSpec::new(8),
            stack12: stack_spec::StackSpec::new(12),
            stack3: stack_spec::StackSpec::new(3),
            regs: regs_spec::RegsSpec::new(16, 4),
            regs4x1: regs_spec::RegsSpec::new(4, 1),
        }
    }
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

/// The `W = 8` program counter claim: `step-equiv` with a native form (enumerated, 19 bits).
pub fn pc8_claim(spec: &pc_spec::PcSpec) -> Claim<'_> {
    Claim::step(PC8_ID, include_str!("pc_spec.rs"), spec).with_native(pc_spec::pc_native(spec.w))
}

/// The `W = 12` program counter claim: the same specification, written once (no native form,
/// because the block is above `enum_bits`).
pub fn pc12_claim(spec: &pc_spec::PcSpec) -> Claim<'_> {
    Claim::step(PC12_ID, include_str!("pc_spec.rs"), spec)
}

/// The accumulator and carry claim.
pub fn acc_claim(spec: &acc_spec::AccSpec) -> Claim<'_> {
    Claim::step(ACC_ID, include_str!("acc_spec.rs"), spec).with_native(acc_spec::acc_native)
}

/// The `W = 8` return stack claim: one form (37 AIG input bits, above `enum_bits`).
pub fn stack8_claim(spec: &stack_spec::StackSpec) -> Claim<'_> {
    Claim::step(STACK8_ID, include_str!("stack_spec.rs"), spec)
}

/// The `W = 12` return stack claim: one form (47 bits).
pub fn stack12_claim(spec: &stack_spec::StackSpec) -> Claim<'_> {
    Claim::step(STACK12_ID, include_str!("stack_spec.rs"), spec)
}

/// The scaled return stack claim (`W = 3`, 17 bits): two forms, enumerated.
pub fn stack3_claim(spec: &stack_spec::StackSpec) -> Claim<'_> {
    Claim::step(STACK3_ID, include_str!("stack_spec.rs"), spec)
        .with_native(stack_spec::stack_native(spec.w))
}

/// The 16 x 4 register file claim: one form (87 bits).
pub fn regs_claim(spec: &regs_spec::RegsSpec) -> Claim<'_> {
    Claim::step(REGS_ID, include_str!("regs_spec.rs"), spec)
}

/// The scaled register file claim (4 x 1, 15 bits): two forms, enumerated.
pub fn regs4x1_claim(spec: &regs_spec::RegsSpec) -> Claim<'_> {
    Claim::step(REGS4X1_ID, include_str!("regs_spec.rs"), spec)
        .with_native(regs_spec::regs_native(*spec))
}

/// The jobs, in receipt order: ALU, decoder, JCN condition, PC (8 and 12), accumulator, stack
/// (8, 12, then the scaled model), register file (16 x 4, then the scaled model).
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
        Job {
            claim: pc8_claim(&specs.pc8),
            net: &blocks.pc8,
        },
        Job {
            claim: pc12_claim(&specs.pc12),
            net: &blocks.pc12,
        },
        Job {
            claim: acc_claim(&specs.acc),
            net: &blocks.acc,
        },
        Job {
            claim: stack8_claim(&specs.stack8),
            net: &blocks.stack8,
        },
        Job {
            claim: stack12_claim(&specs.stack12),
            net: &blocks.stack12,
        },
        Job {
            claim: stack3_claim(&specs.stack3),
            net: &blocks.stack3,
        },
        Job {
            claim: regs_claim(&specs.regs),
            net: &blocks.regs,
        },
        Job {
            claim: regs4x1_claim(&specs.regs4x1),
            net: &blocks.regs4x1,
        },
    ]
}

/// Run every claim and render the receipt (the engine's `gen`, route budget).
pub fn generate(blocks: &Blocks, specs: &Specs) -> Result<Generated, Failure> {
    hw_proof::gen(CHIP, &limits(), &jobs(blocks, specs))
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
    hw_proof::check(CHIP, &limits(), &jobs(blocks, specs), text)
}
