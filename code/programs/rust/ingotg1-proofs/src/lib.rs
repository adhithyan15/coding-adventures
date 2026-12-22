//! # ingotg1-proofs: the Ingot-G1 chip client of the hardware-proof engine (GPU00 slice G1-09)
//!
//! `hw-proof` (VER18) knows no chip. This program is the chip: it supplies the Ingot-G1 netlists
//! (`ingotg1-netlist`, in the configuration of GPU00 O1: **four lanes of eight bits**), their
//! specifications (written here from GPU00 sections 2 to 4 and the ISA model `ingotg1-isa`, and
//! not from the netlist code), and the claim ids, and asks the engine for evidence.
//!
//! ```text
//!   ingotg1-netlist --hnl_flat::from_netlist--> FlatNetlist --(cutnet: pieces of ig1_lead)--+
//!                                                    |                                        |
//!                                                    v     alu_spec / decoder_spec /          v
//!                                          hw_proof::prove  <--- pipe_spec / mask_spec / lead_spec / reset_spec
//!                         netlist -> AIG -> miter -> CNF -> cdcl-sat -> DRAT -> drat-check
//!                         + enumeration of every input + sabotage controls
//!                                                    |
//!                          receipts/blocks.txt, receipts/top.txt   (gen writes, check regenerates)
//!                                                    |
//!                                          evidence/hw-claims.json  (gen-evidence, check-evidence)
//! ```
//!
//! ## The obligations (GPU00 section 7.2)
//!
//! | # | claim id | netlist | rows | rung |
//! |---|---|---|---|---|
//! | P1 | `gate/ingotg1/lane-alu` | `ig1_lane_alu_w8` | miter + full enumeration (2^20) | `checked`, `exhaustive` |
//! | P2 | `gate/ingotg1/decoder` | `ig1_decoder` | miter + full enumeration (2^9) | `checked`, `exhaustive` |
//! | P3 | `gate/ingotg1/top/lane{k}-step`, k = 0..3 | `tt_um_ingot_g1_lane{k}`: a cut of the REAL chip (front + lane k) | miter | `checked` |
//! | P4 | `gate/ingotg1/top/lane{k}-mask`, k = 0..3 | the same four cuts | miter | `checked` |
//! | P6b | `gate/ingotg1/lead/decode` | `ig1_lead`, decode piece | miter + full enumeration (2^20) | `checked`, `exhaustive` |
//! | P6b | `gate/ingotg1/lead/f-counter` | `ig1_lead`, f piece | miter + full enumeration (2^11) | `checked`, `exhaustive` |
//! | P6b | `gate/ingotg1/lead/strobes` | `ig1_lead`, strobe piece | miter + full enumeration (2^8) | `checked`, `exhaustive` |
//! | P8 | `gate/ingotg1/top/reset` | `tt_um_ingot_g1` (229 flops) | reset claim | `checked` |
//! | P8 | `gate/ingotg1/top/reset-pins` | the chip with every flop tied to 0 | miter + full enumeration (2^19) | `checked`, `exhaustive` |
//! | P5 | `gate/ingotg1/top/lane{i}-noninterference`, i = 0..3 | the two-copy product of the real chip | miter | `checked` |
//! | P7 | `gate/ingotg1/top/budget` | a cut of the real chip: `h` to `rom_addr`, `start`, `dload`, next `h` | miter + full enumeration (2^10) | `checked`, `exhaustive` |
//! | P5s | `gate/ingotg1/top/display-b{b}`, b = 0..5 | a cut of the real chip: the select of colour bit b | miter + full enumeration (2^6) | `checked`, `exhaustive` |
//! | P5s | `gate/ingotg1/structural/noninterference` | the flat chip | cone-of-influence traversal, in `receipts/structure.txt` | `structural` |
//! | P7 | `gate/ingotg1/structural/budget` | the cut above | structure, B1 and B2, in `receipts/structure.txt` | `structural` |
//! | P6d | `gate/ingotg1/top/pin-timing` | the whole chip | 841,600-clock simulation, in `receipts/structure.txt` | `tested` |
//!
//! P10 (hostile ROM) is a test, not a receipt row: `tests/hostile.rs`, rung `tested`. P9 is
//! G1-12, and the timing brick's own rows (P6a, P6c) are `brick-proofs`'s. The last three rows
//! are not engine rows, so the manifest reader (`ca-assurance-report`) has no kind for them:
//! they are the lines of `receipts/structure.txt`, written by `gen-structure` and compared by
//! `check-structure`.
//!
//! P3 and P4 are made on four cuts of the real chip, `build_top(4, 8)` (see [`blocks`] and
//! [`top_spec`]); the hand-wired harness `ig1_pipe` is not a receipt row.
//!
//! Every row also carries the engine's own sabotage control: a one-edit mutation of the netlist
//! that the same pipeline must report SAT, with a model that replays (`control sat`). The
//! **named** sabotages of GPU00 section 7.2 are in [`sabotage`] and run by `tests/sabotage.rs`.
//!
//! Nothing here says more than `checked` or `exhaustive`.

#![forbid(unsafe_code)]

pub mod alu_spec;
pub mod blocks;
pub mod budget;
pub mod cli;
pub mod cutnet;
pub mod decoder_spec;
pub mod display;
pub mod evidence;
pub mod flatedit;
pub mod lead_spec;
pub mod mask_spec;
pub mod noninterference;
pub mod pipe_spec;
pub mod reset_spec;
pub mod sabotage;
pub mod structure;
pub mod timing_spec;
pub mod top_spec;

use hw_proof::{Claim, Failure, Generated, Job, Limits};

pub use blocks::Blocks;

/// The chip name of the receipts (`gate/ingotg1/...`).
pub const CHIP: &str = "ingotg1";
/// P1: the lane ALU.
pub const ALU_ID: &str = "gate/ingotg1/lane-alu";
/// P2: the shader decoder.
pub const DECODER_ID: &str = "gate/ingotg1/decoder";
/// P3 on lane `k` of the real chip: one clock of the decoded lane against `lane_step`.
pub fn lane_step_id(k: usize) -> String {
    format!("gate/ingotg1/top/lane{k}-step")
}
/// P4 on lane `k` of the real chip: the mask semantics M1 to M4.
pub fn lane_mask_id(k: usize) -> String {
    format!("gate/ingotg1/top/lane{k}-mask")
}
/// The claim id the named lane faults of [`sabotage::pipe_with`] are run under. It is in no
/// receipt: the harness `ig1_pipe` is not the chip (see [`blocks`]).
pub const PIPE_STEP_ID: &str = "gate/ingotg1/harness/lane-step";
/// As [`PIPE_STEP_ID`], for the mask rules.
pub const PIPE_MASK_ID: &str = "gate/ingotg1/harness/lane-mask";
/// P6b: the combinational decode of `ig1_lead`.
pub const LEAD_DECODE_ID: &str = "gate/ingotg1/lead/decode";
/// P6b: the frame counter of `ig1_lead`.
pub const LEAD_F_ID: &str = "gate/ingotg1/lead/f-counter";
/// P6b: the strobe registers and the hold synchroniser of `ig1_lead`.
pub const LEAD_STROBES_ID: &str = "gate/ingotg1/lead/strobes";
/// P8: reset of the whole chip.
pub const TOP_RESET_ID: &str = "gate/ingotg1/top/reset";
/// P8: the pins of the reset image.
pub const TOP_PINS_ID: &str = "gate/ingotg1/top/reset-pins";

/// The budgets of both receipts: the route budget with `enum_bits` 24. The largest enumeration
/// is 2^20 patterns (the lane ALU and the lead decode); every other enumerated block is smaller.
/// The lane cuts (91 AIG bits each) are above it and gets the miter row only.
pub fn limits() -> Limits {
    Limits {
        enum_bits: 24,
        ..Limits::default()
    }
}

/// The specifications the claims run.
#[derive(Clone, Debug)]
pub struct Specs {
    /// P1.
    pub alu: alu_spec::AluSpec,
    /// P2.
    pub decoder: decoder_spec::DecoderSpec,
    /// P3 on the four lane cuts of the real chip.
    pub lane: Vec<top_spec::LaneOnTop<pipe_spec::LaneStepSpec>>,
    /// P4 on the four lane cuts of the real chip.
    pub mask: Vec<top_spec::LaneOnTop<mask_spec::MaskSpec>>,
    /// P6b decode.
    pub lead_decode: lead_spec::LeadDecodeSpec,
    /// P6b f counter.
    pub fcnt: lead_spec::FcntSpec,
    /// P6b strobes.
    pub strobes: lead_spec::StrobeSpec,
    /// P8 pins.
    pub pins: reset_spec::PinsSpec,
    /// P5: `diff` is zero, one per held lane.
    pub ni: Vec<noninterference::NiSpec>,
    /// P7: B1 on the budget cut.
    pub budget: budget::BudgetSpec,
    /// P5s (c): the display mux of each colour bit.
    pub display: Vec<display::DisplaySpec>,
}

impl Specs {
    /// The specifications for these netlists (the layouts are read off them).
    pub fn new(blocks: &Blocks) -> Result<Specs, String> {
        let mut lane = Vec::new();
        let mut mask = Vec::new();
        for lc in &blocks.lanes {
            let n = lc.cut.net.flops.len();
            let step = pipe_spec::LaneStepSpec::new(lc.layout.clone(), n);
            let rules = mask_spec::MaskSpec::new(lc.layout.clone(), n);
            lane.push(top_spec::LaneOnTop::new(step, lc.k, &lc.cut.net)?);
            mask.push(top_spec::LaneOnTop::new(rules, lc.k, &lc.cut.net)?);
        }
        Ok(Specs {
            alu: alu_spec::AluSpec,
            decoder: decoder_spec::DecoderSpec,
            lane,
            mask,
            lead_decode: lead_spec::LeadDecodeSpec,
            fcnt: lead_spec::FcntSpec::new(&blocks.lead.fcnt.net)?,
            strobes: lead_spec::StrobeSpec::new(&blocks.lead)?,
            pins: reset_spec::PinsSpec,
            ni: blocks
                .ni
                .iter()
                .map(|m| noninterference::NiSpec {
                    width: m.compared.len(),
                })
                .collect(),
            budget: budget::BudgetSpec::new(&blocks.budget.net)?,
            display: blocks
                .display
                .iter()
                .map(|c| display::DisplaySpec::new(&c.net))
                .collect::<Result<_, _>>()?,
        })
    }
}

/// The jobs of `receipts/blocks.txt`, in receipt order.
pub fn block_jobs<'a>(blocks: &'a Blocks, specs: &'a Specs) -> Vec<Job<'a>> {
    vec![
        Job {
            claim: Claim::comb(ALU_ID, include_str!("alu_spec.rs"), &specs.alu)
                .with_native(alu_spec::alu_native),
            net: &blocks.alu,
        },
        Job {
            claim: Claim::comb(DECODER_ID, include_str!("decoder_spec.rs"), &specs.decoder)
                .with_native(decoder_spec::decoder_native),
            net: &blocks.decoder,
        },
        Job {
            claim: Claim::comb(
                LEAD_DECODE_ID,
                include_str!("lead_spec.rs"),
                &specs.lead_decode,
            )
            .with_native(lead_spec::lead_native),
            net: &blocks.lead.decode.net,
        },
        Job {
            claim: Claim::step(LEAD_F_ID, include_str!("lead_spec.rs"), &specs.fcnt)
                .with_native(lead_spec::fcnt_native(specs.fcnt)),
            net: &blocks.lead.fcnt.net,
        },
        Job {
            claim: Claim::step(
                LEAD_STROBES_ID,
                include_str!("lead_spec.rs"),
                &specs.strobes,
            )
            .with_native(lead_spec::strobe_native(specs.strobes)),
            net: &blocks.lead.strobes.net,
        },
    ]
}

/// The jobs of `receipts/top.txt`: reset of the whole chip, the pins of its reset image, and
/// P3 and P4 on the four lane cuts of the chip.
pub fn top_jobs<'a>(blocks: &'a Blocks, specs: &'a Specs) -> Vec<Job<'a>> {
    let mut jobs = vec![
        Job {
            claim: Claim::reset(
                TOP_RESET_ID,
                include_str!("reset_spec.rs"),
                &reset_spec::TOP_RST_N,
                &reset_spec::zero_init(blocks.top.flops.len()),
            ),
            net: &blocks.top,
        },
        Job {
            claim: Claim::comb(TOP_PINS_ID, include_str!("reset_spec.rs"), &specs.pins)
                .with_native(reset_spec::pins_native),
            net: &blocks.top_pins,
        },
    ];
    // P3 and P4, on a cut of the real chip, once per lane. The spec digest covers the three
    // sources the statement is made of (the wrapper, the inner specification and the decode
    // function it takes `x` and `y` from) and the lane number, so lane k's row says which lane.
    for (k, lc) in blocks.lanes.iter().enumerate() {
        let source = |inner: &str| {
            format!(
                "{}{inner}{}// lane {k}\n",
                include_str!("top_spec.rs"),
                include_str!("lead_spec.rs")
            )
        };
        jobs.push(Job {
            claim: Claim::step(
                &lane_step_id(k),
                &source(include_str!("pipe_spec.rs")),
                &specs.lane[k],
            ),
            net: &lc.cut.net,
        });
        jobs.push(Job {
            claim: Claim::step(
                &lane_mask_id(k),
                &source(include_str!("mask_spec.rs")),
                &specs.mask[k],
            ),
            net: &lc.cut.net,
        });
    }
    // P5, on the product of two copies of the chip, once per held lane.
    for (k, m) in blocks.ni.iter().enumerate() {
        jobs.push(Job {
            claim: Claim::comb(
                &noninterference::ni_id(k),
                &format!("{}// lane {k}\n", include_str!("noninterference.rs")),
                &specs.ni[k],
            ),
            net: &m.net,
        });
    }
    // P7: B1 on the chip's counter, and P5s (c): the display mux of every colour bit.
    jobs.push(Job {
        claim: Claim::comb(budget::BUDGET_ID, include_str!("budget.rs"), &specs.budget)
            .with_native(budget::budget_native(&specs.budget)),
        net: &blocks.budget.net,
    });
    for (b, c) in blocks.display.iter().enumerate() {
        jobs.push(Job {
            claim: Claim::comb(
                &display::display_id(b),
                include_str!("display.rs"),
                &specs.display[b],
            )
            .with_native(display::display_native(&specs.display[b])),
            net: &c.net,
        });
    }
    jobs
}

/// Which receipt a command is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Receipt {
    /// `receipts/blocks.txt`: P1, P2 and P6b.
    Blocks,
    /// `receipts/top.txt`: P8, P3 and P4 on the real chip.
    Top,
}

/// The jobs of a receipt.
pub fn jobs<'a>(which: Receipt, blocks: &'a Blocks, specs: &'a Specs) -> Vec<Job<'a>> {
    match which {
        Receipt::Blocks => block_jobs(blocks, specs),
        Receipt::Top => top_jobs(blocks, specs),
    }
}

/// Run every claim of a receipt and render it (the engine's `gen`, route budget).
pub fn generate(which: Receipt, blocks: &Blocks, specs: &Specs) -> Result<Generated, Failure> {
    hw_proof::gen(CHIP, &limits(), &jobs(which, blocks, specs))
}

/// Compare a receipt text that was already generated with `committed`, byte for byte (the
/// comparison half of [`check_bytes`], so a test can tamper with the committed bytes many ways
/// against **one** generation).
pub fn compare_receipt(generated: &str, committed: &[u8]) -> Result<(), Failure> {
    let Ok(text) = std::str::from_utf8(committed) else {
        return Err(not_utf8());
    };
    hw_proof::compare(text, generated)
}

/// Regenerate a receipt and compare with `committed` byte for byte: the engine's own
/// [`hw_proof::check`]. A committed text that is not UTF-8 is refused first (`HW09`).
pub fn check_bytes(
    which: Receipt,
    blocks: &Blocks,
    specs: &Specs,
    committed: &[u8],
) -> Result<Generated, Failure> {
    let Ok(text) = std::str::from_utf8(committed) else {
        return Err(not_utf8());
    };
    hw_proof::check(CHIP, &limits(), &jobs(which, blocks, specs), text)
}

fn not_utf8() -> Failure {
    Failure::finding(
        hw_proof::Code::Hw09,
        "the committed receipt is not UTF-8 text, so it cannot be the receipt this program writes",
    )
}
