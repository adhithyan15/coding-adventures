//! # Mutation adequacy and vacuity of the Ingot-4 claim set (VER18 7.6, #22224)
//!
//! `gen` and `check` say what each claim proves **of the design**. This module asks what the
//! claims, taken together, would notice **in a broken design**. Every single-site mutant of
//! every netlist (`hw_proof::mutants`) is run against the claims of its netlist; the receipt
//! `receipts/mutation.txt` records, per netlist, how many mutants there are, how many were killed
//! and by which claim and method, and every mutant that survived with the reason it is
//! equivalent. A survivor with no reason is a **gap** and fails the run.
//!
//! ```text
//!   Blocks (11 netlists) + Cpus (W = 8, 12)
//!        |   for each: the claims that run on it, in receipt order  (jobs / cpu::jobs_at)
//!        v
//!   hw_proof::mutants(net)  --stride/offset sample-->  judge_mutant(...)   one after the other
//!        |                                              (tier 1 concrete, tier 2 SAT, justify)
//!        v
//!   TargetReport (one per netlist)  +  vacuity rows  -->  receipts/mutation.txt
//! ```
//!
//! ## The claim set of each netlist
//!
//! | Netlist | Claims, in the order the receipt lists them |
//! |---|---|
//! | each block | its step or comb claim, its `reset` claim, its invariant and under-invariant claims, if it has them |
//! | each CPU | the invariant, the second-form reset, the refinement, the first-form reset of every flop, and `dbg` (run on the netlist with its state cut) |
//!
//! ## What is claimed, and what is not
//!
//! * A **kill** is a counterexample that replays on the cycle model (`hw-proof` `adequacy`).
//! * An **equivalent** carries its form and its rung: `dead`, `sat-equal` and `inv-equal` are
//!   `checked` (structural or DRAT-checked), `exhaustive` is `exhaustive`; **`abs-equal` is a
//!   sample** (a seeded lockstep run from the reset image) and `tested`, and the label of any
//!   row that has one says so. `inv-equal` leans on an invariant of the claim set, asserted as
//!   `Inv(s) OR Rst(i)`, and names it with the digest of the predicate that was asserted.
//! * The CPU offers two invariants to `inv-equal`, tried in order: the stack-pointer invariant of
//!   `cpu.txt` and the frame invariant of `cpu-frame.txt` (which also pins the instruction
//!   register to a first byte whenever `phase` is 1). The frame claim compares `IR`, so the CPU
//!   has no don't-care flop and the audit does not offer the sampled lockstep to the CPU: a
//!   mutant that no claim kills and no checked comparison justifies is a gap, not a sample.
//! * Nothing here says the design is correct. It says how blind the claims are to a single
//!   wrong gate.

use crate::cpu::{self, inv_id, CpuSpecs, Cpus};
use crate::cpu_dbg::{dbg_claim, dbg_cut, dbg_id};
use crate::cpu_frame::{self, FrameSpecs};
use crate::cpu_spec::{CpuParts, CPU_RST, MACHINE_SRC};
use crate::{jobs, limits as block_limits, Blocks, Specs, CHIP};
use coding_adventures_sha256::sha256_hex;
use hnl_flat::FlatNetlist;
use hw_proof::labels::{
    is_full_mutation_label, label_token, mutation_label, LABEL_MUTATION, LABEL_MUTATION_TESTED,
    LABEL_VACUITY,
};
use hw_proof::{
    apply_mutant, mutants, Claim, ClaimDetector, Detector, Full, JustifyCtx, Limits, MutantResult,
    Quick, Refinement, TargetReport,
};
use std::fmt::Write as _;

/// The full receipt, relative to the program directory.
pub const RECEIPT_FULL: &str = "receipts/mutation.txt";
/// The sampled receipt that every build regenerates.
pub const RECEIPT_SAMPLE: &str = "receipts/mutation-sample.txt";
/// The sample keeps every `SAMPLE_STRIDE`-th mutant of each netlist's list.
pub const SAMPLE_STRIDE: usize = 16;
/// Clocks of the random walk behind the `inv-walk` vacuity check.
pub const WALK_CLOCKS: usize = 4_096;
/// The fewest distinct states the invariant walk of a netlist of this chip must visit: an eighth
/// of the clocks walked. Chosen from the observed values of the run with the deliberate resets
/// (4038 of 4096 clocks for the CPUs, 2921 and 2891 for the W = 8 and 12 stacks, 1248 for the
/// smallest, the depth-3 stack model): the floor is under half of the smallest, so a netlist that
/// halts or sticks (the CPU visited 247 before the walk reset an idle machine) fails it, and a
/// different seed does not.
pub const WALK_FLOOR: usize = WALK_CLOCKS / 8;

/// Which mutants a receipt covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    /// Every `stride`-th mutant (1 is all of them).
    pub stride: usize,
    /// Starting at this offset into each netlist's list.
    pub offset: usize,
}

impl Mode {
    /// Every mutant.
    pub const FULL: Mode = Mode {
        stride: 1,
        offset: 0,
    };
    /// The seeded sample of every build.
    pub const SAMPLE: Mode = Mode {
        stride: SAMPLE_STRIDE,
        offset: 0,
    };

    /// The word of the receipt header.
    pub fn word(self) -> &'static str {
        if self.stride == 1 {
            "full"
        } else {
            "sample"
        }
    }

    /// The default receipt of this mode.
    pub fn default_receipt(self) -> &'static str {
        if self.stride == 1 {
            RECEIPT_FULL
        } else {
            RECEIPT_SAMPLE
        }
    }
}

/// The groups a claim names, for the output-dependence check (VER18 7.6.4).
struct Dep {
    /// The id of the claim: looked up by id in the target's detectors, never by position.
    claim: String,
    /// Output ports whose bits the claim compares.
    ports: Vec<String>,
    /// Flops whose `D` (next-state bit) the claim compares.
    flops: Vec<usize>,
    /// The name of the flop group in the row (`next-state`, or `reset-image` for a reset claim).
    flop_group: &'static str,
}

/// A netlist and the claims that run on it.
struct Target<'a> {
    name: String,
    net: &'a FlatNetlist,
    dets: Vec<ClaimDetector<'a>>,
    limits: Limits,
    /// The invariant claims `inv-equal` may lean on, with their ids, in the order they are tried.
    invs: Vec<(Claim<'a>, String)>,
    deps: Vec<Dep>,
}

/// The CPU specifications the audit borrows: the boundary claims (`cpu.txt`) and the first-byte
/// frame claims (`cpu-frame.txt`), each with its refinements.
struct Cx<'a> {
    cspecs: &'a CpuSpecs,
    refs: &'a [Refinement<'a>; 2],
    frame: &'a FrameSpecs,
    frefs: &'a [Refinement<'a>; 2],
}

/// Build the owned CPU specifications and run `f` on a [`Cx`] over them.
fn with_cx<R>(cpus: &Cpus, f: impl FnOnce(&Cx<'_>) -> R) -> Result<R, String> {
    let cspecs = CpuSpecs::new(cpus)?;
    let frame = FrameSpecs::new([&cspecs.w8, &cspecs.w12])?;
    let refs = cspecs.refinements();
    let frefs = frame.refinements([&cspecs.w8, &cspecs.w12]);
    Ok(f(&Cx {
        cspecs: &cspecs,
        refs: &refs,
        frame: &frame,
        frefs: &frefs,
    }))
}

/// Everything the audit needs to build its targets.
struct World<'a> {
    blocks: &'a Blocks,
    cpus: &'a Cpus,
}

fn all_ports(net: &FlatNetlist) -> Vec<String> {
    net.outputs.iter().map(|p| p.name.clone()).collect()
}

fn build_targets<'a>(w: &'a World<'a>, specs: &'a Specs, cx: &'a Cx<'a>) -> Vec<Target<'a>> {
    let blocks = w.blocks;
    let (cspecs, refs) = (cx.cspecs, cx.refs);
    let nets: [(&str, &FlatNetlist); 11] = [
        ("gate/ingot4/alu", &blocks.alu),
        ("gate/ingot4/decoder", &blocks.decoder),
        ("gate/ingot4/jcn-condition", &blocks.jcn),
        ("gate/ingot4/pc-w8", &blocks.pc8),
        ("gate/ingot4/pc-w12", &blocks.pc12),
        ("gate/ingot4/acc-cy", &blocks.acc),
        ("gate/ingot4/stack-w8", &blocks.stack8),
        ("gate/ingot4/stack-w12", &blocks.stack12),
        ("gate/ingot4/model/stack-d3-w3", &blocks.stack3),
        ("gate/ingot4/regfile-16x4", &blocks.regs),
        ("gate/ingot4/model/regfile-4x1", &blocks.regs4x1),
    ];
    let mut all: Vec<Option<hw_proof::Job<'a>>> =
        jobs(blocks, specs).into_iter().map(Some).collect();
    let mut out: Vec<Target<'a>> = Vec::new();
    for (name, net) in nets {
        let mut dets = Vec::new();
        for slot in all.iter_mut() {
            if slot.as_ref().is_some_and(|j| std::ptr::eq(j.net, net)) {
                if let Some(j) = slot.take() {
                    dets.push(ClaimDetector::new(j.claim, block_limits()));
                }
            }
        }
        let deps = dets
            .iter()
            .filter_map(|d| match d.kind() {
                hw_proof::Kind::Comb => Some(Dep {
                    claim: d.id().to_string(),
                    ports: all_ports(net),
                    flops: Vec::new(),
                    flop_group: "next-state",
                }),
                hw_proof::Kind::Step => Some(Dep {
                    claim: d.id().to_string(),
                    ports: all_ports(net),
                    flops: (0..net.flops.len()).collect(),
                    flop_group: "next-state",
                }),
                hw_proof::Kind::Reset => Some(Dep {
                    claim: d.id().to_string(),
                    ports: Vec::new(),
                    flops: (0..net.flops.len()).collect(),
                    flop_group: "reset-image",
                }),
                _ => None,
            })
            .collect();
        out.push(Target {
            name: name.to_string(),
            net,
            dets,
            limits: block_limits(),
            invs: Vec::new(),
            deps,
        });
    }
    for (k, width) in cpu::WIDTHS.into_iter().enumerate() {
        let (net, parts, dbg_spec, cut) = if width == 8 {
            (&w.cpus.w8, &cspecs.w8, &cspecs.dbg8, &w.cpus.dbg8)
        } else {
            (&w.cpus.w12, &cspecs.w12, &cspecs.dbg12, &w.cpus.dbg12)
        };
        let mut dets: Vec<ClaimDetector<'a>> = Vec::new();
        for j in cpu::jobs_at(width, net, (cut, dbg_spec), parts, &refs[k]) {
            if std::ptr::eq(j.net, net) {
                dets.push(ClaimDetector::new(j.claim, cpu::limits()));
            }
        }
        dets.push(
            ClaimDetector::new(dbg_claim(width, dbg_spec), cpu::limits())
                .on_prepared(Box::new(dbg_cut)),
        );
        // The first-byte frame claims come last: a mutant is credited to one of them only when
        // no earlier claim kills it.
        let fw = if width == 8 {
            &cx.frame.w8
        } else {
            &cx.frame.w12
        };
        for j in cpu_frame::jobs_at(width, net, fw, &cx.frefs[k]) {
            dets.push(ClaimDetector::new(j.claim, cpu_frame::limits()));
        }
        let layout_ir: Vec<usize> = parts.layout.ir.clone();
        let observed_flops: Vec<usize> = (0..net.flops.len())
            .filter(|f| !layout_ir.contains(f))
            .collect();
        let all_flops: Vec<usize> = (0..net.flops.len()).collect();
        let pins = || {
            ["rom_addr", "cy", "halted", "phase"]
                .map(String::from)
                .to_vec()
        };
        let deps = vec![
            Dep {
                claim: dbg_id(width),
                ports: vec!["dbg".to_string()],
                flops: Vec::new(),
                flop_group: "next-state",
            },
            Dep {
                // The refinement observes the fetch address, the carry, `halted` and `phase`
                // and compares every flop of the abstraction (all but `IR`).
                claim: cpu::refine_id(width),
                ports: pins(),
                flops: observed_flops.clone(),
                flop_group: "next-state",
            },
            Dep {
                // The frame claim observes the same pins and compares every flop, `IR` and the
                // phase flop included.
                claim: cpu_frame::frame_id(width),
                ports: pins(),
                flops: all_flops.clone(),
                flop_group: "next-state",
            },
            Dep {
                // The reset claims: one clock with `rst` leaves the reset image; a flop tied to
                // the wrong constant must show in it.
                claim: cpu::reset_all_id(width),
                ports: Vec::new(),
                flops: all_flops.clone(),
                flop_group: "reset-image",
            },
            Dep {
                claim: cpu::reset_id(width),
                ports: Vec::new(),
                flops: observed_flops,
                flop_group: "reset-image",
            },
            Dep {
                claim: cpu_frame::frame_reset_id(width),
                ports: Vec::new(),
                flops: all_flops,
                flop_group: "reset-image",
            },
        ];
        out.push(Target {
            name: cpu::cpu_id(width),
            net,
            dets,
            limits: cpu::limits(),
            // The weaker invariant first: the first one under which a mutant is equal is cited.
            invs: vec![
                (cpu_inv_claim(width, parts), inv_id(width)),
                (
                    cpu_frame::inv_claim(width, fw),
                    cpu_frame::frame_inv_id(width),
                ),
            ],
            deps,
        });
    }
    out
}

/// The CPU's invariant claim (the one `cpu::jobs_at` builds), for `inv-equal` and the lockstep
/// run's reset predicate.
fn cpu_inv_claim<'a>(w: usize, parts: &'a CpuParts) -> Claim<'a> {
    Claim::invariant(&inv_id(w), MACHINE_SRC, &CPU_RST)
        .with_predicate(&parts.ptr)
        .into()
}

/// What a survivor of `t` may lean on: its invariants, and no sampled lockstep (no netlist of
/// this chip has a don't-care flop any more, so a survivor that the checked forms cannot
/// justify is a gap, never a sample).
fn context<'c, 'a>(invs: &'c [(&'c Claim<'a>, &'c str)]) -> JustifyCtx<'c, 'a> {
    JustifyCtx {
        invs,
        lockstep: None,
    }
}

/// The identity of an HNLF value.
fn identity_of(net: &FlatNetlist) -> Result<String, String> {
    let bytes = hnl_flat::write(net).map_err(|e| format!("a netlist is not valid HNLF: {e}"))?;
    Ok(hnl_flat::identity(&bytes))
}

/// Run the mutation audit, one mutant after the other, in the stable order of 7.6.1.
///
/// The work is a pure function of the netlists and the claims; it uses one thread, so the
/// program asks for no thread capability. (A parallel version measured about 4x faster on four
/// cores; it is not used because the capability declaration of this program is unchanged by
/// this slice.)
pub fn run_audit(blocks: &Blocks, cpus: &Cpus, mode: Mode) -> Result<Vec<TargetReport>, String> {
    run_audit_totals(blocks, cpus, mode).map(|(r, _)| r)
}

/// The reports of a run and the size of each target's whole mutant list.
pub type Audited = (Vec<TargetReport>, Vec<(String, usize)>);

/// [`run_audit`], and for each target the number of mutants of its **whole** list (what a full
/// run covers, whatever the mode): `check-mutation --sample` compares it with the full receipt.
pub fn run_audit_totals(blocks: &Blocks, cpus: &Cpus, mode: Mode) -> Result<Audited, String> {
    let world = World { blocks, cpus };
    let specs = Specs::default();
    with_cx(cpus, |cx| -> Result<_, String> {
        let targets = build_targets(&world, &specs, cx);
        let mut reports = Vec::new();
        let mut totals = Vec::new();
        for target in &targets {
            let whole = mutants(target.net);
            totals.push((target.name.clone(), whole.len()));
            let list = hw_proof::sample(&whole, mode.stride, mode.offset);
            let cone = hw_proof::mutate::cone_cells(target.net);
            let dets: Vec<&dyn Detector> = target.dets.iter().map(|d| d as &dyn Detector).collect();
            let invs: Vec<(&Claim<'_>, &str)> =
                target.invs.iter().map(|(c, id)| (c, id.as_str())).collect();
            let ctx = context(&invs);
            let results: Vec<MutantResult> = list
                .iter()
                .map(|m| hw_proof::judge_mutant(target.net, m, &cone, &dets, &ctx, &target.limits))
                .collect();
            reports.push(TargetReport {
                target: target.name.clone(),
                module: target.net.top.clone(),
                netlist: identity_of(target.net)?,
                cells: target.net.cells.len(),
                flops: target.net.flops.len(),
                claims: target.dets.iter().map(|d| d.id().to_string()).collect(),
                specs: target
                    .dets
                    .iter()
                    .map(|d| {
                        d.spec_digest(target.net)
                            .map_err(|e| format!("{}: spec digest: {e}", d.id()))
                    })
                    .collect::<Result<Vec<_>, String>>()?,
                results,
            });
        }
        Ok((reports, totals))
    })?
}

/// One output-dependence row: how many bits of a group the claim notices being cut loose.
struct DepRow {
    claim: String,
    group: String,
    bits: usize,
    depends: usize,
    both: usize,
    unknown: usize,
}

fn kills(d: &ClaimDetector<'_>, mutant: &FlatNetlist) -> Result<bool, String> {
    match d.quick(mutant) {
        Quick::Killed(_) => Ok(true),
        Quick::Holds => Ok(false),
        Quick::Failed(e) => Err(e),
        Quick::Inconclusive => match d.full(mutant) {
            Full::Killed => Ok(true),
            Full::Holds => Ok(false),
            Full::Unknown(e) => Err(e),
        },
    }
}

/// For each claim and each group it names, tie every bit to 0 and to 1 on the original netlist:
/// the claim must fail for at least one constant (VER18 7.6.4, `output-dependence`).
fn dependence(t: &Target<'_>) -> Vec<DepRow> {
    let all = mutants(t.net);
    let mut rows = Vec::new();
    for dep in &t.deps {
        let Some(d) = t.dets.iter().find(|d| d.id() == dep.claim) else {
            // A dependence row names a claim by id; one the target does not run is a failure.
            rows.push(DepRow {
                claim: dep.claim.clone(),
                group: "missing-claim".to_string(),
                bits: 0,
                depends: 0,
                both: 0,
                unknown: 0,
            });
            continue;
        };
        // (group name, mutant-id prefix, number of bits)
        let mut groups: Vec<(String, Vec<&hw_proof::Mutant>)> = Vec::new();
        for port in &dep.ports {
            let prefix = format!("o{port}[");
            let ms: Vec<&hw_proof::Mutant> = all
                .iter()
                .filter(|m| m.is_tie() && m.id.starts_with(&prefix))
                .collect();
            groups.push((format!("port:{port}"), ms));
        }
        if !dep.flops.is_empty() {
            // The next-state group ties a flop's `D` to a constant. The reset-image group drops a
            // flop's reset (or set) pin instead: tying `D` cannot show in the image of a reset
            // clock, because the reset overrides it.
            let reset_group = dep.flop_group == "reset-image";
            let ms: Vec<&hw_proof::Mutant> = all
                .iter()
                .filter(|m| {
                    dep.flops.iter().any(|k| {
                        if reset_group {
                            m.id == format!("f{k}/drop-reset") || m.id == format!("f{k}/drop-set")
                        } else {
                            m.is_tie() && m.id.starts_with(&format!("f{k}/const"))
                        }
                    })
                })
                .collect();
            groups.push((dep.flop_group.to_string(), ms));
        }
        for (group, ms) in groups {
            // Bits: the mutants come in pairs (const0, const1) per bit, or one of the two when
            // the bit already is that constant.
            let mut per_bit: std::collections::BTreeMap<String, (bool, bool, bool)> =
                std::collections::BTreeMap::new();
            for m in ms {
                let bit =
                    m.id.rsplit_once('/')
                        .map_or(m.id.as_str(), |x| x.0)
                        .to_string();
                let e = per_bit.entry(bit).or_insert((false, false, false));
                match apply_mutant(t.net, m).map(|n| kills(d, &n)) {
                    Some(Ok(true)) => {
                        if e.0 {
                            e.1 = true;
                        }
                        e.0 = true;
                    }
                    Some(Ok(false)) => {}
                    _ => e.2 = true,
                }
            }
            rows.push(DepRow {
                claim: d.id().to_string(),
                group,
                bits: per_bit.len(),
                depends: per_bit.values().filter(|b| b.0).count(),
                both: per_bit.values().filter(|b| b.1).count(),
                unknown: per_bit.values().filter(|b| b.2).count(),
            });
        }
    }
    rows
}

fn yes(b: Option<bool>) -> &'static str {
    match b {
        Some(true) => "yes",
        Some(false) => "NO",
        None => "-",
    }
}

/// The vacuity rows of every claim that has a constraint, start set or named outputs.
fn vacuity_rows(
    w: &World<'_>,
    specs: &Specs,
    cx: &Cx<'_>,
    out: &mut String,
    ok: &mut bool,
) -> Result<(), String> {
    let label = label_token(LABEL_VACUITY);
    let (cspecs, refs) = (cx.cspecs, cx.refs);
    let targets = build_targets(w, specs, cx);
    // 1. Invariant and reset claims of the blocks: from the same job list `gen` runs.
    for j in jobs(w.blocks, specs) {
        let net = j.net;
        let id = j.claim.id().to_string();
        let kind = j.claim.kind();
        if matches!(kind, hw_proof::Kind::Invariant) {
            let v =
                hw_proof::invariant_vacuity(&j.claim, net, &block_limits(), WALK_CLOCKS, 0xC0DE)
                    .map_err(|e| format!("{id}: {e}"))?;
            *ok &= v.passes_with_floor(WALK_FLOOR);
            let _ = writeln!(
                out,
                "vacuity inv {id} satisfiable {} falsifiable {} rst {} reset-image {} walk {} distinct {} resets {} skipped {} violations {} verdict {} label {label}",
                yes(v.satisfiable),
                yes(v.falsifiable),
                yes(v.rst_satisfiable),
                yes(v.reset_image_holds),
                v.walk_clocks,
                v.walk_distinct,
                v.walk_resets,
                v.walk_skipped,
                v.walk_violations,
                if v.passes_with_floor(WALK_FLOOR) { "pass" } else { "FAIL" },
            );
        } else if matches!(kind, hw_proof::Kind::Reset) {
            let v = hw_proof::invariant_vacuity(&j.claim, net, &block_limits(), 0, 1)
                .map_err(|e| format!("{id}: {e}"))?;
            *ok &= v.passes();
            let _ = writeln!(
                out,
                "vacuity rst {id} rst {} verdict {} label {label}",
                yes(v.rst_satisfiable),
                if v.passes() { "pass" } else { "FAIL" },
            );
        }
    }
    // 2. The CPU: the invariants, the reset claims and the start sets of the refinements, of the
    //    boundary claims and of the first-byte frame claims.
    for (k, width) in cpu::WIDTHS.into_iter().enumerate() {
        let (net, parts, fw) = if width == 8 {
            (&w.cpus.w8, &cspecs.w8, &cx.frame.w8)
        } else {
            (&w.cpus.w12, &cspecs.w12, &cx.frame.w12)
        };
        let mut all = cpu::jobs_at(
            width,
            net,
            (
                if width == 8 {
                    &w.cpus.dbg8
                } else {
                    &w.cpus.dbg12
                },
                if width == 8 {
                    &cspecs.dbg8
                } else {
                    &cspecs.dbg12
                },
            ),
            parts,
            &refs[k],
        );
        all.extend(cpu_frame::jobs_at(width, net, fw, &cx.frefs[k]));
        for j in all {
            if !std::ptr::eq(j.net, net) {
                continue;
            }
            let id = j.claim.id().to_string();
            match j.claim.kind() {
                hw_proof::Kind::Invariant => {
                    let v = hw_proof::invariant_vacuity(
                        &j.claim,
                        net,
                        &cpu::limits(),
                        WALK_CLOCKS,
                        0xC0DE,
                    )
                    .map_err(|e| format!("{id}: {e}"))?;
                    *ok &= v.passes_with_floor(WALK_FLOOR);
                    let _ = writeln!(
                        out,
                        "vacuity inv {id} satisfiable {} falsifiable {} rst {} reset-image {} walk {} distinct {} resets {} skipped {} violations {} verdict {} label {label}",
                        yes(v.satisfiable),
                        yes(v.falsifiable),
                        yes(v.rst_satisfiable),
                        yes(v.reset_image_holds),
                        v.walk_clocks,
                        v.walk_distinct,
                        v.walk_resets,
                        v.walk_skipped,
                        v.walk_violations,
                        if v.passes_with_floor(WALK_FLOOR) { "pass" } else { "FAIL" },
                    );
                }
                hw_proof::Kind::Refine | hw_proof::Kind::ResetSecondForm => {
                    let ws = hw_proof::start_set(&j.claim, net, &cpu_frame::limits())
                        .map_err(|e| format!("{id}: {e}"))?;
                    let pass = ws.iter().all(|(_, s)| *s);
                    *ok &= pass;
                    let list: Vec<String> = ws
                        .iter()
                        .map(|(n, s)| format!("{n}={}", if *s { "yes" } else { "NO" }))
                        .collect();
                    let _ = writeln!(
                        out,
                        "vacuity start-set {id} witnesses {} verdict {} label {label}",
                        list.join(","),
                        if pass { "pass" } else { "FAIL" },
                    );
                }
                hw_proof::Kind::Reset => {
                    let v = hw_proof::invariant_vacuity(&j.claim, net, &cpu::limits(), 0, 1)
                        .map_err(|e| format!("{id}: {e}"))?;
                    *ok &= v.passes();
                    let _ = writeln!(
                        out,
                        "vacuity rst {id} rst {} verdict {} label {label}",
                        yes(v.rst_satisfiable),
                        if v.passes() { "pass" } else { "FAIL" },
                    );
                }
                _ => {}
            }
        }
    }
    // 3. Output dependence, per claim and group.
    for t in &targets {
        for r in dependence(t) {
            // A group with no bits tested says nothing: it fails (a claim that names no bit of
            // the group it is listed for is not shown to depend on anything).
            let pass = r.bits > 0 && r.depends == r.bits && r.unknown == 0;
            *ok &= pass;
            let _ = writeln!(
                out,
                "vacuity dependence {} group {} bits {} depends {} both-polarities {} unknown {} verdict {} label {label}",
                r.claim,
                r.group,
                r.bits,
                r.depends,
                r.both,
                r.unknown,
                if pass { "pass" } else { "FAIL" },
            );
        }
    }
    Ok(())
}

/// What a run produced.
pub struct Audit {
    /// The receipt text.
    pub text: String,
    /// Every target has no gap and no unknown, and every vacuity row passes.
    pub ok: bool,
    /// The per-target reports, for the caller's summary.
    pub reports: Vec<TargetReport>,
    /// The size of each target's whole mutant list, for the sample-versus-full cross-check.
    pub totals: Vec<(String, usize)>,
}

/// Run the audit and render the receipt.
pub fn audit(mode: Mode) -> Result<Audit, String> {
    let blocks = Blocks::build()?;
    let cpus = Cpus::build()?;
    let (reports, totals) = run_audit_totals(&blocks, &cpus, mode)?;
    let mut text = String::new();
    let _ = writeln!(text, "hw-adequacy 1");
    let _ = writeln!(text, "chip {CHIP}");
    let _ = writeln!(text, "spec VER18-7.6");
    let _ = writeln!(
        text,
        "mode {} stride {} offset {} walk-clocks {WALK_CLOCKS}",
        mode.word(),
        mode.stride,
        mode.offset
    );
    let mut ok = true;
    for r in &reports {
        let c = r.counts();
        ok &= c.gaps == 0 && c.unknown == 0 && c.killed + c.equivalent == c.mutants;
        text.push_str(&r.render(&mutation_label(mode.stride, r.all_checked())));
    }
    let specs = Specs::default();
    let world = World {
        blocks: &blocks,
        cpus: &cpus,
    };
    with_cx(&cpus, |cx| {
        vacuity_rows(&world, &specs, cx, &mut text, &mut ok)
    })??;
    let _ = writeln!(text, "end {}", sha256_hex(text.as_bytes()));
    Ok(Audit {
        text,
        ok,
        reports,
        totals,
    })
}

/// The lines of `text` that start with `word `.
fn lines_of<'t>(text: &'t str, word: &str) -> Vec<&'t str> {
    let p = format!("{word} ");
    text.lines().filter(|l| l.starts_with(&p)).collect()
}

/// The `mutation` line of `target`.
fn mutation_line<'t>(text: &'t str, target: &str) -> Option<&'t str> {
    lines_of(text, "mutation")
        .into_iter()
        .find(|l| l.split(' ').nth(1) == Some(target))
}

/// What BUILD re-derives from the committed **full** receipt, given a fresh sample run
/// (`check-mutation --sample`, VER18 7.6.5): for every target of the sample,
///
/// * the full receipt has the same `netlist`, `cells`, `flops` and `claims`, so it was written
///   for these netlists and these claim sets;
/// * its `mutants` equals the size of the netlist's whole mutant list **as derived now**, and
///   `killed + equivalent` accounts for all of them, with `gaps 0 unknown 0`;
/// * every `equivalent` line of the sample (the same form, rung and detail, including the
///   digest of the invariant it leaned on) is present in the full receipt;
///
/// and the full receipt's vacuity section is **byte-equal** to the fresh one. The full table
/// itself (every mutant) is not re-derived here: that is `cargo run --release -- check-mutation`.
pub fn cross_check(sample: &str, full: &str, totals: &[(String, usize)]) -> Result<(), String> {
    if !full
        .lines()
        .any(|l| l.starts_with("mode full stride 1 offset 0 "))
    {
        return Err("the full receipt does not say `mode full stride 1 offset 0`".to_string());
    }
    for line in lines_of(sample, "mutation") {
        let target = line
            .split(' ')
            .nth(1)
            .ok_or("a mutation line has no target")?;
        let f = mutation_line(full, target)
            .ok_or_else(|| format!("the full receipt has no mutation line for {target}"))?;
        for key in ["module", "netlist", "cells", "flops", "claims"] {
            if field(line, key) != field(f, key) {
                return Err(format!(
                    "the full receipt differs from the sample on {key} of {target}: the full receipt is stale"
                ));
            }
        }
        let whole = totals
            .iter()
            .find(|(t, _)| t == target)
            .map(|(_, n)| *n)
            .ok_or_else(|| format!("no mutant count for {target}"))?;
        let num = |k: &str| -> Result<usize, String> {
            field(f, k)
                .and_then(|v| v.parse().ok())
                .ok_or_else(|| format!("the full mutation line of {target} lacks {k}"))
        };
        if num("mutants")? != whole {
            return Err(format!(
                "the full receipt covers {} mutants of {target}, the netlist has {whole}: the full receipt is stale",
                num("mutants")?
            ));
        }
        if num("killed")? + num("equivalent")? != whole || num("gaps")? != 0 || num("unknown")? != 0
        {
            return Err(format!(
                "the full receipt of {target} does not account for every mutant, or has a gap or an unknown"
            ));
        }
    }
    let full_equiv: std::collections::BTreeSet<&str> =
        lines_of(full, "equivalent").into_iter().collect();
    for l in lines_of(sample, "equivalent") {
        if !full_equiv.contains(l) {
            return Err(format!(
                "the sample's equivalent `{}` is not in the full receipt (a different form, rung, detail or digest)",
                l.chars().take(160).collect::<String>()
            ));
        }
    }
    if lines_of(sample, "vacuity") != lines_of(full, "vacuity") {
        return Err(
            "the vacuity section of the full receipt is not byte-equal to the one just derived"
                .to_string(),
        );
    }
    Ok(())
}

/// The schema name of the adequacy manifest.
pub const SCHEMA: &str = "hw-adequacy-v1";
/// The manifest, relative to the program directory.
pub const DEFAULT_MANIFEST: &str = "evidence/hw-adequacy.json";

/// The catalogue ids a mutation or vacuity row still rests on: the object is the netlist, the
/// cell semantics are the Boolean functions, and the encoder, the checker, the flattening and
/// the shared pipeline are trusted (VER18 9.3, all open).
const ASSUMPTIONS: [&str; 6] = [
    "gate.model.is-netlist",
    "gate.primitives.correct",
    "tcb.bitblast.encoding-correct",
    "tcb.drat.checker-correct",
    "tcb.hnl.from-netlist-correct",
    "tcb.hw-proof.control-faithful",
];

/// The value after `key` in a receipt line.
fn field<'t>(line: &'t str, key: &str) -> Option<&'t str> {
    let mut it = line.split(' ');
    while let Some(t) = it.next() {
        if t == key {
            return it.next();
        }
    }
    None
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The adequacy manifest, a pure function of the receipt text: one row per `mutation` line
/// and per `vacuity` line. It runs nothing; `check-mutation` is what makes the receipt true.
///
/// Rungs: a `mutation` row is `checked` when its label says every equivalent is structural,
/// exhaustive or DRAT-checked and `tested` when some equivalent is a sample; a `vacuity` row is
/// `tested` (its SAT parts are checked, its walk is a sample, and the row is a statement about
/// the claim, not about the design). The manifest does not feed `ca-assurance-report` yet: that
/// reader is strict about the two block receipts, and teaching it a second kind of receipt is a
/// separate change.
pub fn evidence_text(file: &str, receipt: &str) -> Result<String, String> {
    // Only a complete receipt is translated: a full run, whole and self-consistent, with no gap,
    // no unknown mutant and no failed vacuity row. A sample receipt, a truncated one or one with
    // a finding is refused here, so the manifest cannot rest on less than the whole audit.
    if !receipt
        .lines()
        .any(|l| l.starts_with("mode full stride 1 offset 0 "))
    {
        return Err("the receipt is not a full run (`mode full stride 1 offset 0`)".to_string());
    }
    let (body, end) = receipt
        .strip_suffix('\n')
        .and_then(|t| t.rsplit_once('\n'))
        .map(|(b, l)| (format!("{b}\n"), l.to_string()))
        .ok_or("the receipt has no end line")?;
    let digest = end
        .strip_prefix("end ")
        .ok_or("the last line is not `end <digest>`")?;
    if digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        || digest != sha256_hex(body.as_bytes())
    {
        return Err("the end digest does not match the receipt".to_string());
    }
    if receipt.lines().any(|l| l.contains(" verdict FAIL")) {
        return Err("the receipt has a vacuity row that failed".to_string());
    }
    let mut rows: Vec<String> = Vec::new();
    for line in receipt.lines() {
        let word = line.split(' ').next().unwrap_or("");
        let assumptions = ASSUMPTIONS
            .iter()
            .map(|a| json_str(a))
            .collect::<Vec<_>>()
            .join(", ");
        match word {
            "mutation" => {
                let target = line
                    .split(' ')
                    .nth(1)
                    .ok_or("a mutation line has no target")?;
                let get = |k: &str| field(line, k).ok_or(format!("mutation line lacks {k}"));
                let label = get("label")?;
                if get("gaps")? != "0" || get("unknown")? != "0" {
                    return Err(format!("{target} has a gap or an unknown mutant"));
                }
                if !is_full_mutation_label(label) {
                    return Err(format!(
                        "{target} carries a label that is not the full-run label (a sample?)"
                    ));
                }
                let rung = if label == label_token(LABEL_MUTATION) {
                    "checked"
                } else if label == label_token(LABEL_MUTATION_TESTED) {
                    "tested"
                } else {
                    return Err(format!("unknown mutation label on {target}"));
                };
                rows.push(format!(
                    "    {{\"id\": {}, \"symbol\": {}, \"kind\": \"mutation-adequacy\", \"method\": \"mutation\", \"rung\": \"{rung}\", \"mutants\": {}, \"killed\": {}, \"equivalent\": {}, \"unknown\": {}, \"gaps\": {}, \"table\": {}, \"label\": {}, \"assumptions\": [{assumptions}]}}",
                    json_str(&format!("{target}/mutation")),
                    json_str(get("module")?),
                    get("mutants")?,
                    get("killed")?,
                    get("equivalent")?,
                    get("unknown")?,
                    get("gaps")?,
                    json_str(get("table")?),
                    json_str(label),
                ));
            }
            "vacuity" => {
                let check = line
                    .split(' ')
                    .nth(1)
                    .ok_or("a vacuity line has no check")?;
                let claim = line
                    .split(' ')
                    .nth(2)
                    .ok_or("a vacuity line has no claim")?;
                let group = field(line, "group").map(|g| format!("/{}", g.replace(':', "-")));
                let verdict = field(line, "verdict").ok_or("a vacuity line has no verdict")?;
                let label = field(line, "label").ok_or("a vacuity line has no label")?;
                rows.push(format!(
                    "    {{\"id\": {}, \"kind\": \"vacuity\", \"method\": \"vacuity-{check}\", \"rung\": \"tested\", \"verdict\": {}, \"label\": {}, \"assumptions\": [{assumptions}]}}",
                    json_str(&format!("{claim}/vacuity-{check}{}", group.unwrap_or_default())),
                    json_str(verdict),
                    json_str(label),
                ));
            }
            _ => {}
        }
    }
    if rows.is_empty() {
        return Err("the receipt has no mutation or vacuity line".to_string());
    }
    Ok(format!(
        "{{\n  \"schema\": {},\n  \"chip\": {},\n  \"receipt\": {{\"file\": {}, \"sha256\": {}}},\n  \"rows\": [\n{}\n  ]\n}}\n",
        json_str(SCHEMA),
        json_str(CHIP),
        json_str(file),
        json_str(&sha256_hex(receipt.as_bytes())),
        rows.join(",\n"),
    ))
}
