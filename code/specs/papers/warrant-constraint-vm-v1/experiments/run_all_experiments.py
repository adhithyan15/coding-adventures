#!/usr/bin/env python3
"""Master reproducible benchmark harness for VER39 / Zenodo v1 (E1-E5).

Executes:
  - E1 (Anti-Hyrum shattering across 70 schedules & 3 defective caller classes)
  - E2 (Compile-time tsc + runtime frozen null-prototype capability-view slicing)
  - E3 (Downward 5-CWE mutant kill matrix + Rust `constraint-vm --release`
        UNSAT DRAT certification & mutant m4 SAT counterexample synthesis)
  - E4 (Compositional `warrant.cert` sub-millisecond verification speedup vs.
        full downward TS + Rust `constraint-vm` verification, plus 5 tamper controls)
  - E5 (Cross-language replay of the 4 exported `filesystem.warrant` DIMACS CNF
        obligations across all 5 in-repo first-party CDCL SAT engines:
        Rust `cdcl-sat`, TypeScript `sat-solver`, Go `sat-solver`,
        Python `sat-solver`, and Dart `sat-solver`).

Writes machine-readable `results.json` and human-readable `RESULTS.md` beside
this script.
"""

from __future__ import annotations

import json
import os
import platform
import re
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[4]
RUST_DIR = REPO_ROOT / "code/packages/rust"
TS_DIR = REPO_ROOT / "code/packages/typescript"
GO_SAT_DIR = REPO_ROOT / "code/packages/go/sat-solver"
PY_SAT_SRC = REPO_ROOT / "code/packages/python/sat-solver/src"
DART_SAT_DIR = REPO_ROOT / "code/packages/dart/sat-solver"


def run_checked(cmd: list[str], cwd: Path) -> str:
    res = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, check=False)
    if res.returncode != 0:
        raise RuntimeError(
            f"command {' '.join(cmd)} failed in {cwd} (rc={res.returncode}):\n"
            f"STDOUT:\n{res.stdout}\nSTDERR:\n{res.stderr}"
        )
    return res.stdout


def write_owned_probe(path: Path, text: str) -> None:
    """Create one scratch source exclusively, leaving any prior file intact."""
    source = path.open("x", encoding="utf-8")
    try:
        with source:
            source.write(text)
    except BaseException:
        path.unlink(missing_ok=True)
        raise


def run_rust_cvm_and_export_dimacs(cnf_dir: Path) -> dict:
    """Run transient release benchmark inside `constraint-engine` (which already
    depends directly on `constraint-core`, `constraint-instructions`, `cdcl-sat`,
    `bit-blaster`, and `drat-check`, touching zero Cargo.toml/Cargo.lock files)."""
    return _measure_rust_in_constraint_engine(cnf_dir)


def _measure_rust_in_constraint_engine(cnf_dir: Path) -> dict:
    examples_dir = RUST_DIR / "constraint-engine/examples"
    probe_rs = examples_dir / "_ver39_engine_probe.rs"
    ob_src = (RUST_DIR / "constraint-vm/tests/ver39_filesystem_obligations.rs").read_text("utf-8")
    model_names = (
        "OB1_QFBV_OVERWRITE_QUOTA_CONSERVATION",
        "OB2_QFBV_ROLLBACK_ATOMICITY",
        "OB3_QFBOOL_ERROR_CODE_EXCLUSIVITY",
        "MUTANT_M4_NAIVE_OVERWRITE_QUOTA",
    )
    model_literals = []
    for name in model_names:
        match = re.search(rf'^pub const {name}: &str = ".*?^";', ob_src, re.MULTILINE | re.DOTALL)
        if match is None:
            raise RuntimeError(f"missing bounded model literal {name}")
        model_literals.append(match.group())

    script = (
        "\n".join(model_literals)
        + r'''
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use bit_blaster::aig::Aig;
use bit_blaster::bv::{self, BitVec};
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::{parse_dimacs, write_dimacs, Cnf, SolveResult, Solver};
use constraint_engine::{Engine, SolverResult, UnsatCertificate};
use constraint_instructions::{parse_program, ConstraintInstr, Program};

fn run_engine(prog: &Program) -> (SolverResult, Option<UnsatCertificate>) {
    let mut eng = Engine::new();
    let mut last = (SolverResult::Unknown("none".into()), None);
    for instr in prog.instructions() {
        match instr {
            ConstraintInstr::SetLogic { logic } => eng.set_logic(*logic),
            ConstraintInstr::DeclareVar { name, sort } => eng.declare_var(name.clone(), sort.clone()),
            ConstraintInstr::Assert { pred } => eng.assert(pred.clone()),
            ConstraintInstr::CheckSat => last = eng.check_sat_certified(),
            _ => {}
        }
    }
    last
}

fn build_m4_dimacs() -> String {
    let mut aig = Aig::new();
    let used = BitVec::input(&mut aig, 16);
    let old_sz = BitVec::input(&mut aig, 16);
    let new_sz = BitVec::input(&mut aig, 16);
    let c10 = BitVec::constant(16, 10);
    let c8 = BitVec::constant(16, 8);
    let c1 = BitVec::constant(16, 1);

    let g1 = bv::ule(&mut aig, &used, &c10);
    let g2 = bv::uge(&mut aig, &old_sz, &c1);
    let g3 = bv::ule(&mut aig, &old_sz, &used);
    let g4 = bv::ule(&mut aig, &new_sz, &c8);
    let old_within_file_quota = bv::ule(&mut aig, &old_sz, &c8);
    let diff = bv::sub(&mut aig, &used, &old_sz);
    let comp_used = bv::add(&mut aig, &diff, &new_sz);
    let mut_used = bv::add(&mut aig, &used, &new_sz);
    let g5 = bv::ule(&mut aig, &comp_used, &c10);
    let g6 = bv::ugt(&mut aig, &mut_used, &c10);

    let all = aig.and_all(&[g1, g2, g3, g4, g5, g6, old_within_file_quota]);
    let mut cnf = Cnf::new(0);
    let mut t = Tseitin::new();
    t.assert_true(&aig, all, &mut cnf);
    write_dimacs(&cnf)
}

fn median(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    xs[xs.len() / 2]
}

fn main() {
    let out_dir = PathBuf::from(std::env::args().nth(1).expect("cnf_dir arg"));
    let obligations = [
        ("qfbv_overwrite_quota_conservation", OB1_QFBV_OVERWRITE_QUOTA_CONSERVATION, "unsat"),
        ("qfbv_rollback_atomicity", OB2_QFBV_ROLLBACK_ATOMICITY, "unsat"),
        ("qfbool_error_code_exclusivity", OB3_QFBOOL_ERROR_CODE_EXCLUSIVITY, "unsat"),
        ("mutant_m4_naive_overwrite_quota", MUTANT_M4_NAIVE_OVERWRITE_QUOTA, "sat"),
    ];

    let mut rows = Vec::new();
    for (id, src, expected) in obligations {
        let prog = parse_program(src).unwrap();
        let (warm_res, warm_cert) = run_engine(&prog);
        if expected == "unsat" {
            assert!(warm_res.is_unsat());
        } else {
            assert!(warm_res.is_sat());
        }

        let mut samples_ms = Vec::new();
        for _ in 0..21 {
            let t0 = Instant::now();
            let _ = run_engine(&prog);
            samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        }

        let cnf_text = if expected == "unsat" {
            warm_cert.as_ref().unwrap().dimacs_cnf.clone()
        } else {
            build_m4_dimacs()
        };
        let cnf_file = out_dir.join(format!("{id}.cnf"));
        fs::write(&cnf_file, &cnf_text).unwrap();

        let parsed_cnf = parse_dimacs(&cnf_text).unwrap();
        let mut rust_sat_samples = Vec::new();
        let mut rust_verdict = "";
        for _ in 0..21 {
            let t0 = Instant::now();
            let mut s = Solver::from_cnf(&parsed_cnf);
            rust_verdict = match s.solve() {
                SolveResult::Sat => "sat",
                SolveResult::Unsat => "unsat",
                SolveResult::Unknown => "unknown",
            };
            rust_sat_samples.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        assert_eq!(rust_verdict, expected);

        let (lemmas, drat_bytes, drat_verify_ms) = if expected == "unsat" {
            let cert = warm_cert.as_ref().unwrap();
            let mut d_samples = Vec::new();
            let mut lem = 0usize;
            for _ in 0..21 {
                let t0 = Instant::now();
                lem = cert.verify_lemma_counts().unwrap().0;
                d_samples.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            (lem, cert.drat_proof.len(), median(d_samples))
        } else {
            (0, 0, 0.0)
        };

        rows.push(format!(
            "{{\"id\":\"{id}\",\"expected\":\"{expected}\",\"vars\":{},\"clauses\":{},\"cvm_median_ms\":{:.4},\"drat_verify_median_ms\":{:.4},\"drat_lemmas\":{lemmas},\"drat_bytes\":{drat_bytes},\"rust_cdcl_median_ms\":{:.4},\"rust_verdict\":\"{rust_verdict}\"}}",
            parsed_cnf.num_vars,
            parsed_cnf.clauses.len(),
            median(samples_ms),
            drat_verify_ms,
            median(rust_sat_samples),
        ));
    }
    println!("[{}]", rows.join(","));
}
'''
    )
    made_dir = False
    owns_probe = False
    try:
        try:
            examples_dir.mkdir()
            made_dir = True
        except FileExistsError:
            pass
        write_owned_probe(probe_rs, script)
        owns_probe = True
        out = run_checked(
            [
                "cargo",
                "run",
                "--release",
                "-p",
                "constraint-engine",
                "--example",
                "_ver39_engine_probe",
                "--",
                str(cnf_dir),
            ],
            cwd=RUST_DIR,
        )
        lines = [l.strip() for l in out.splitlines() if l.strip().startswith("[")]
        return {"obligations": json.loads(lines[-1])}
    finally:
        if owns_probe:
            probe_rs.unlink(missing_ok=True)
        if made_dir:
            try:
                examples_dir.rmdir()
            except OSError:
                pass


def run_python_sat(cnf_dir: Path, ids: list[str]) -> dict[str, dict]:
    sys.path.insert(0, str(PY_SAT_SRC))
    from coding_adventures_sat_solver import Sat, Solver, Unsat, parse_dimacs

    out = {}
    for oid in ids:
        text = (cnf_dir / f"{oid}.cnf").read_text("utf-8")
        formula = parse_dimacs(text)
        samples = []
        verdict = "unknown"
        for _ in range(7):
            t0 = time.perf_counter()
            solver = Solver()
            for _ in range(formula.num_vars):
                solver.new_var()
            for cl in formula.clauses:
                solver.add_clause(cl)
            res = solver.solve(max_conflicts=200_000)
            samples.append((time.perf_counter() - t0) * 1000.0)
            if isinstance(res, Sat):
                verdict = "sat"
            elif isinstance(res, Unsat):
                verdict = "unsat"
            else:
                verdict = "unknown"
        out[oid] = {"verdict": verdict, "median_ms": round(statistics.median(samples), 3)}
    return out


def run_typescript_sat(cnf_dir: Path, ids: list[str]) -> dict[str, dict]:
    sat_pkg = TS_DIR / "sat-solver"
    if not (sat_pkg / "dist/index.js").is_file():
        run_checked(["npm", "ci", "--prefix", "../fuzz", "--quiet"], cwd=sat_pkg)
        run_checked(["npm", "ci", "--quiet"], cwd=sat_pkg)
        run_checked(["npm", "run", "build"], cwd=sat_pkg)

    js = r"""
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { performance } from "node:perf_hooks";

const [satDist, cnfDir, ...ids] = process.argv.slice(1);
const { Solver, parseDimacs } = await import(satDist);

function median(xs) {
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.floor(s.length / 2)];
}

const out = {};
for (const id of ids) {
  const text = readFileSync(join(cnfDir, `${id}.cnf`), "utf-8");
  const f = parseDimacs(text);
  const samples = [];
  let verdict = "unknown";
  for (let r = 0; r < 15; r += 1) {
    const t0 = performance.now();
    const solver = new Solver();
    for (let v = 0; v < f.numVars; v += 1) solver.newVar();
    for (const cl of f.clauses) solver.addClause(cl);
    verdict = solver.solve({ maxConflicts: 200000 });
    samples.push(performance.now() - t0);
  }
  out[id] = { verdict, median_ms: Number(median(samples).toFixed(3)) };
}
process.stdout.write(JSON.stringify(out));
"""
    res = subprocess.run(
        ["node", "--input-type=module", "-e", js, str(sat_pkg / "dist/index.js"), str(cnf_dir), *ids],
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(res.stdout)


def run_go_sat(cnf_dir: Path, ids: list[str]) -> dict[str, dict]:
    probe_go = GO_SAT_DIR / "ver39_bench_temp_test.go"
    owns_probe = False
    try:
        write_owned_probe(
            probe_go,
            r'''package satsolver

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"
	"time"
)

func TestVer39DimacsReplay(t *testing.T) {
	dir := os.Getenv("VER39_CNF_DIR")
	if dir == "" {
		t.Skip("no VER39_CNF_DIR")
	}
	ids := strings.Split(os.Getenv("VER39_CNF_IDS"), ",")
	type row struct {
		Verdict  string  `json:"verdict"`
		MedianMs float64 `json:"median_ms"`
	}
	out := map[string]row{}
	for _, id := range ids {
		raw, err := os.ReadFile(filepath.Join(dir, id+".cnf"))
		if err != nil {
			t.Fatal(err)
		}
		f, err := ParseDimacs(string(raw))
		if err != nil {
			t.Fatal(err)
		}
		samples := make([]float64, 0, 15)
		verdict := "unknown"
		for r := 0; r < 15; r++ {
			t0 := time.Now()
			s, err := NewSolver()
			if err != nil {
				t.Fatal(err)
			}
			for v := uint32(0); v < f.NumVars; v++ {
				if _, err := s.NewVar(); err != nil {
					t.Fatal(err)
				}
			}
			for _, cl := range f.Clauses {
				if _, err := s.AddClause(cl); err != nil {
					t.Fatal(err)
				}
			}
			res, err := s.Solve()
			if err != nil {
				t.Fatal(err)
			}
			verdict = string(res)
			samples = append(samples, float64(time.Since(t0).Nanoseconds())/1e6)
		}
		sort.Float64s(samples)
		out[id] = row{Verdict: verdict, MedianMs: float64(int(samples[len(samples)/2]*1000+0.5)) / 1000.0}
	}
	b, _ := json.Marshal(out)
	fmt.Printf("VER39_GO_JSON:%s\n", string(b))
}
''',
        )
        owns_probe = True
        env = dict(os.environ)
        env["VER39_CNF_DIR"] = str(cnf_dir)
        env["VER39_CNF_IDS"] = ",".join(ids)
        res = subprocess.run(
            ["go", "test", "-v", "-run", "TestVer39DimacsReplay", "."],
            cwd=GO_SAT_DIR,
            env=env,
            capture_output=True,
            text=True,
            check=True,
        )
        for line in res.stdout.splitlines():
            if line.startswith("VER39_GO_JSON:"):
                return json.loads(line.split("VER39_GO_JSON:", 1)[1])
        raise RuntimeError(f"missing VER39_GO_JSON in:\n{res.stdout}")
    finally:
        if owns_probe:
            probe_go.unlink(missing_ok=True)


def run_dart_sat(cnf_dir: Path, ids: list[str]) -> dict[str, dict]:
    if not (DART_SAT_DIR / ".dart_tool/package_config.json").is_file():
        run_checked(["dart", "pub", "get"], cwd=DART_SAT_DIR)
    probe_dart = DART_SAT_DIR / "test/_ver39_bench_temp.dart"
    owns_probe = False
    try:
        write_owned_probe(
            probe_dart,
            r'''import 'dart:convert';
import 'dart:io';
import 'package:coding_adventures_sat_solver/coding_adventures_sat_solver.dart';

void main(List<String> args) {
  final dir = args[0];
  final ids = args.sublist(1);
  final out = <String, Object>{};
  for (final id in ids) {
    final text = File('$dir/$id.cnf').readAsStringSync();
    final f = parseDimacs(text);
    final samples = <double>[];
    var verdict = 'unknown';
    for (var r = 0; r < 15; r++) {
      final sw = Stopwatch()..start();
      final s = Solver();
      for (var v = 0; v < f.numVars; v++) {
        s.newVar();
      }
      for (final cl in f.clauses) {
        s.addClause(cl);
      }
      verdict = s.solve();
      sw.stop();
      samples.add(sw.elapsedMicroseconds / 1000.0);
    }
    samples.sort();
    final med = samples[samples.length ~/ 2];
    out[id] = {
      'verdict': verdict,
      'median_ms': double.parse(med.toStringAsFixed(3)),
    };
  }
  stdout.writeln('VER39_DART_JSON:${jsonEncode(out)}');
}
''',
        )
        owns_probe = True
        out = run_checked(["dart", "run", "test/_ver39_bench_temp.dart", str(cnf_dir), *ids], cwd=DART_SAT_DIR)
        for line in out.splitlines():
            if line.startswith("VER39_DART_JSON:"):
                return json.loads(line.split("VER39_DART_JSON:", 1)[1])
        raise RuntimeError(f"missing VER39_DART_JSON in:\n{out}")
    finally:
        if owns_probe:
            probe_dart.unlink(missing_ok=True)


def main() -> None:
    print("1/3 Running E1-E4 TypeScript vertical-slice experiments...")
    ts_json = run_checked(["node", str(HERE / "run_ts_experiments.mjs")], cwd=HERE)
    ts_metrics = json.loads(ts_json)

    with tempfile.TemporaryDirectory(prefix="ver39-cnfs-") as tmp:
        cnf_dir = Path(tmp)
        print("2/3 Running Rust constraint-vm (--release) + drat-check & exporting DIMACS CNFs...")
        rust_metrics = run_rust_cvm_and_export_dimacs(cnf_dir)
        ids = [row["id"] for row in rust_metrics["obligations"]]

        print("3/3 Replaying exported DIMACS CNFs across TypeScript, Go, Python, and Dart CDCL SAT solvers...")
        ts_sat = run_typescript_sat(cnf_dir, ids)
        go_sat = run_go_sat(cnf_dir, ids)
        py_sat = run_python_sat(cnf_dir, ids)
        dart_sat = run_dart_sat(cnf_dir, ids)

    e5_matrix = []
    for row in rust_metrics["obligations"]:
        oid = row["id"]
        expected = row["expected"]
        per_lang = {
            "rust": {"verdict": row["rust_verdict"], "median_ms": round(row["rust_cdcl_median_ms"], 3)},
            "typescript": ts_sat[oid],
            "go": go_sat[oid],
            "python": py_sat[oid],
            "dart": dart_sat[oid],
        }
        for lang, data in per_lang.items():
            if data["verdict"] != expected:
                raise RuntimeError(f"E5 verdict mismatch on {oid} in {lang}: expected {expected}, got {data}")
        e5_matrix.append(
            {
                "id": oid,
                "expected": expected,
                "vars": row["vars"],
                "clauses": row["clauses"],
                "cvm_release_median_ms": round(row["cvm_median_ms"], 3),
                "drat_verify_median_ms": round(row["drat_verify_median_ms"], 3),
                "drat_lemmas": row["drat_lemmas"],
                "drat_bytes": row["drat_bytes"],
                "solvers": per_lang,
            }
        )

    total_cvm_unsat_ms = sum(
        r["cvm_release_median_ms"] for r in e5_matrix if r["expected"] == "unsat"
    )
    total_downward_ms = round(
        ts_metrics["e4_certificate_cutoff"]["downwardTsMedianMs"] + total_cvm_unsat_ms, 3
    )
    cert_ms = ts_metrics["e4_certificate_cutoff"]["certReparseMedianMs"]
    speedup_x = round(total_downward_ms / max(cert_ms, 0.0001), 1)
    ts_metrics["e4_certificate_cutoff"]["cvmUnsatProofsMedianMs"] = round(total_cvm_unsat_ms, 3)
    ts_metrics["e4_certificate_cutoff"]["fullDownwardPlusCvmMedianMs"] = total_downward_ms
    ts_metrics["e4_certificate_cutoff"]["compositionalSpeedupFactor"] = speedup_x

    head_sha = run_checked(["git", "rev-parse", "HEAD"], cwd=REPO_ROOT).strip()
    summary = {
        "commit_base_sha": head_sha,
        "host": {
            "platform": platform.platform(),
            "machine": platform.machine(),
        },
        **ts_metrics,
        "e5_polyglot_sat_and_cvm": e5_matrix,
    }

    (HERE / "results.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")

    # Render clean Markdown summary table for human audit and LaTeX transcription check
    md_lines = [
        "# VER39 / Zenodo `v1` End-to-End Empirical Results",
        "",
        f"- **Measured against commit:** `{head_sha}`",
        f"- **Host:** `{summary['host']['platform']}` (`{summary['host']['machine']}`)",
        "",
        "## E1 — Upward Anti-Hyrum's Law Shattering (6 Mandatory + 64 Seeded Random Schedules)",
        "",
        "| Caller Subject | Suite Caught? | First Failing Schedule | Mandatory Failed | Random Failed | Total Failed | Run Time (ms) |",
        "|---|---|---|---|---|---|---|",
    ]
    for r in summary["e1_anti_hyrum"]:
        ff = r["firstFailure"]["scheduleName"] if r["firstFailure"] else "none (compliant)"
        md_lines.append(
            f"| `{r['id']}` | `{r['suiteCaught']}` | `{ff}` | `{r['mandatorySchedulesFailed']}` | `{r['randomSchedulesFailed']}` | `{r['totalSchedulesFailed']}` | `{r['elapsedMs']}` |"
        )

    md_lines += [
        "",
        "## E2 — Capability-Projected Partial Interface Views",
        "",
        f"- **Full `FileSystem` operations:** `{len(summary['e2_capability_views']['fullPortOps'])}` (`{', '.join(summary['e2_capability_views']['fullPortOps'])}`)",
        f"- **Static `tsc --noEmit` ungranted-call rejections:** `{summary['e2_capability_views']['staticForbiddenCallsRejected']}` (`TS2339`)",
        "",
        "| Projected View | Exposed Ops | Authority Reduction | Null Prototype | Frozen | Ungranted `undefined` |",
        "|---|---|---|---|---|---|",
    ]
    for v in summary["e2_capability_views"]["views"]:
        red = f"{v['authorityReductionPct']}%" if "authorityReductionPct" in v else "factory (1/1)"
        ung = str(v.get("ungrantedUndefined", True))
        md_lines.append(
            f"| `{v['view']}` | `{', '.join(v['exposedOps'])}` | `{red}` | `{v['nullPrototype']}` | `{v['frozen']}` | `{ung}` |"
        )

    md_lines += [
        "",
        "## E3 — Downward Conformance & 5-Class CWE Mutant Kill Matrix",
        "",
        "| Subject | Target Weakness | Overall Verdict | CWE-22 | CWE-176 | CWE-209 | CWE-400 | CWE-1321 | Time (ms) |",
        "|---|---|---|---|---|---|---|---|---|",
    ]
    for m in summary["e3_ts_mutants"]:
        cv = m["cweVerdicts"]
        verdict = "PASS (sealed)" if m["passed"] else "KILLED"
        md_lines.append(
            f"| `{m['id']}` | `{m['targetCwe']}` | **{verdict}** | `{cv['CWE-22']}` | `{cv['CWE-176']}` | `{cv['CWE-209']}` | `{cv['CWE-400']}` | `{cv['CWE-1321']}` | `{m['elapsedMs']}` |"
        )

    e4 = summary["e4_certificate_cutoff"]
    md_lines += [
        "",
        "## E4 — Compositional Certificate Cutoff (`warrant.cert` vs. Full Re-Verification)",
        "",
        f"- **Full downward TS verification median:** `{e4['downwardTsMedianMs']} ms` (`p99 = {e4['downwardTsP99Ms']} ms`)",
        f"- **`constraint-vm --release` + `drat-check` (3 UNSAT proofs) median:** `{e4['cvmUnsatProofsMedianMs']} ms`",
        f"- **Combined downward verification cost per implementation:** `{e4['fullDownwardPlusCvmMedianMs']} ms`",
        f"- **Composer verification with a fresh certificate parse:** **`{e4['certReparseMedianMs']} ms`** median (`p99 = {e4['certReparseP99Ms']} ms`, certificate size = `{e4['certBytes']} bytes`)",
        f"- **Composer verification with identical certificate text:** **`{e4['certVerifyMedianMs']} ms`** median (`p99 = {e4['certVerifyP99Ms']} ms`)",
        f"- **Per-component verification speedup with a fresh parse:** **`{e4['compositionalSpeedupFactor']}x`** (`5/5` tamper controls deterministically rejected)",
        "",
        "## E5 — `constraint-vm` Proof Discharge & 5-Language Polyglot CDCL SAT Replay",
        "",
        "| Obligation | Expected | CNF Vars | CNF Clauses | `constraint-vm` (ms) | `drat-check` (ms) | DRAT Lemmas | Rust SAT (ms) | TS SAT (ms) | Go SAT (ms) | Python SAT (ms) | Dart SAT (ms) |",
        "|---|---|---|---|---|---|---|---|---|---|---|---|",
    ]
    for row in e5_matrix:
        s = row["solvers"]
        md_lines.append(
            f"| `{row['id']}` | `{row['expected'].upper()}` | `{row['vars']}` | `{row['clauses']}` | `{row['cvm_release_median_ms']}` | `{row['drat_verify_median_ms']}` | `{row['drat_lemmas']}` | `{s['rust']['median_ms']}` | `{s['typescript']['median_ms']}` | `{s['go']['median_ms']}` | `{s['python']['median_ms']}` | `{s['dart']['median_ms']}` |"
        )

    (HERE / "RESULTS.md").write_text("\n".join(md_lines) + "\n", encoding="utf-8")
    print("All E1-E5 experiments succeeded! Wrote results.json and RESULTS.md.")


if __name__ == "__main__":
    main()
