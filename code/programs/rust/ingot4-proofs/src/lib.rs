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
//! sibling. So the first eleven claims have eighteen rows.
//!
//! **Slice 2** adds, after them, eight `reset` claims (`reset_spec.rs`: from any state one reset
//! clock reaches all zero), three `invariant` claims (`stack_inv.rs`: the stack pointer is never
//! 3, by 1-induction, citing nothing but the netlist) and three `step-equiv` claims for the pure
//! mod-3 stack stated *under* that invariant and citing it and the matching reset claim (VER18
//! 8.8). The receipt then has twenty-five claims and thirty-six rows.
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
pub mod reset_spec;
pub mod stack_inv;
pub mod stack_spec;

use hw_proof::{Claim, Failure, Generated, Job, Limits};
use reset_spec::{zero_init, RstAt, ACC_RST, PC_RST, REGS_RST, STACK_RST};
use stack_inv::{PtrNotThree, StackModSpec};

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

/// The suffix of a reset claim's id: `<block id>/reset` (VER18 5.3), one per sequential block.
pub const RESET_SUFFIX: &str = "/reset";

/// The reset claim id of a block: `<block id>/reset`.
pub fn reset_id(block: &str) -> String {
    format!("{block}{RESET_SUFFIX}")
}

/// The id of the stack-pointer invariant at `W = 8` (VER18 12.3, `Inv_stack`).
pub const INV_STACK8_ID: &str = "gate/ingot4/inv/stack-ptr-w8";
/// The id of the stack-pointer invariant at `W = 12`.
pub const INV_STACK12_ID: &str = "gate/ingot4/inv/stack-ptr-w12";
/// The id of the stack-pointer invariant at the scaled width 3.
pub const INV_STACK3_ID: &str = "gate/ingot4/model/inv/stack-ptr-w3";
/// The id of the pure mod-3 stack step claim at `W = 8`, stated under [`INV_STACK8_ID`].
pub const STACK8_INV_ID: &str = "gate/ingot4/stack-w8-under-inv";
/// The id of the pure mod-3 stack step claim at `W = 12`.
pub const STACK12_INV_ID: &str = "gate/ingot4/stack-w12-under-inv";
/// The id of the pure mod-3 stack step claim at the scaled width 3.
pub const STACK3_INV_ID: &str = "gate/ingot4/model/stack-d3-w3-under-inv";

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

/// The specifications the claims run.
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
    /// The pure mod-3 stack at `W = 8`, stated under the pointer invariant.
    pub mod8: StackModSpec,
    /// The pure mod-3 stack at `W = 12`.
    pub mod12: StackModSpec,
    /// The pure mod-3 stack at the scaled width 3.
    pub mod3: StackModSpec,
    /// The stack-pointer invariant `NOT(ptr = 3)` at `W = 8`.
    pub ptr8: PtrNotThree,
    /// The same at `W = 12`.
    pub ptr12: PtrNotThree,
    /// The same at `W = 3`.
    pub ptr3: PtrNotThree,
}

impl Default for Specs {
    fn default() -> Specs {
        Specs {
            alu: alu_spec::AluSpec,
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
            mod8: StackModSpec::new(8),
            mod12: StackModSpec::new(12),
            mod3: StackModSpec::new(3),
            ptr8: PtrNotThree { w: 8 },
            ptr12: PtrNotThree { w: 12 },
            ptr3: PtrNotThree { w: 3 },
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

/// The `reset` claim of a block (VER18 5.3, first form): with `rst` at 1, after one clock from
/// **any** state, every flop is the documented initial value, zero (`reset_spec.rs`).
pub fn block_reset_claim<'a>(block: &str, rst: &'a RstAt, flops: usize) -> Claim<'a> {
    Claim::reset(
        &reset_id(block),
        include_str!("reset_spec.rs"),
        rst,
        &zero_init(flops),
    )
}

/// The stack-pointer invariant claim (VER18 12.3), established by 1-induction: a `base` row (the
/// reset image has `ptr != 3`) and a `step` row (a clock from a state with `ptr != 3` has
/// `ptr != 3`).
pub fn stack_inv_claim<'a>(id: &str, rst: &'a RstAt, pred: &'a PtrNotThree) -> Claim<'a> {
    Claim::invariant(id, include_str!("stack_inv.rs"), rst)
        .with_predicate(pred)
        .into()
}

/// The pure mod-3 stack claim (PF46 section 5), a `step-equiv` claim stated **under** the
/// pointer invariant `inv_id`, citing the reset claim of the same block. Its rows are emitted
/// only together with the invariant's and the reset's (VER18 8.8).
pub fn stack_under_inv_claim<'a>(
    id: &str,
    inv_id: &str,
    block: &str,
    spec: &'a StackModSpec,
    pred: &'a PtrNotThree,
    rst: &'a RstAt,
) -> Claim<'a> {
    Claim::step(id, include_str!("stack_inv.rs"), spec)
        .with_inv(inv_id, &reset_id(block), pred)
        .with_rst(rst)
}

/// The jobs, in receipt order: ALU, decoder, JCN condition, PC (8 and 12), accumulator, stack
/// (8, 12, then the scaled model), register file (16 x 4, then the scaled model); then the
/// slice-2 claims: the eight reset claims (PC 8 and 12, accumulator, the three stacks, both
/// register files), the three stack-pointer invariants, and the three pure mod-3 stack step
/// claims stated under them. They are appended, so the first eleven claims are unchanged.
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
        Job {
            claim: block_reset_claim(PC8_ID, &PC_RST, blocks.pc8.flops.len()),
            net: &blocks.pc8,
        },
        Job {
            claim: block_reset_claim(PC12_ID, &PC_RST, blocks.pc12.flops.len()),
            net: &blocks.pc12,
        },
        Job {
            claim: block_reset_claim(ACC_ID, &ACC_RST, blocks.acc.flops.len()),
            net: &blocks.acc,
        },
        Job {
            claim: block_reset_claim(STACK8_ID, &STACK_RST, blocks.stack8.flops.len()),
            net: &blocks.stack8,
        },
        Job {
            claim: block_reset_claim(STACK12_ID, &STACK_RST, blocks.stack12.flops.len()),
            net: &blocks.stack12,
        },
        Job {
            claim: block_reset_claim(STACK3_ID, &STACK_RST, blocks.stack3.flops.len()),
            net: &blocks.stack3,
        },
        Job {
            claim: block_reset_claim(REGS_ID, &REGS_RST, blocks.regs.flops.len()),
            net: &blocks.regs,
        },
        Job {
            claim: block_reset_claim(REGS4X1_ID, &REGS_RST, blocks.regs4x1.flops.len()),
            net: &blocks.regs4x1,
        },
        Job {
            claim: stack_inv_claim(INV_STACK8_ID, &STACK_RST, &specs.ptr8),
            net: &blocks.stack8,
        },
        Job {
            claim: stack_inv_claim(INV_STACK12_ID, &STACK_RST, &specs.ptr12),
            net: &blocks.stack12,
        },
        Job {
            claim: stack_inv_claim(INV_STACK3_ID, &STACK_RST, &specs.ptr3),
            net: &blocks.stack3,
        },
        Job {
            claim: stack_under_inv_claim(
                STACK8_INV_ID,
                INV_STACK8_ID,
                STACK8_ID,
                &specs.mod8,
                &specs.ptr8,
                &STACK_RST,
            ),
            net: &blocks.stack8,
        },
        Job {
            claim: stack_under_inv_claim(
                STACK12_INV_ID,
                INV_STACK12_ID,
                STACK12_ID,
                &specs.mod12,
                &specs.ptr12,
                &STACK_RST,
            ),
            net: &blocks.stack12,
        },
        Job {
            claim: stack_under_inv_claim(
                STACK3_INV_ID,
                INV_STACK3_ID,
                STACK3_ID,
                &specs.mod3,
                &specs.ptr3,
                &STACK_RST,
            ),
            net: &blocks.stack3,
        },
    ]
}

/// Run every claim and render the receipt (the engine's `gen`, route budget).
pub fn generate(blocks: &Blocks, specs: &Specs) -> Result<Generated, Failure> {
    hw_proof::gen(CHIP, &limits(), &jobs(blocks, specs))
}

/// Compare a receipt text that was already generated with `committed`, byte for byte.
///
/// This is the second half of [`check_bytes`], split out so a test can tamper with the
/// committed bytes thousands of ways against **one** generation instead of regenerating (re-solving
/// and re-checking every certificate) for each. A committed text that is not UTF-8 is refused as a
/// stale receipt (`HW09`), the same code as any other difference. The message names the first
/// differing line and echoes at most 160 printable ASCII characters of each side, with any word the
/// engine forbids in a label masked, so a hostile receipt cannot make a long, multi-line or
/// forbidden-word message.
pub fn compare_receipt(generated: &str, committed: &[u8]) -> Result<(), Failure> {
    let Ok(text) = std::str::from_utf8(committed) else {
        return Err(Failure::finding(
            hw_proof::Code::Hw09,
            "the committed receipt is not UTF-8 text, so it cannot be the receipt this program writes",
        ));
    };
    let (mut a, mut b) = (text.split('\n'), generated.split('\n'));
    let mut line = 0;
    loop {
        line += 1;
        match (a.next(), b.next()) {
            (None, None) => return Ok(()),
            (x, y) if x == y => {}
            (x, y) => {
                return Err(Failure::finding(
                    hw_proof::Code::Hw09,
                    format!(
                        "the receipts are stale: line {line} differs; committed {:?}, regenerated {:?}",
                        echo(x.unwrap_or("<end of file>")),
                        echo(y.unwrap_or("<end of file>"))
                    ),
                ));
            }
        }
    }
}

/// Printable ASCII only, at most 160 characters, forbidden words masked.
fn echo(text: &str) -> String {
    let shown: String = text
        .chars()
        .take(160)
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '?'
            }
        })
        .collect();
    if hw_proof::labels::forbidden_word_in(&shown).is_some() {
        "<text withheld: carries a forbidden word>".to_string()
    } else if text.chars().count() > 160 {
        format!("{shown}...")
    } else {
        shown
    }
}

/// Regenerate everything and compare with `committed` byte for byte ([`compare_receipt`]). A
/// committed text that is not UTF-8 is refused before anything is regenerated.
pub fn check_bytes(blocks: &Blocks, specs: &Specs, committed: &[u8]) -> Result<Generated, Failure> {
    if std::str::from_utf8(committed).is_err() {
        compare_receipt("", committed)?;
    }
    let generated = generate(blocks, specs)?;
    compare_receipt(&generated.text, committed)?;
    Ok(generated)
}
