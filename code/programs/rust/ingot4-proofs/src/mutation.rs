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
//!   hw_proof::mutants(net)  --stride/offset sample-->  judge_mutant(...)   on every thread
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
//! * An **equivalent** carries its form: `dead`, `exhaustive`, `sat-equal`, `inv-equal` are
//!   structural, exhaustive or DRAT-checked; **`abs-equal` is a sample** (a seeded lockstep run
//!   from the reset image) plus the claim set's own statement that the mutant refines the ISA
//!   model: it is `tested`, and the label of any row that has one says so.
//! * The CPU's `IR` flops are the don't-care state of the refinement: a mutant whose only
//!   observable difference is in them is `abs-equal` (module `cpu_spec`: IR is read only in
//!   fetch phase 1, and every two-byte opcode has bit 7 clear).
//! * Nothing here says the design is correct. It says how blind the claims are to a single
//!   wrong gate.

use crate::cpu::{self, inv_id, CpuSpecs, Cpus};
use crate::cpu_dbg::{dbg_claim, dbg_cut};
use crate::cpu_frame::{self, FrameSpecs};
use crate::cpu_spec::{CpuParts, CPU_RST, MACHINE_SRC};
use crate::{jobs, limits as block_limits, Blocks, Specs, CHIP};
use coding_adventures_sha256::sha256_hex;
use hnl_flat::FlatNetlist;
use hw_proof::labels::{label_token, LABEL_MUTATION, LABEL_MUTATION_TESTED, LABEL_VACUITY};
use hw_proof::{
    apply_mutant, mutants, Claim, ClaimDetector, Detector, Full, JustifyCtx, Limits, LockstepCfg,
    MutantResult, Quick, Refinement, TargetReport,
};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// The full receipt, relative to the program directory.
pub const RECEIPT_FULL: &str = "receipts/mutation.txt";
/// The sampled receipt that every build regenerates.
pub const RECEIPT_SAMPLE: &str = "receipts/mutation-sample.txt";
/// The sample keeps every `SAMPLE_STRIDE`-th mutant of each netlist's list.
pub const SAMPLE_STRIDE: usize = 16;
/// Clocks of the lockstep run behind an `abs-equal` justification.
pub const LOCKSTEP_CLOCKS: usize = 20_000;
/// Clocks of the random walk behind the `inv-walk` vacuity check.
pub const WALK_CLOCKS: usize = 4_096;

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
    /// Index into the target's detectors.
    det: usize,
    /// Output ports whose bits the claim compares.
    ports: Vec<String>,
    /// Flops whose `D` (next-state bit) the claim compares.
    flops: Vec<usize>,
}

/// A netlist and the claims that run on it.
struct Target<'a> {
    name: String,
    net: &'a FlatNetlist,
    dets: Vec<ClaimDetector<'a>>,
    limits: Limits,
    /// The invariant claim `inv-equal` may lean on, with its id.
    inv: Option<(Claim<'a>, String)>,
    /// The flops that are the don't-care state of the claim set (the CPU's `IR`).
    dont_care: Vec<usize>,
    /// The lockstep run is available (a claim with a reset predicate exists).
    lockstep: bool,
    deps: Vec<Dep>,
}

/// The CPU specifications a thread borrows: the boundary claims (`cpu.txt`) and the first-byte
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

/// Everything a thread needs to build its targets.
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
            .enumerate()
            .filter_map(|(k, d)| match d.kind() {
                hw_proof::Kind::Comb => Some(Dep {
                    det: k,
                    ports: all_ports(net),
                    flops: Vec::new(),
                }),
                hw_proof::Kind::Step => Some(Dep {
                    det: k,
                    ports: all_ports(net),
                    flops: (0..net.flops.len()).collect(),
                }),
                _ => None,
            })
            .collect();
        out.push(Target {
            name: name.to_string(),
            net,
            dets,
            limits: block_limits(),
            inv: None,
            dont_care: Vec::new(),
            lockstep: false,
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
        let refine_at = dets.len().saturating_sub(2);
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
        let frame_from = dets.len();
        for j in cpu_frame::jobs_at(width, net, fw, &cx.frefs[k]) {
            dets.push(ClaimDetector::new(j.claim, cpu::limits()));
        }
        let frame_at = dets.len() - 1;
        let layout_ir: Vec<usize> = parts.layout.ir.clone();
        let observed_flops: Vec<usize> = (0..net.flops.len())
            .filter(|f| !layout_ir.contains(f))
            .collect();
        let _ = frame_from;
        let deps = vec![
            Dep {
                det: frame_at - 3,
                ports: vec!["dbg".to_string()],
                flops: Vec::new(),
            },
            Dep {
                // The refinement observes the fetch address, the carry, `halted` and `phase`
                // and compares every flop of the abstraction (all but `IR`).
                det: refine_at,
                ports: ["rom_addr", "cy", "halted", "phase"]
                    .map(String::from)
                    .to_vec(),
                flops: observed_flops,
            },
            Dep {
                // The frame claim observes the same pins and compares every flop, `IR` and the
                // phase flop included.
                det: frame_at,
                ports: ["rom_addr", "cy", "halted", "phase"]
                    .map(String::from)
                    .to_vec(),
                flops: (0..net.flops.len()).collect(),
            },
        ];
        out.push(Target {
            name: cpu::cpu_id(width),
            net,
            dets,
            limits: cpu::limits(),
            inv: Some((cpu_inv_claim(width, parts), inv_id(width))),
            dont_care: layout_ir,
            lockstep: true,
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

fn context<'c, 'a>(t: &'c Target<'a>) -> JustifyCtx<'c, 'a> {
    JustifyCtx {
        inv: t.inv.as_ref().map(|(c, id)| (c, id.as_str())),
        lockstep: t
            .inv
            .as_ref()
            .filter(|_| t.lockstep)
            .map(|(c, _)| LockstepCfg {
                rst: c,
                dont_care: &t.dont_care,
                clocks: LOCKSTEP_CLOCKS,
                seed: 0x1A60_74D5,
            }),
    }
}

/// The identity of an HNLF value.
fn identity_of(net: &FlatNetlist) -> Result<String, String> {
    let bytes = hnl_flat::write(net).map_err(|e| format!("a netlist is not valid HNLF: {e}"))?;
    Ok(hnl_flat::identity(&bytes))
}

/// Run the mutation audit on `threads` threads. The result does not depend on the thread count.
pub fn run_audit(
    blocks: &Blocks,
    cpus: &Cpus,
    mode: Mode,
    threads: usize,
) -> Result<Vec<TargetReport>, String> {
    const CHUNK: usize = 8;
    let world = World { blocks, cpus };
    // The lists are pure functions of the netlists: the main thread builds them once.
    let probe_specs = Specs::default();
    type Info = (String, String, usize, usize, Vec<String>, String);
    let (lists, cones, infos): (Vec<Vec<hw_proof::Mutant>>, Vec<Vec<bool>>, Vec<Info>) =
        with_cx(cpus, |cx| -> Result<_, String> {
            let probe = build_targets(&world, &probe_specs, cx);
            let lists = probe
                .iter()
                .map(|t| hw_proof::sample(&mutants(t.net), mode.stride, mode.offset))
                .collect();
            let cones = probe
                .iter()
                .map(|t| hw_proof::mutate::cone_cells(t.net))
                .collect();
            let infos = probe
                .iter()
                .map(|t| {
                    Ok((
                        t.name.clone(),
                        t.net.top.clone(),
                        t.net.cells.len(),
                        t.net.flops.len(),
                        t.dets.iter().map(|d| d.id().to_string()).collect(),
                        identity_of(t.net)?,
                    ))
                })
                .collect::<Result<Vec<Info>, String>>()?;
            Ok((lists, cones, infos))
        })??;

    let total_chunks: Vec<usize> = lists.iter().map(|l| l.len().div_ceil(CHUNK)).collect();
    let n_chunks: usize = total_chunks.iter().sum();
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Vec<Option<MutantResult>>>> = lists
        .iter()
        .map(|l| Mutex::new(vec![None; l.len()]))
        .collect();
    let failed: Mutex<Option<String>> = Mutex::new(None);

    std::thread::scope(|scope| {
        for _ in 0..threads.max(1) {
            scope.spawn(|| {
                let specs = Specs::default();
                let run = with_cx(cpus, |cx| {
                    let targets = build_targets(&world, &specs, cx);
                    loop {
                        let c = next.fetch_add(1, Ordering::SeqCst);
                        if c >= n_chunks {
                            return;
                        }
                        // Which target, which chunk of it.
                        let (mut t, mut rest) = (0usize, c);
                        while rest >= total_chunks[t] {
                            rest -= total_chunks[t];
                            t += 1;
                        }
                        let target = &targets[t];
                        let dets: Vec<&dyn Detector> =
                            target.dets.iter().map(|d| d as &dyn Detector).collect();
                        let ctx = context(target);
                        let from = rest * CHUNK;
                        let to = (from + CHUNK).min(lists[t].len());
                        for (k, mutant) in lists[t].iter().enumerate().take(to).skip(from) {
                            let r = hw_proof::judge_mutant(
                                target.net,
                                mutant,
                                &cones[t],
                                &dets,
                                &ctx,
                                &target.limits,
                            );
                            slots[t].lock().unwrap_or_else(|p| p.into_inner())[k] = Some(r);
                        }
                    }
                });
                if let Err(e) = run {
                    *failed.lock().unwrap_or_else(|p| p.into_inner()) = Some(e);
                }
            });
        }
    });
    if let Some(e) = failed.into_inner().unwrap_or_else(|p| p.into_inner()) {
        return Err(e);
    }
    let mut reports = Vec::new();
    for (t, (name, module, cells, flops, claims, netlist)) in infos.into_iter().enumerate() {
        let results: Vec<MutantResult> = slots[t]
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .map(|r| r.clone().ok_or_else(|| "a mutant was not run".to_string()))
            .collect::<Result<_, String>>()?;
        reports.push(TargetReport {
            target: name,
            module,
            netlist,
            cells,
            flops,
            claims,
            results,
        });
    }
    Ok(reports)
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
        let d = &t.dets[dep.det];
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
            let ms: Vec<&hw_proof::Mutant> = all
                .iter()
                .filter(|m| {
                    m.is_tie()
                        && dep
                            .flops
                            .iter()
                            .any(|k| m.id.starts_with(&format!("f{k}/const")))
                })
                .collect();
            groups.push(("next-state".to_string(), ms));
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
            *ok &= v.passes();
            let _ = writeln!(
                out,
                "vacuity inv {id} satisfiable {} falsifiable {} rst {} reset-image {} walk {} distinct {} violations {} verdict {} label {label}",
                yes(v.satisfiable),
                yes(v.falsifiable),
                yes(v.rst_satisfiable),
                yes(v.reset_image_holds),
                v.walk_clocks,
                v.walk_distinct,
                v.walk_violations,
                if v.passes() { "pass" } else { "FAIL" },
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
                    *ok &= v.passes();
                    let _ = writeln!(
                        out,
                        "vacuity inv {id} satisfiable {} falsifiable {} rst {} reset-image {} walk {} distinct {} violations {} verdict {} label {label}",
                        yes(v.satisfiable),
                        yes(v.falsifiable),
                        yes(v.rst_satisfiable),
                        yes(v.reset_image_holds),
                        v.walk_clocks,
                        v.walk_distinct,
                        v.walk_violations,
                        if v.passes() { "pass" } else { "FAIL" },
                    );
                }
                hw_proof::Kind::Refine | hw_proof::Kind::ResetSecondForm => {
                    let ws = hw_proof::start_set(&j.claim, net, &cpu::limits())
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
            let pass = r.depends == r.bits && r.unknown == 0;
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
}

/// Run the audit and render the receipt.
pub fn audit(mode: Mode, threads: usize) -> Result<Audit, String> {
    let blocks = Blocks::build()?;
    let cpus = Cpus::build()?;
    let reports = run_audit(&blocks, &cpus, mode, threads)?;
    let mut text = String::new();
    let _ = writeln!(text, "hw-adequacy 1");
    let _ = writeln!(text, "chip {CHIP}");
    let _ = writeln!(text, "spec VER18-7.6");
    let _ = writeln!(
        text,
        "mode {} stride {} offset {} lockstep-clocks {LOCKSTEP_CLOCKS} walk-clocks {WALK_CLOCKS}",
        mode.word(),
        mode.stride,
        mode.offset
    );
    let mut ok = true;
    for r in &reports {
        let c = r.counts();
        ok &= c.gaps == 0 && c.unknown == 0 && c.killed + c.equivalent == c.mutants;
        let label = if r.all_checked() {
            LABEL_MUTATION
        } else {
            LABEL_MUTATION_TESTED
        };
        text.push_str(&r.render(label));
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
    Ok(Audit { text, ok, reports })
}

/// The number of threads: the machine's, at most 8.
pub fn default_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(8))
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
