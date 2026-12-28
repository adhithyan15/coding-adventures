# Helper-only report specialization: HELD

Source `bdf6f657dd3f8be9e4e6f21702edc8ede6525269`, independent main parent `d003dc92549a7cffe21e8d4f7d66ed39441020f6`. Baseline `40bd392b4f67fb31944404b062a1cf8d62d88a33` has byte-identical VM/bootstrap/workspace Cargo source objects to that parent. No held f156 ancestry. Functional/source qualification is complete; performance acceptance is not.

The fixed CPU0 B-A-A-B pair retains 9632 raw rows / 344 cells / 14 samples per variant per cell. Native timed-loop samples include the API call, its result consumption/drop and harness loop overhead. Runner `child_stage_wall_seconds` covers stream setup, launch/execution/wait and close; `run_stage_wall_seconds` additionally covers JSON read/grouping. Neither is native-process-only or an API latency sample. No frequency control, hardware-counter measurement or statistical significance is claimed.

## Regressions are retained, not dismissed

There are 97 cells with helper median above control; 28 have both helper process medians above both control process medians. This descriptive two-run separation is not a significance test. All such cells, including controls, are retained in `regressions.csv/json`; the full summary contains every cell. Broad control drift does not explain away repeatable-looking tiny regressions.

| K1 scalar cell | Control process medians (ns) | Helper process medians (ns) | Overall medians (ns), ratio | Raw control / helper ranges (ns) |
| --- | --- | --- | --- | --- |
| 4/early/is_match_reported | 18.26 / 18.67 | 29.43 / 26.38 | 18.47 → 27.91, 1.511 | 15.60–31.79 / 15.37–108.97 |
| 4/long/find | 39.30 / 35.56 | 52.52 / 45.36 | 37.43 → 50.39, 1.346 | 28.82–66.28 / 27.70–156.29 |
| 4/early/find_usage | 25.65 / 26.77 | 31.90 / 33.47 | 26.21 → 33.13, 1.264 | 24.73–54.91 / 27.57–62.87 |
| 1024/hit/find_usage | 3007.97 / 2760.05 | 2062.03 / 1593.04 | 2927.97 → 1755.68, 0.600 | 2071.73–3766.99 / 1513.48–3171.82 |
| 1024/hit/is_match_usage | 2367.85 / 2755.38 | 1875.08 / 1670.46 | 2617.98 → 1725.31, 0.659 | 1817.01–3156.59 / 1458.37–2457.27 |
| 1024/hit/find_reported | 2482.08 / 2054.27 | 2047.94 / 2006.16 | 2303.61 → 2025.44, 0.879 | 1823.97–4255.04 / 1765.01–3631.68 |
| 1/empty/is_match_usage | 30.88 / 70.17 | 31.65 / 29.42 | 34.93 → 29.86, 0.855 | 27.24–286.43 / 28.10–32.58 |

Long-hit ordinary/usage cells improve locally, but the tiny early reported, long find and early usage regressions recur in both process medians. The helper remains held; an unweighted median of mixed cell ratios is not a broad speedup.

## Controls and drift

The fresh control benchmark/differential/focused executables are byte-identical to the first frozen control, as are all 17 object members of its rlib; only lib.rmeta differs. Exact binary identity does not establish time invariance. The following are descriptive A2/A1 cell-ratio summaries of the same control executable within this pair.

| Kind/backend | Cells | Same-control A2/A1 median [min,max] |
| --- | ---: | --- |
| k1/scalar | 120 | 1.025 [0.216,2.272] |
| k1/reference | 120 | 1.028 [0.288,1.785] |
| k1/regex | 40 | 1.002 [0.397,1.770] |
| class/reference | 24 | 0.633 [0.353,0.931] |
| class/regex | 8 | 0.603 [0.366,0.929] |
| alternation/reference | 24 | 0.689 [0.326,1.402] |
| alternation/regex | 8 | 0.619 [0.337,1.192] |

Per-run process contexts and load averages are retained. Other authors explicitly paused heavy work. This does not identify frequency, scheduling, branch or cache causes. Unchanged regex source/dependencies still show large drift; layout and environment remain possible confounders. No normalization or causal attribution is inferred from these controls.

## Qualification and next measured attribution

Full BUILD passed 175 trace units, all non-ignored integration/documentation tests (14 docs), 173 nontrace units and final bounded fuzz 11 pass / 5 existing long campaigns ignored. Scoped fmt, all-target trace Clippy with -D warnings, regex/lang compilation and stated dependency/ratchet policies passed. Both native variants pass eight public controls, and 1604 functional observations plus 20 compile refusals are byte-identical, including reported receipts and resource/error fields. Independent source, timing and coverage audits are retained separately.

Clean finite coverage ran 173 trace units, filtering two unchanged expensive ambiguity tests that full BUILD ran. The compiler emitted no diagnostics. Unique pre-inline-test source rows are 6646/7152, checked.rs 676/741 and literal.rs 67/67, including private test hooks. Uncovered checked.rs 939–942 are formatting-only reflow of an unchanged each_match refusal body. New literal-report selection/loop behavior is covered; no blanket added-hunk, branch or proof claim is made.

One emitted scan body (3085 bytes versus 3092 control) and linked .text growth of 252 bytes reduce the earlier cloning confounder. The literal routine has separate selected paths and shared exits; all dynamic resource checks remain. Code-size reduction does not establish latency. Additional analyzer remains FAIL 32 with byte-identical baseline/current output, no waiver or clean package/transitive certificate.

A separate clock-free fixed-iteration Callgrind harness will investigate the repeated regressions, long-hit gains and Reference/reported controls. It will bind the frozen rlib object code and fresh profiling executables, exclude setup from collection, and distinguish guest instruction references from modeled cache/branch events. Neither instruction count nor a simulated branch result establishes hardware latency or misprediction causation. Runtime source, budget checks, API defaults and the timed artifacts remain unchanged.
