# SafeX M8 benchmark — preliminary results for `a489b93`

First full run of `sh bench.sh full`, posted on PR #22667. Aggregates only: no raw corpus pattern is in this directory, and `candidates.jsonl` and the corpora were not committed.

**Commit measured:** `a489b93f7f93bb967e7a2ac6e2f2e2eac3268d0f`. The PR head has since moved to `eab5b418a9`. Between the two, the only SafeX-related changes are in the `safex-bench` harness (`bench.sh`, `h1.rs`, `h2.rs`, `pcre2.rs`, `re2.rs`, `re2_shim.cc`, `engines.rs`, `report.rs` and its tests); the SafeX engine crates are unchanged. These numbers are for `a489b93` and its harness.

**Dates (UTC):** full run 2026-12-24 10:59 → 2026-12-25 07:02 (20 h 03 m: H1 ≈ 4 h, H2 ≈ 16 h, H4 minutes). H1 repeats: 07:03 → 10:57 and 10:57 → 14:51 on 2026-12-25.

## Machine and tools

| | |
|---|---|
| CPU | Intel(R) Xeon(R) Processor @ 2.10GHz, KVM guest (cloud VM) |
| Cores | 4 vCPUs, 1 thread per core, 1 socket (`nproc` = 4) |
| Memory | 15 GiB (`free -g`) |
| Kernel | Linux 6.18.44-fc-v5705 x86_64, SMP PREEMPT_DYNAMIC |
| CPU governor | not exposed (no `cpufreq` in the guest) |
| Load, full run | before 0.12 / 0.04 / 0.01; after 1.00 / 1.01 / 1.00 (the benchmark's own single thread) |
| Load, H1 repeat 2 | before 0.37 / 0.82 / 0.94 (decaying from the full run); after 1.09 / 1.03 / 1.01 |
| Load, H1 repeat 3 | before 1.09 / 1.03 / 1.01 (started straight after repeat 2); after 1.00 / 1.00 / 1.00 |
| Rust | rustc 1.100.0 (0ef1bc386 2026-11-09), cargo 1.100.0, release profile, `--locked` |
| PCRE2 | 10.42 (`pcre2-config --version`; Ubuntu `libpcre2-dev` 10.42-4ubuntu2.2) |
| RE2 | Ubuntu `libre2-dev` 20230301-3build1 |
| C++ / Python | g++ 13.3.0; Python 3.13.18 |
| Build env | `PCRE2_PREFIX=/usr RE2_PREFIX=/usr`, `FEATURES` default (`pcre2,re2`) |

Nothing else heavy ran on the machine during the runs. What did run: this session's light status checks every ~10 minutes (`uptime`, `tail`, `pgrep`), a few reads of `/proc/<pid>/stat` and of the harness source during the full run, and short Python checks of the full run's output files during the first ~10 minutes of H1 repeat 2. Each took seconds on one of the 4 vCPUs.

## Corpora (SHA-256 verified)

| file | SHA-256 |
|---|---|
| FSE'18 artifact zip (Zenodo 1294301) | `d90fee8a9fc5b8c74e53b3f22cce3777831dcb0bfe1fc77a346e7c474e67f3d7` |
| `LinguaFranca-FSE19-v1.0.zip` (Zenodo 3257777, served as record 3264018) | `6ded02eb97c0e51d88e3c60e59530d8b5229415b6b2d3e78554cccd1380fb68e` |
| `npm-uniquePatterns.json` | `47d7ab3dda64f26edfd6a8069992556564008319cae08be8f6c374ba2d0a2f5d` |
| `pypi-uniquePatterns.json` | `8be8f414313a270d1444f563e47055aa7dcda57d3c9f15ff6fcb0087f503bd4a` |

All four match the expected values. Zenodo now redirects record 3257777 to 3264018; that record's zip has the expected hash. `extract.py` produced 349,559 npm and 63,343 PyPI candidates, plus format candidates: email 714, ipv4 322, semver 309, hex_colour 183, uuid 172, full_date 51.

## H1 — speed

**Verdict: does not meet the bar.** The bar is that the median of SafeX time over PikeVM time is at most 1.5. The report states `within the 1.5x bar: false` in all three runs.

| run | is_match | find | find_all | all searches | within 1.5x bar |
|---|---|---|---|---|---|
| full run | 2.351 [2.093, 2.817] | 1.947 [1.734, 2.253] | 2.253 [1.844, 2.695] | **2.154 [2.004, 2.352]** | false |
| H1 repeat 2 | 2.135 [1.974, 2.591] | 1.965 [1.767, 2.223] | 2.131 [1.792, 2.459] | **2.070 [1.953, 2.191]** | false |
| H1 repeat 3 | 2.410 [1.978, 2.878] | 2.011 [1.788, 2.386] | 2.155 [1.869, 2.545] | **2.147 [1.979, 2.444]** | false |

The three medians over all searches are 2.154, 2.070, 2.147: mean 2.124, range 2.070–2.154 (spread 0.084, 4.0% of the mean), sample SD 0.047. Each run measured 200 corpus patterns (251 tried, 51 not expressible by all engines) with 0 failures, and every H1 control passed. Each repeat used `run --full --only h1` with the same candidate file.

Growth on `.*[^A-Z]|[A-Z]` over `AAAA…` (1 is linear): SafeX find 1.111, find_all 1.127. regex-meta, PikeVM, the lazy DFA and RE2 are about 1 on find and 1.95–1.98 on find_all.

<details><summary>Full H1 tables from the full run's <code>report.md</code> (MB/s, compile time, iteration)</summary>

### is_match, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 56927 [56301, 58377] |
| literal | regex-automata-hybrid | 506 [504, 584] |
| literal | regex-meta | 25387 [16960, 26585] |
| literal | regex-pikevm | 41.797 [40.092, 42.925] |
| literal | safex | 33.981 [32.848, 34.622] |
| keywords | re2 | 611 [601, 718] |
| keywords | regex-automata-hybrid | 518 [510, 545] |
| keywords | regex-meta | 6865 [6442, 6894] |
| keywords | regex-pikevm | 34.289 [34.002, 34.587] |
| keywords | safex | 6.867 [6.738, 7.154] |
| date | re2 | 545 [543, 547] |
| date | regex-automata-hybrid | 539 [528, 541] |
| date | regex-meta | 54369 [54291, 54695] |
| date | regex-pikevm | 34.579 [33.312, 34.894] |
| date | safex | 13.780 [13.723, 13.922] |
| ipv4 | re2 | 677 [665, 737] |
| ipv4 | regex-automata-hybrid | 512 [506, 519] |
| ipv4 | regex-meta | 503 [494, 507] |
| ipv4 | regex-pikevm | 13.733 [13.130, 14.025] |
| ipv4 | safex | 7.415 [7.068, 7.602] |
| email-like | re2 | 500 [474, 531] |
| email-like | regex-automata-hybrid | 534 [523, 545] |
| email-like | regex-meta | 54097 [53959, 54181] |
| email-like | regex-pikevm | 21.497 [21.155, 22.473] |
| email-like | safex | 13.857 [13.421, 13.953] |
| hex-colour | re2 | 87831 [86248, 91273] |
| hex-colour | regex-automata-hybrid | 588 [533, 623] |
| hex-colour | regex-meta | 61517 [60995, 62354] |
| hex-colour | regex-pikevm | 49.558 [46.397, 51.560] |
| hex-colour | safex | 26.694 [26.398, 26.866] |
| log-captures | re2 | 610 [590, 625] |
| log-captures | regex-automata-hybrid | 524 [509, 530] |
| log-captures | regex-meta | 8443 [8157, 9704] |
| log-captures | regex-pikevm | 34.750 [32.576, 39.382] |
| log-captures | safex | 7.737 [7.509, 8.098] |
| suffix | re2 | 586 [585, 587] |
| suffix | regex-automata-hybrid | 529 [520, 538] |
| suffix | regex-meta | 507 [506, 509] |
| suffix | regex-pikevm | 27.845 [22.201, 28.331] |
| suffix | safex | 11.728 [11.698, 12.002] |
| quoted | re2 | 58300 [58137, 58717] |
| quoted | regex-automata-hybrid | 642 [629, 643] |
| quoted | regex-meta | 63950 [55845, 73793] |
| quoted | regex-pikevm | 36.155 [35.279, 43.040] |
| quoted | safex | 35.098 [33.390, 38.101] |
| digits | re2 | 630 [623, 637] |
| digits | regex-automata-hybrid | 508 [507, 539] |
| digits | regex-meta | 22774 [22733, 22790] |
| digits | regex-pikevm | 37.127 [36.972, 38.664] |
| digits | safex | 26.658 [26.569, 26.812] |
### find, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 56165 [55651, 56736] |
| literal | regex-automata-hybrid | 636 [534, 639] |
| literal | regex-meta | 26013 [25342, 26784] |
| literal | regex-pikevm | 31.376 [31.226, 31.437] |
| literal | safex | 33.729 [29.854, 36.075] |
| keywords | re2 | 587 [583, 598] |
| keywords | regex-automata-hybrid | 504 [491, 535] |
| keywords | regex-meta | 6906 [6845, 6990] |
| keywords | regex-pikevm | 31.740 [30.391, 34.079] |
| keywords | safex | 7.018 [6.642, 7.317] |
| date | re2 | 574 [571, 583] |
| date | regex-automata-hybrid | 502 [500, 517] |
| date | regex-meta | 54312 [53967, 54412] |
| date | regex-pikevm | 30.771 [30.527, 30.935] |
| date | safex | 13.436 [12.734, 13.896] |
| ipv4 | re2 | 638 [629, 744] |
| ipv4 | regex-automata-hybrid | 531 [518, 554] |
| ipv4 | regex-meta | 493 [486, 502] |
| ipv4 | regex-pikevm | 14.183 [12.336, 15.604] |
| ipv4 | safex | 7.061 [6.733, 7.476] |
| email-like | re2 | 441 [430, 447] |
| email-like | regex-automata-hybrid | 604 [535, 643] |
| email-like | regex-meta | 54269 [54094, 54396] |
| email-like | regex-pikevm | 20.393 [19.648, 22.775] |
| email-like | safex | 11.292 [11.101, 11.558] |
| hex-colour | re2 | 62794 [60660, 64851] |
| hex-colour | regex-automata-hybrid | 527 [517, 529] |
| hex-colour | regex-meta | 58114 [56651, 60459] |
| hex-colour | regex-pikevm | 41.564 [39.866, 45.640] |
| hex-colour | safex | 34.483 [32.270, 36.607] |
| log-captures | re2 | 591 [589, 625] |
| log-captures | regex-automata-hybrid | 505 [504, 505] |
| log-captures | regex-meta | 8821 [7955, 9062] |
| log-captures | regex-pikevm | 26.860 [24.993, 31.852] |
| log-captures | safex | 7.537 [7.420, 7.819] |
| suffix | re2 | 586 [583, 604] |
| suffix | regex-automata-hybrid | 530 [525, 532] |
| suffix | regex-meta | 510 [506, 525] |
| suffix | regex-pikevm | 26.132 [26.001, 26.320] |
| suffix | safex | 11.758 [11.716, 12.302] |
| quoted | re2 | 59800 [58170, 60649] |
| quoted | regex-automata-hybrid | 635 [629, 637] |
| quoted | regex-meta | 55630 [55411, 55803] |
| quoted | regex-pikevm | 33.620 [33.073, 35.489] |
| quoted | safex | 33.830 [33.011, 35.649] |
| digits | re2 | 632 [618, 637] |
| digits | regex-automata-hybrid | 525 [513, 530] |
| digits | regex-meta | 22657 [22598, 22698] |
| digits | regex-pikevm | 34.225 [32.955, 34.885] |
| digits | safex | 26.261 [24.659, 27.495] |
### find_all, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 1058 [1058, 1061] |
| literal | regex-automata-hybrid | 453 [452, 455] |
| literal | regex-meta | 8019 [7693, 8194] |
| literal | regex-pikevm | 34.760 [34.692, 34.783] |
| literal | safex | 35.107 [34.469, 35.717] |
| keywords | re2 | 273 [272, 274] |
| keywords | regex-automata-hybrid | 367 [360, 377] |
| keywords | regex-meta | 1276 [1237, 1291] |
| keywords | regex-pikevm | 27.446 [26.096, 27.926] |
| keywords | safex | 5.260 [5.160, 6.217] |
| date | re2 | 267 [266, 269] |
| date | regex-automata-hybrid | 361 [360, 361] |
| date | regex-meta | 810 [808, 814] |
| date | regex-pikevm | 23.434 [23.373, 24.099] |
| date | safex | 11.691 [11.188, 12.590] |
| ipv4 | re2 | 256 [246, 289] |
| ipv4 | regex-automata-hybrid | 407 [397, 413] |
| ipv4 | regex-meta | 364 [353, 368] |
| ipv4 | regex-pikevm | 10.436 [9.629, 12.107] |
| ipv4 | safex | 4.481 [4.202, 5.367] |
| email-like | re2 | 292 [280, 301] |
| email-like | regex-automata-hybrid | 347 [341, 353] |
| email-like | regex-meta | 632 [624, 657] |
| email-like | regex-pikevm | 21.824 [20.410, 23.106] |
| email-like | safex | 9.949 [9.910, 9.995] |
| hex-colour | re2 | 552 [507, 579] |
| hex-colour | regex-automata-hybrid | 374 [369, 392] |
| hex-colour | regex-meta | 1147 [1121, 1217] |
| hex-colour | regex-pikevm | 34.622 [31.273, 37.984] |
| hex-colour | safex | 22.636 [21.988, 30.780] |
| log-captures | re2 | 272 [260, 284] |
| log-captures | regex-automata-hybrid | 357 [357, 405] |
| log-captures | regex-meta | 495 [487, 514] |
| log-captures | regex-pikevm | 24.149 [24.026, 24.354] |
| log-captures | safex | 9.115 [8.797, 9.444] |
| suffix | re2 | 357 [352, 362] |
| suffix | regex-automata-hybrid | 408 [404, 410] |
| suffix | regex-meta | 401 [391, 411] |
| suffix | regex-pikevm | 26.127 [25.613, 27.609] |
| suffix | safex | 14.917 [14.888, 14.983] |
| quoted | re2 | 394 [388, 397] |
| quoted | regex-automata-hybrid | 353 [352, 375] |
| quoted | regex-meta | 692 [676, 702] |
| quoted | regex-pikevm | 29.615 [28.350, 34.814] |
| quoted | safex | 24.163 [22.986, 25.233] |
| digits | re2 | 48.369 [48.287, 48.481] |
| digits | regex-automata-hybrid | 119 [117, 121] |
| digits | regex-meta | 74.928 [73.802, 75.363] |
| digits | regex-pikevm | 23.188 [21.995, 25.694] |
| digits | safex | 10.296 [10.215, 10.351] |

### Compile time, microseconds

| pattern | safex_regex_dialect | safex_ir_with_ambiguity_check | safex_ir_without_ambiguity_check | regex_meta | regex_pikevm | verdict |
|---|---|---|---|---|---|---|
| literal | 3.23 | 7.00 | 1.22 | 3.27 | 3.72 | unambiguous |
| keywords | 7.37 | 54.02 | 5.72 | 47.29 | 16.22 | unambiguous |
| date | 15.79 | 47.09 | 5.38 | 328.89 | 156.40 | unambiguous |
| ipv4 | 23.70 | 261.60 | 14.83 | 152.83 | 28.95 | unambiguous |
| email-like | 7.00 | 22.19 | 4.22 | 68.36 | 10.30 | unambiguous |
| hex-colour | 3.30 | 13.99 | 2.73 | 38.43 | 6.26 | unambiguous |
| log-captures | 8.27 | 32.38 | 5.29 | 120.64 | 15.26 | unambiguous |
| suffix | 3.71 | 13.22 | 2.52 | 46.04 | 5.01 | unambiguous |
| quoted | 3.87 | 13.07 | 2.59 | 104.45 | 27.65 | unambiguous |
| digits | 2.17 | 6.55 | 2.06 | 44.86 | 3.79 | unambiguous |

### Single search against all matches: `.*[^A-Z]\|[A-Z]` on AAAA

| engine | n | find, ns | find_all, ns |
|---|---|---|---|
| safex | 1000 | 63758 [57919, 75085] | 247281 [242889, 274255] |
| safex | 2000 | 183036 [178797, 184757] | 619424 [611795, 628373] |
| safex | 4000 | 283810 [282784, 286302] | 1203761 [1194808, 1223216] |
| safex | 8000 | 733235 [729026, 738896] | 2995707 [2913349, 3030877] |
| safex | 16000 | 1499950 [1442651, 1538725] | 5580158 [4244334, 6580140] |
| regex-meta | 1000 | 1929 [1876, 1954] | 980211 [969088, 995167] |
| regex-meta | 2000 | 3939 [3181, 4000] | 4011339 [4003643, 4016724] |
| regex-meta | 4000 | 6165 [6150, 6193] | 13717425 [12660378, 14443062] |
| regex-meta | 8000 | 15033 [14771, 15173] | 58972026 [57899470, 73297908] |
| regex-meta | 16000 | 28947 [28401, 30457] | 245306028 [239985187, 249909685] |
| regex-pikevm | 1000 | 34495 [33248, 34731] | 18038246 [17995275, 18167034] |
| regex-pikevm | 2000 | 55017 [54585, 56941] | 61592514 [56330272, 68692530] |
| regex-pikevm | 4000 | 137987 [134614, 146715] | 299783724 [278022139, 303871145] |
| regex-pikevm | 8000 | 270026 [258796, 276375] | 993991356 [918382352, 1159778240] |
| regex-pikevm | 16000 | 500233 [495930, 542636] | 4274386728 [4161685531, 4395030321] |
| regex-automata-hybrid | 1000 | 2021 [2018, 2025] | 1008222 [1000454, 1010461] |
| regex-automata-hybrid | 2000 | 3896 [3731, 3973] | 3767490 [3734700, 3855346] |
| regex-automata-hybrid | 4000 | 7843 [7822, 7865] | 14830580 [14739370, 15046799] |
| regex-automata-hybrid | 8000 | 15375 [15244, 15683] | 61496774 [60926295, 62697066] |
| regex-automata-hybrid | 16000 | 29409 [29332, 29708] | 240878436 [234288414, 246661359] |
| re2 | 1000 | 1874 [1864, 1884] | 969701 [889673, 990047] |
| re2 | 2000 | 3359 [3306, 3396] | 3463819 [3315743, 3531317] |
| re2 | 4000 | 6894 [6872, 6919] | 13973625 [13902337, 14014631] |
| re2 | 8000 | 12619 [12312, 12878] | 50847888 [48888942, 51498182] |
| re2 | 16000 | 27071 [26998, 27150] | 214409168 [208004247, 215854431] |

Growth exponents (1 is linear, 2 quadratic):

- safex: find 1.111, find_all 1.127
- regex-meta: find 0.975, find_all 1.981
- regex-pikevm: find 1.001, find_all 1.979
- regex-automata-hybrid: find 0.971, find_all 1.983
- re2: find 0.961, find_all 1.945

</details>

## H2 — safety

| | |
|---|---|
| Corpus patterns (npm + PyPI) | 412,902 |
| Translated by SafeX | 341,199 |
| Screened under PCRE2 | 404,988 (7,914 not accepted by PCRE2) |
| Run super-linearly on PCRE2 | **17,725** (5,206 of them hit PCRE2's match limit) |
| … of those, SafeX accepts | **11,828** |
| … of those, SafeX refuses | **5,897** |
| SafeX step-growth exponent on the accepted ones | largest 1.023; 0 above 1.2; 14 typed budget errors |
| Bound `steps <= P x (N + 1)` | 14,796,936 runs, **0 violations**, worst steps/bound **0.999**, 74 typed budget errors |
| Controls | passed (`^(a+)+$` found as exponential, `^a+$` not) |

Refusal diagnostics on the super-linear patterns (one pattern can raise several): Lazy 5,678, Syntax 2,700, Lookahead 1,634, Backreference 441, EmptyIteration 329, Lookbehind 82, StackedQuantifier 76, NotAllowed 62, WordBoundaryKind 56, ClassOperation 18, Conditional 8, Flag 7, Core(CompileLimit) 1, EmptyClass 1.

## H4 — fewer bugs

| format | built-in passes | patterns measured | core failures [95% CI] | core false accept | with strict vectors |
|---|---|---|---|---|---|
| uuid | true | 113 | 22.1% [15.5, 30.6] | 22.1% [15.5, 30.6] | 50.4% [41.4, 59.5] |
| ipv4 | true | 96 | 51.0% [41.2, 60.8] | 47.9% [38.2, 57.8] | 83.3% [74.6, 89.5] |
| hex_colour | true | 131 | 14.5% [9.5, 21.5] | 14.5% [9.5, 21.5] | 93.1% [87.5, 96.3] |
| full_date | true | 17 | 100.0% [81.6, 100.0] | 100.0% [81.6, 100.0] | 100.0% [81.6, 100.0] |
| semver | true | 93 | 24.7% [17.1, 34.4] | 24.7% [17.1, 34.4] | 96.8% [90.9, 98.9] |
| email | true | 381 | 35.7% [31.0, 40.6] | 28.3% [24.1, 33.1] | 85.8% [82.0, 89.0] |

No **host name** or **URL** rows: `extract.py` found no candidates for either, so neither format was measured.

## Things that failed, were skipped or look wrong

- **H1 bar missed**, consistently: the three medians are 2.154, 2.070, 2.147. The harness's controls all passed and the program exited 0: missing the bar is a result, not a harness failure.
- **PCRE2's slowest single search took 1,111 s** (`slowest_ns` = 1,110,923,282,932), despite the harness's match limit of 10,000,000. Cause, checked afterwards with `pcre2test` on PCRE2 10.42: the match limit counts per start position and restarts at each one, so an unanchored search of an N-character text can do about N times the limit (8,000 × 10⁷ for the long attack text) before it stops. With `a*a*a*b` and start optimisations off, the unanchored search needs exactly the same minimum match limit as the anchored one (3,277 / 23,427 / 176,852 for 25 / 50 / 100 characters), though it does the work at every start. This is a property of the H2 harness, not of SafeX, and it is most of why H2 took ~16 h. The harness at `eab5b41` documents it in `src/pcre2.rs` but does not yet bound it. SafeX's slowest run on those patterns was 260 ms.
- **full_date: 100% core failures** on only 17 measured patterns. As the README warns, H4's corpus validators come from shape detectors, not hand labels. Label a sample by hand before publishing this row.
- **The harness's `machine.cpu` reads `x86_64`** on Linux: it uses `sysctl` and then `uname -p`. The CPU model above comes from `lscpu`.
- **Repeat 3 started at load 1.09**, straight after repeat 2. Its median, 2.147, is in line with the full run's 2.154.
- Nothing was skipped. The full run used `full`, never `smoke`.

## Files

- `full/results.json`, `full/report.md`: the full run (H1, H2, H4).
- `h1-repeat-2/`, `h1-repeat-3/`: `run --full --only h1`, each with `results.json` and `report.md`.
- `logs/full-console.log`, `logs/h1-repeats.log`: console output; `logs/machine.txt`: `lscpu`, `nproc`, `free -g`, `uname -a`, governor and `uptime` before the run.

Every string in these files was checked mechanically against the corpus. The only overlaps are ordinary words and key names (`date`, `email`, `release`, …) and the harness's own iteration pattern.
