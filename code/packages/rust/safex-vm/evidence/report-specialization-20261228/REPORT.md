# First private REPORT specialization: HELD

Source f156f627a8466fe034bd93b9d6d5dc7e42024af8 against main 40bd392b4f67fb31944404b062a1cf8d62d88a33. Complete functional BUILD, native preflight and finite source coverage passed as recorded in functional-qualification.json. Independent review/release readiness is separate. The initial generic-scan candidate remains HELD because fresh local timing is mixed.

One coordinator-approved CPU0 B-A-A-B pair retained 9632 rows across 344 cells. Recorded run-stage wall time was 52.49 seconds, including child execution plus output reading/parsing/grouping and bookkeeping. All six APIs, K1 lengths 1/2/4/8/1024, hit/empty/early/long misses and reference-only class/alternation controls are included. This is a local diagnostic, not a population, significance, broad speedup or engine-rank claim.

## Selected scalar cells

Medians and raw min–max are nanoseconds per call; each variant has 14 samples per cell from two process runs. Ratios are candidate/control.

| Length | Case | API | Control median [range] | Candidate median [range] | Ratio |
| ---: | --- | --- | --- | --- | ---: |
| 1 | empty | find | 33.41 [27.39–50.22] | 35.24 [26.62–78.72] | 1.055 |
| 1 | empty | find_reported | 29.74 [20.02–67.19] | 21.29 [16.84–40.19] | 0.716 |
| 1 | empty | find_usage | 39.25 [29.53–71.60] | 30.84 [24.32–40.44] | 0.786 |
| 1 | empty | is_match | 21.65 [16.82–73.10] | 17.34 [12.03–37.32] | 0.801 |
| 1 | empty | is_match_reported | 21.57 [18.90–30.09] | 16.79 [14.66–26.39] | 0.778 |
| 1 | empty | is_match_usage | 31.14 [26.59–43.26] | 41.03 [26.66–51.82] | 1.317 |
| 1024 | early | find | 31.78 [26.52–59.83] | 34.44 [28.63–54.57] | 1.084 |
| 1024 | early | find_reported | 23.65 [21.76–31.99] | 28.53 [23.32–48.36] | 1.206 |
| 1024 | early | find_usage | 29.09 [25.96–50.96] | 41.37 [31.68–72.42] | 1.422 |
| 1024 | early | is_match | 20.24 [17.03–34.91] | 21.87 [19.04–28.80] | 1.081 |
| 1024 | early | is_match_reported | 18.17 [16.53–30.60] | 20.57 [16.44–45.11] | 1.132 |
| 1024 | early | is_match_usage | 36.76 [31.16–46.24] | 38.83 [29.63–54.33] | 1.056 |
| 1024 | empty | find | 31.35 [25.71–47.63] | 32.67 [24.70–84.27] | 1.042 |
| 1024 | empty | find_reported | 23.98 [18.68–39.44] | 25.96 [18.30–36.18] | 1.082 |
| 1024 | empty | find_usage | 33.42 [25.23–61.67] | 35.28 [24.83–72.31] | 1.056 |
| 1024 | empty | is_match | 18.22 [15.39–27.53] | 17.41 [14.39–34.97] | 0.955 |
| 1024 | empty | is_match_reported | 19.42 [16.29–31.77] | 25.70 [19.18–45.00] | 1.324 |
| 1024 | empty | is_match_usage | 37.73 [30.74–66.11] | 38.35 [31.50–124.67] | 1.017 |
| 1024 | hit | find | 2315.31 [1809.32–3064.52] | 2120.20 [1863.24–3446.63] | 0.916 |
| 1024 | hit | find_reported | 2446.57 [1889.42–3745.92] | 2686.77 [2182.66–4247.86] | 1.098 |
| 1024 | hit | find_usage | 2331.07 [1898.70–4297.65] | 1850.76 [1521.04–2614.42] | 0.794 |
| 1024 | hit | is_match | 2460.36 [1968.14–4041.20] | 1989.78 [1558.02–3479.13] | 0.809 |
| 1024 | hit | is_match_reported | 2163.03 [1803.65–4269.27] | 2625.86 [2080.38–4719.31] | 1.214 |
| 1024 | hit | is_match_usage | 2181.20 [1840.22–5553.87] | 1790.62 [1538.22–3115.83] | 0.821 |
| 1024 | long | find | 2152.02 [1861.94–2953.91] | 2121.31 [1680.16–3082.50] | 0.986 |
| 1024 | long | find_reported | 2643.10 [1988.11–4227.89] | 2811.69 [2225.93–10346.07] | 1.064 |
| 1024 | long | find_usage | 2211.94 [2056.77–2642.19] | 2160.20 [1546.89–3810.34] | 0.977 |
| 1024 | long | is_match | 2357.74 [2108.07–3973.39] | 1911.32 [1719.81–2970.86] | 0.811 |
| 1024 | long | is_match_reported | 2362.49 [1899.87–4452.28] | 2822.60 [2537.16–4910.66] | 1.195 |
| 1024 | long | is_match_usage | 3132.23 [2095.89–5461.40] | 2098.03 [1649.93–3336.04] | 0.670 |

1024-byte hit result/usage-only scalar cells improve locally, while both reported controls regress. Empty/tiny and early-miss cells include regressions. Reference-only class/alternation queries also show mixed results. These observations and cloned scan bodies prevent attributing the full changes to omitted counter stores.

## Controls and within-pair drift

The following are unweighted summaries of cell ratios, useful only as diagnostics. The unchanged regex source/dependency controls are not a time-invariant hardware reference; link placement, frequency and environmental effects remain possible. Raw cell medians and per-process medians are preserved.

| Kind/backend | Cells | Candidate/control cell-ratio median [min,max] | A2/A1 same-control median [min,max] | B2/B1 candidate median [min,max] |
| --- | ---: | --- | --- | --- |
| k1/scalar | 120 | 0.901 [0.670,1.422] | 0.979 [0.353,2.211] | 0.992 [0.576,1.671] |
| k1/reference | 120 | 0.962 [0.687,1.390] | 0.945 [0.291,1.725] | 1.022 [0.639,1.586] |
| k1/regex | 40 | 1.009 [0.644,1.422] | 0.971 [0.630,1.502] | 0.993 [0.598,1.762] |
| class/reference | 24 | 1.059 [0.719,1.405] | 1.027 [0.568,1.310] | 0.970 [0.640,2.479] |
| class/regex | 8 | 1.003 [0.852,1.096] | 0.935 [0.661,1.158] | 0.868 [0.720,1.210] |
| alternation/reference | 24 | 1.089 [0.755,1.471] | 0.960 [0.604,1.277] | 0.917 [0.637,1.583] |
| alternation/regex | 8 | 1.076 [0.892,1.222] | 0.820 [0.752,1.117] | 0.838 [0.647,1.020] |

Host one-minute load was0.55→0.81. Other authors paused heavy work by explicit coordinator agreement; per-run process context is retained. Historical 5/15 minute load remained elevated from earlier qualification. There was no frequency control or hardware-counter measurement. Material same-control drift and broad raw ranges limit causal attribution.

## Source, semantics and code generation

Both fresh direct-rustc builds use identical commands/flags, Rust 1.100.0, baseline x86-64, optimization 3, overflow checks enabled and debug assertions disabled. They are not interchangeable with Cargo artifacts. Both pass 8 focused public controls and 1604 functional observations plus 20 compile refusals are byte-identical, including full reported receipts and Usage/error fields. Snapshots include outside K1 Reference paths and exact/adjacent resource limits. Private owned tests additionally exercise runtime workspace caps and narrower internal work budgets.

The dynamic workspace call/check and all logical checks remain. False scalar helper 844 bytes versus true 898 bytes/control 892 bytes demonstrates real code removal. However false/true scan bodies 3088/3092 bytes duplicate the old 3092 byte body; complete linked .text grows 3644 bytes. Reported paths also change register allocation/layout. See DISASSEMBLY.md and each variant's complete selected disassembly.

The source coverage diagnostic ran 173 trace unit tests, filtering two unchanged expensive ambiguity tests that full BUILD ran. Unique pre-inline-test count-bearing rows are 6587/7093; checked 620/685, literal 64/64. All added count-bearing production rows were exercised. This includes private cfg(test) hooks and is not branch coverage or a proof. Direct coverage compilation emitted 297 retained unexpected_cfgs warnings due incomplete check-cfg declarations; Cargo all-target trace Clippy with -D warnings is clean.

Additional lexical capability analyzer baseline/current both remain FAIL 32 with byte-identical complete output. No waiver, clean package/transitive certificate, dependency/authority grant or safety weakening is claimed.

## Next isolated lead

Preserve this frozen source/pair and keep it held. The next independent main-based experiment narrows optional metadata selection to the literal helper and retains one nongeneric scan/reference body plus conservative Reference receipts. It must repeat functional/resource checks and a separately coordinated pair; it does not inherit a performance conclusion from this candidate. No workspace cache, forced inline, length shortcut, block/native executor or default change belongs in that follow-up.
