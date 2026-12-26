//! # The plan for one design: every file, every expectation
//!
//! [`plan`] turns a corpus [`Entry`] into everything the votes need, computed
//! **from the writer's current output**:
//!
//! ```text
//!   Entry --write_verilog--> verilog   (the file under vote)
//!         --gold_verilog---> gold      (the independent model)
//!         --trace::build ---> steps --testbench--> tb
//!         --mutate(verilog)-> mutants  (negative controls)
//!         --strict_async----> accepted / refused (checked in Rust, no tool)
//! ```
//!
//! It also fixes **which votes apply** and what outcome each may have, so the
//! tool-free `check` can say precisely what a committed record must contain.
//!
//! ## The votes
//!
//! | Id | Spec 11 item | Tool |
//! |---|---|---|
//! | `yosys_equiv` | 1, 2 | Yosys: `proc; flatten; async2sync`, then `equiv_make`, `equiv_simple`, `equiv_induct`, `equiv_status -assert` against the gold model |
//! | `yosys_structure` | 3 | Yosys: flop count and types, no `$dlatch` / `$aldff` / `$sr`, one `Complex async reset` warning per `DFF_RS`, `check -assert` |
//! | `yosys_mutants` | (control) | the same equivalence must reject every mutant |
//! | `icarus_sim` | 5 | Icarus event simulation against `Machine` (or, for `glitch`, the *expected disagreement*) |
//! | `verilator_lint` | 6 | `--lint-only -Wall`, nothing but the two documented warnings |
//! | `verilator_x_initial_edge` | 6 | time-zero designs under Verilator with and without `--x-initial-edge` |
//! | `sky130_postmap` | 7 | Yosys `dfflibmap` + `abc` with the sky130 liberty, then equivalence |
//! | `strict_async` | 5 (refusal) | Rust only: the writer's own option, rerun by `check` |

use hnl_flat::{identity, write, FlatNetlist, FlopKind, Machine};
use hnl_verilog::{write_verilog, write_verilog_with, VerilogError, WriteOptions};

use crate::corpus::Entry;
use crate::gold::gold_verilog;
use crate::mutants::mutate;
use crate::tb::{check_count, testbench, xedge_testbench, TbOptions};
use crate::trace::build;

pub const YOSYS_EQUIV: &str = "yosys_equiv";
pub const YOSYS_STRUCTURE: &str = "yosys_structure";
pub const YOSYS_MUTANTS: &str = "yosys_mutants";
pub const ICARUS_SIM: &str = "icarus_sim";
pub const VERILATOR_LINT: &str = "verilator_lint";
pub const VERILATOR_X_EDGE: &str = "verilator_x_initial_edge";
pub const SKY130: &str = "sky130_postmap";

/// Designs whose every cell is read, so a text mutant cannot hide in dead
/// logic (see `mutants`).
const MUTANT_DESIGNS: [&str; 6] = [
    "all_cells",
    "all_flops",
    "dir_dff_r",
    "dir_dff_s",
    "dir_dff_rs",
    "dir_vec_clk",
];

/// What `strict_async` says about a design.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Strict {
    Accepted,
    /// The writer's error text (kinds and numbers only).
    Refused(String),
}

impl Strict {
    /// The record spelling.
    pub fn text(&self) -> String {
        match self {
            Strict::Accepted => "accepted".to_string(),
            Strict::Refused(why) => format!("refused: {why}"),
        }
    }
}

/// How the Icarus vote treats a design.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IcarusMode {
    /// Run; the writer's module must match the reference at every check.
    Match { checks: usize },
    /// Run; the spec expects the writer's module to disagree with the reference
    /// at least once: `pass` if it does, `not-reproduced` if this simulator
    /// schedules the cone without a pulse
    /// (the hazard example).
    Disagree { checks: usize },
    /// Not run; why.
    Skipped(String),
}

/// Expected counts for the structure vote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    pub flops: usize,
    pub dff: usize,
    pub adff: usize,
    pub dffsr: usize,
    /// Output bits (one `$equiv` cell per bit) plus flops (one each).
    pub equiv_cells: usize,
}

/// Everything about one design.
pub struct Plan {
    pub name: String,
    pub role: &'static str,
    pub hnlf_identity: String,
    pub verilog: String,
    pub gold: String,
    pub tb: String,
    /// The Verilator time-zero testbench (time-zero designs only).
    pub xedge_tb: Option<String>,
    /// What `--x-initial-edge` must print: `Machine`'s outputs for all-zero
    /// inputs from state 0, MSB first.
    pub xedge_expect: String,
    pub mutants: Vec<(String, String)>,
    pub strict: Strict,
    pub icarus: IcarusMode,
    pub counts: Counts,
    pub time_zero: bool,
    pub expect_disagree: bool,
}

fn counts(net: &FlatNetlist) -> Counts {
    let n = |k: FlopKind| net.flops.iter().filter(|f| f.kind == k).count();
    Counts {
        flops: net.flops.len(),
        dff: n(FlopKind::Dff),
        adff: n(FlopKind::DffR) + n(FlopKind::DffS),
        dffsr: n(FlopKind::DffRs),
        equiv_cells: net.output_bits() as usize + net.flops.len(),
    }
}

/// Build the plan for one corpus entry.
pub fn plan(e: &Entry) -> Result<Plan, String> {
    let net = &e.net;
    let verilog = write_verilog(net).map_err(|err| format!("{}: write_verilog: {err}", e.name))?;
    let hnlf = write(net).map_err(|err| format!("{}: hnlf write: {err}", e.name))?;
    let strict_opts = WriteOptions {
        strict_async: true,
        ..WriteOptions::default()
    };
    let strict = match write_verilog_with(net, &strict_opts) {
        Ok(s) => {
            if s != verilog {
                return Err(format!("{}: strict output differs from default", e.name));
            }
            Strict::Accepted
        }
        Err(err @ VerilogError::AsyncNotHazardFree { .. }) => Strict::Refused(err.to_string()),
        Err(err) => return Err(format!("{}: strict write: {err}", e.name)),
    };
    // An entry may bring its own gold model, written from something other than the netlist.
    let gold = match &e.gold {
        Some(g) => g.clone(),
        None => gold_verilog(net).map_err(|err| format!("{}: {err}", e.name))?,
    };
    let steps = build(net, &e.events).map_err(|err| format!("{}: trace: {err}", e.name))?;
    let tb = testbench(net, &steps, TbOptions { poke: e.poke });
    let checks = check_count(&steps);
    let xedge_tb = e.time_zero.then(|| xedge_testbench(net));
    let xedge_expect = {
        let m = Machine::new(net).map_err(|err| format!("{}: machine: {err}", e.name))?;
        let o = m
            .outputs(&vec![false; net.input_bits() as usize])
            .map_err(|err| format!("{}: machine: {err}", e.name))?;
        o.iter()
            .rev()
            .map(|&b| if b { '1' } else { '0' })
            .collect::<String>()
    };
    let icarus = if e.events.is_empty() {
        IcarusMode::Skipped("no stimulus".to_string())
    } else if e.expect_disagree {
        IcarusMode::Disagree { checks }
    } else if strict == Strict::Accepted {
        IcarusMode::Match { checks }
    } else {
        IcarusMode::Skipped(
            "strict_async refuses an R/S cone: hazard-prone, so an event simulation could differ from the zero-delay reference (spec 2.2)".to_string(),
        )
    };
    let mutants = if MUTANT_DESIGNS.contains(&e.name.as_str())
        || e.name.starts_with("rom_image_")
        || e.name == "reset_sync_s3"
        || e.name == "cbus4_mon_b4_d4"
        || e.name == "timer_w8_p4_c1_r1"
        || e.name == "clock_enable_div_w16"
    {
        mutate(&verilog)
    } else {
        Vec::new()
    };
    Ok(Plan {
        name: e.name.clone(),
        role: e.role,
        hnlf_identity: identity(&hnlf),
        verilog,
        gold,
        tb,
        xedge_tb,
        xedge_expect,
        mutants,
        strict,
        icarus,
        counts: counts(net),
        time_zero: e.time_zero,
        expect_disagree: e.expect_disagree,
    })
}

impl Plan {
    /// The votes a record of this design must contain.
    pub fn votes(&self) -> Vec<&'static str> {
        let mut v = vec![YOSYS_EQUIV, YOSYS_STRUCTURE];
        if !self.mutants.is_empty() {
            v.push(YOSYS_MUTANTS);
        }
        v.push(ICARUS_SIM);
        v.push(VERILATOR_LINT);
        if self.time_zero {
            v.push(VERILATOR_X_EDGE);
        }
        v.push(SKY130);
        v
    }

    /// The outcomes a record may carry for `vote`.  Everything must be
    /// `pass`, except: Icarus is `omitted` for a design it was not run on,
    /// and the sky130 vote may be `omitted` (with a reason) when the liberty
    /// file could not be obtained.
    pub fn allowed(&self, vote: &str) -> &'static [&'static str] {
        match vote {
            ICARUS_SIM if matches!(self.icarus, IcarusMode::Skipped(_)) => &["omitted"],
            ICARUS_SIM if matches!(self.icarus, IcarusMode::Disagree { .. }) => {
                &["pass", "not-reproduced"]
            }
            SKY130 => &["pass", "omitted"],
            _ => &["pass"],
        }
    }
}

/// The key=value lines the shell script sources for this design.
pub fn vars(p: &Plan) -> String {
    let mut s = String::new();
    let mut kv = |k: &str, v: String| s.push_str(&format!("{k}={v}\n"));
    kv("NAME", p.name.clone());
    kv("N_FLOPS", p.counts.flops.to_string());
    kv("N_DFF", p.counts.dff.to_string());
    kv("N_ADFF", p.counts.adff.to_string());
    kv("N_DFFSR", p.counts.dffsr.to_string());
    kv("N_EQUIV", p.counts.equiv_cells.to_string());
    kv(
        "MUTANTS",
        format!(
            "\"{}\"",
            p.mutants
                .iter()
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        ),
    );
    let (mode, checks) = match &p.icarus {
        IcarusMode::Match { checks } => ("match", *checks),
        IcarusMode::Disagree { checks } => ("disagree", *checks),
        IcarusMode::Skipped(_) => ("skip", 0),
    };
    kv("ICARUS", mode.to_string());
    kv("ICARUS_CHECKS", checks.to_string());
    kv("TIME_ZERO", u8::from(p.time_zero).to_string());
    kv("XEDGE_EXPECT", p.xedge_expect.clone());
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::corpus;

    fn find(name: &str) -> Plan {
        let c = corpus().unwrap();
        plan(c.iter().find(|e| e.name == name).unwrap()).unwrap()
    }

    #[test]
    fn glitch_is_refused_by_strict_and_expected_to_disagree() {
        let p = find("glitch");
        assert!(matches!(p.strict, Strict::Refused(ref w) if w.contains("pin R")));
        assert!(matches!(p.icarus, IcarusMode::Disagree { .. }));
        assert_eq!(p.allowed(ICARUS_SIM), ["pass", "not-reproduced"]);
    }

    #[test]
    fn counts_and_votes_of_all_flops() {
        let p = find("all_flops");
        assert_eq!(p.counts.flops, 23);
        assert_eq!(p.counts.dff + p.counts.adff + p.counts.dffsr, 23);
        assert_eq!(p.counts.dffsr, 12);
        assert!(p.votes().contains(&YOSYS_MUTANTS));
        assert!(!p.votes().contains(&VERILATOR_X_EDGE));
        assert_eq!(p.strict.text(), "accepted");
        assert!(!p.mutants.is_empty());
    }

    #[test]
    fn time_zero_designs_get_the_verilator_edge_vote() {
        let p = find("tz_s1");
        assert!(p.votes().contains(&VERILATOR_X_EDGE));
        assert!(vars(&p).contains("TIME_ZERO=1"));
        assert!(vars(&p).contains("ICARUS=match"));
        assert_eq!(p.xedge_expect, "1", "S tied to 1 forces q to 1");
        assert!(p.xedge_tb.is_some());
        assert_eq!(find("tz_r1").xedge_expect, "0");
        assert!(find("all_cells").xedge_tb.is_none());
    }

    #[test]
    fn a_refused_design_skips_icarus_with_a_reason() {
        let c = corpus().unwrap();
        let skipped: Vec<_> = c
            .iter()
            .filter(|e| e.name.starts_with("rand_"))
            .map(|e| plan(e).unwrap())
            .filter(|p| matches!(p.icarus, IcarusMode::Skipped(_)))
            .collect();
        assert!(
            !skipped.is_empty(),
            "some random design has a hazard-prone cone"
        );
        assert_eq!(skipped[0].allowed(ICARUS_SIM), ["omitted"]);
        assert!(vars(&skipped[0]).contains("ICARUS=skip"));
    }

    #[test]
    fn the_verilog_header_names_the_hnlf_identity() {
        let p = find("all_cells");
        let hex = p.hnlf_identity.trim_start_matches("hnlf-sha256:");
        assert!(p.verilog.lines().nth(1).unwrap().ends_with(hex));
    }
}
