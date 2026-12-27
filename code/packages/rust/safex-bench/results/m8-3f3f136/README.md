# SafeX M8 benchmark — results for `3f3f136`

The final full run of `sh bench.sh full`. Aggregates only: no raw corpus pattern is in this directory, and `candidates.jsonl` and the corpora were not committed.

**Commit measured:** `3f3f136e5fdc39aa995db20c2a2cce9bbf708c69`, the head of PR #22667 at the time, built in release mode with features `pcre2,re2`. These numbers are for that commit and its harness.

**Dates (UTC):** full run 2026-12-26 06:22:10 → 18:46:36 (12 h 24 m). The console log does not time H1, H2 and H4 separately. Two H1 repeats were still running when this was written; they are not included here and will be added in a later commit.

**What changed since the first run** ([`a489b93`](../m8-a489b93/README.md)) that can move the numbers, from `git log a489b93..3f3f136e5f`:

- Harness, H1: the PikeVM baseline now has a literal-prefix prefilter; `is_match` and `find` are also timed on a dense miss text of near misses; each row is classified by what the PikeVM does on it, and only rows where it runs its VM, on the dense and hit texts, are judged; ratio intervals resample whole patterns.
- Engine (`safex-vm`): a start-character skip (`StartScan` / `SafeScan`, safe code only, no SIMD intrinsics; the crate has `#![forbid(unsafe_code)]`); a character class is tested by bit map or binary search; keyword lists are shared in a trie under leftmost-first where order cannot matter; `is_match` records no captures.
- Harness, H2: PCRE2 searches run in chunks of 256 start positions with an offset limit, with a 10 s deadline checked between chunks and the UTF check skipped after the first chunk (`NO_UTF_CHECK`); patterns holding `\G` or a backtracking verb keep one call. Engine errors are now counted instead of read as answers.

**The H1 ratios of the two runs do not measure the same thing** (different baseline, texts and judged rows). The harness README says they are not comparable; the side-by-side below is for the record.

## Machine and tools

| | |
|---|---|
| CPU | Intel(R) Xeon(R) Processor @ 2.10GHz, KVM guest (cloud VM) |
| Cores | 4 vCPUs, 1 thread per core, 1 socket (`nproc` = 4) |
| Memory | 15 GiB (`free -g`) |
| Kernel | Linux 6.18.44-fc-v5705 x86_64, SMP PREEMPT_DYNAMIC |
| CPU governor | not exposed (no `cpufreq` in the guest) |
| Load, full run | before 0.49 / 2.68 / 2.57 (the script waited for the 1-minute load to fall below 0.5; the longer averages were still decaying from a stopped run and the build); at the end 1.03 / 1.04 / 1.18 |
| Rust | rustc 1.100.0 (0ef1bc386 2026-11-09), cargo 1.100.0, release profile, `--locked` |
| PCRE2 | 10.42 (`pcre2-config --version`; Ubuntu `libpcre2-dev` 10.42-4ubuntu2.2) |
| RE2 | Ubuntu `libre2-dev` 20230301-3build1 |
| C++ / Python | g++ 13.3.0; Python 3.13.18 |
| Build env | `PCRE2_PREFIX=/usr RE2_PREFIX=/usr`, `FEATURES` default (`pcre2,re2`) |

During the full run this session did light status checks only (`tail`, `ps`, `uptime`, `/proc` reads, `gh api` calls). A `git merge` ran in another worktree at about 19:54 UTC, after the full run had ended and during H1 repeat 2; it does not affect the numbers here.

## Corpora (SHA-256 verified)

| file | SHA-256 |
|---|---|
| FSE'18 artifact zip (Zenodo 1294301) | `d90fee8a9fc5b8c74e53b3f22cce3777831dcb0bfe1fc77a346e7c474e67f3d7` |
| `LinguaFranca-FSE19-v1.0.zip` (Zenodo 3257777, served as record 3264018) | `6ded02eb97c0e51d88e3c60e59530d8b5229415b6b2d3e78554cccd1380fb68e` |
| `npm-uniquePatterns.json` | `47d7ab3dda64f26edfd6a8069992556564008319cae08be8f6c374ba2d0a2f5d` |
| `pypi-uniquePatterns.json` | `8be8f414313a270d1444f563e47055aa7dcda57d3c9f15ff6fcb0087f503bd4a` |

The same four hashes as the first run. `extract.py` produced the same counts: 349,559 npm and 63,343 PyPI candidates, plus format candidates email 714, ipv4 322, semver 309, hex_colour 183, uuid 172, full_date 51.

## H1 — speed

**Verdict: does not meet the bar.** The bar is that the median of SafeX time over the time of the PikeVM with a prefilter, on the judged rows, is at most 1.5. The median is **1.794 [1.606, 1.941]** and the report states `within the 1.5x bar: false`. The whole 95% interval of the pooled median is above 1.5.

| judged rows | median [95% CI] | rows | patterns |
|---|---|---|---|
| is_match_dense | 2.011 [1.855, 2.441] | 7 | 7 |
| find_dense | 1.929 [1.726, 2.158] | 7 | 7 |
| find_all | 1.651 [1.414, 1.881] | 53 | 53 |
| **all judged** | **1.794 [1.606, 1.941]** | 67 | 56 |
| all judged, workloads only | 1.892 [1.710, 2.025] | 18 | 7 |
| all judged, corpus only | 1.786 [1.532, 1.900] | 49 | 49 |

| rows not judged | median [95% CI] | rows | patterns |
|---|---|---|---|
| the PikeVM only scans | 3.050 [2.394, 4.563] | 327 | 108 |
| sparse text, the PikeVM runs its VM | 1.818 [1.544, 2.072] | 114 | 57 |
| the PikeVM gives up early (`idle`) | 245,381 [233,944, 275,303] | 142 | 50 |

The `idle` median is not a typo. These are rows of patterns with no usable prefilter (anchored ones) where the PikeVM steps less than half the text; on them SafeX takes about five orders of magnitude longer. The harness publishes this median so that a SafeX which walks the whole text there is seen. The cause was not investigated for this write-up.

**Controls:** 200 corpus patterns measured (251 tried, 51 not expressible by all engines; 102 of the 200 had a PikeVM prefilter), 0 failures, and every H1 control passed. Of the corpus rows, 49 were judged, 101 dropped as scan and 50 as idle. `safex_start_skip` is `null` for every workload: the harness does not yet ask SafeX whether a pattern has a skip.

**Growth** on `.*[^A-Z]|[A-Z]` over `AAAA…` (1 is linear): SafeX find 0.913, find_all 0.946. regex-meta, PikeVM, the lazy DFA and RE2 are about 1 on find (0.95–1.05) and 1.96–2.00 on find_all.

<details><summary>Full H1 tables from the full run's <code>report.md</code> (MB/s, compile time, judged rows, iteration)</summary>

### is_match, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 94816 [94767, 94846] |
| literal | regex-automata-hybrid | 592 [586, 604] |
| literal | regex-meta | 28098 [27983, 28188] |
| literal | regex-pikevm | 28935 [28597, 29044] |
| literal | safex | 31870 [31420, 32511] |
| keywords | re2 | 647 [642, 660] |
| keywords | regex-automata-hybrid | 568 [560, 572] |
| keywords | regex-meta | 241 [234, 266] |
| keywords | regex-pikevm | 9972 [9938, 10030] |
| keywords | safex | 8493 [8489, 8510] |
| date | re2 | 645 [644, 646] |
| date | regex-automata-hybrid | 538 [538, 539] |
| date | regex-meta | 92564 [92420, 95568] |
| date | regex-pikevm | 56.039 [54.264, 56.336] |
| date | safex | 8601 [8513, 8721] |
| ipv4 | re2 | 661 [646, 667] |
| ipv4 | regex-automata-hybrid | 539 [538, 539] |
| ipv4 | regex-meta | 587 [574, 599] |
| ipv4 | regex-pikevm | 16.580 [16.538, 16.605] |
| ipv4 | safex | 8484 [8481, 8487] |
| email-like | re2 | 643 [642, 646] |
| email-like | regex-automata-hybrid | 683 [682, 683] |
| email-like | regex-meta | 92362 [92222, 92470] |
| email-like | regex-pikevm | 34.387 [34.373, 34.430] |
| email-like | safex | 19.044 [18.896, 20.137] |
| hex-colour | re2 | 93897 [65970, 94621] |
| hex-colour | regex-automata-hybrid | 537 [532, 537] |
| hex-colour | regex-meta | 92266 [91966, 107831] |
| hex-colour | regex-pikevm | 91122 [79353, 94915] |
| hex-colour | safex | 29872 [29793, 29920] |
| log-captures | re2 | 814 [648, 822] |
| log-captures | regex-automata-hybrid | 660 [537, 686] |
| log-captures | regex-meta | 12495 [9990, 12669] |
| log-captures | regex-pikevm | 7621 [6139, 9677] |
| log-captures | safex | 18612 [18113, 18894] |
| suffix | re2 | 645 [645, 646] |
| suffix | regex-automata-hybrid | 538 [537, 539] |
| suffix | regex-meta | 547 [539, 552] |
| suffix | regex-pikevm | 35.105 [34.884, 35.560] |
| suffix | safex | 24.184 [24.163, 24.196] |
| quoted | re2 | 94415 [94208, 94518] |
| quoted | regex-automata-hybrid | 536 [534, 537] |
| quoted | regex-meta | 91776 [90727, 92049] |
| quoted | regex-pikevm | 68526 [59778, 89153] |
| quoted | safex | 30056 [30018, 30182] |
| digits | re2 | 823 [823, 823] |
| digits | regex-automata-hybrid | 686 [685, 687] |
| digits | regex-meta | 37832 [37395, 38100] |
| digits | regex-pikevm | 51567 [51362, 51638] |
| digits | safex | 8392 [8105, 9915] |
### find, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 94661 [94417, 94784] |
| literal | regex-automata-hybrid | 592 [587, 601] |
| literal | regex-meta | 28137 [27918, 28176] |
| literal | regex-pikevm | 28247 [27850, 28687] |
| literal | safex | 31748 [31249, 31885] |
| keywords | re2 | 640 [639, 641] |
| keywords | regex-automata-hybrid | 554 [539, 562] |
| keywords | regex-meta | 279 [270, 297] |
| keywords | regex-pikevm | 9948 [9938, 9993] |
| keywords | safex | 8512 [8507, 8518] |
| date | re2 | 650 [645, 663] |
| date | regex-automata-hybrid | 567 [556, 572] |
| date | regex-meta | 92234 [92030, 92362] |
| date | regex-pikevm | 47.678 [46.871, 48.233] |
| date | safex | 8501 [8494, 8509] |
| ipv4 | re2 | 647 [644, 661] |
| ipv4 | regex-automata-hybrid | 542 [539, 557] |
| ipv4 | regex-meta | 561 [551, 572] |
| ipv4 | regex-pikevm | 16.085 [16.015, 16.121] |
| ipv4 | safex | 8487 [8479, 8491] |
| email-like | re2 | 677 [667, 683] |
| email-like | regex-automata-hybrid | 568 [536, 646] |
| email-like | regex-meta | 92288 [92227, 92382] |
| email-like | regex-pikevm | 31.039 [31.018, 31.067] |
| email-like | safex | 18.482 [18.465, 19.626] |
| hex-colour | re2 | 93712 [93334, 94508] |
| hex-colour | regex-automata-hybrid | 535 [530, 537] |
| hex-colour | regex-meta | 91932 [91223, 92177] |
| hex-colour | regex-pikevm | 85520 [84533, 86863] |
| hex-colour | safex | 29803 [29717, 29832] |
| log-captures | re2 | 820 [810, 821] |
| log-captures | regex-automata-hybrid | 536 [519, 538] |
| log-captures | regex-meta | 9826 [9723, 9883] |
| log-captures | regex-pikevm | 9951 [9924, 9971] |
| log-captures | safex | 19526 [18937, 20320] |
| suffix | re2 | 646 [645, 663] |
| suffix | regex-automata-hybrid | 535 [535, 536] |
| suffix | regex-meta | 538 [538, 541] |
| suffix | regex-pikevm | 32.007 [31.948, 32.048] |
| suffix | safex | 23.595 [23.547, 23.614] |
| quoted | re2 | 94376 [93221, 121629] |
| quoted | regex-automata-hybrid | 522 [520, 533] |
| quoted | regex-meta | 91590 [90202, 92192] |
| quoted | regex-pikevm | 86959 [85288, 87614] |
| quoted | safex | 30015 [29967, 30135] |
| digits | re2 | 822 [821, 823] |
| digits | regex-automata-hybrid | 684 [683, 685] |
| digits | regex-meta | 37077 [36101, 37683] |
| digits | regex-pikevm | 51418 [50927, 51452] |
| digits | safex | 10174 [8511, 10639] |
### find_all, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 1566 [1560, 1569] |
| literal | regex-automata-hybrid | 546 [538, 552] |
| literal | regex-meta | 10793 [10771, 10821] |
| literal | regex-pikevm | 1465 [1429, 1481] |
| literal | safex | 380 [376, 382] |
| keywords | re2 | 351 [351, 352] |
| keywords | regex-automata-hybrid | 434 [433, 453] |
| keywords | regex-meta | 1541 [114, 1550] |
| keywords | regex-pikevm | 376 [373, 382] |
| keywords | safex | 230 [229, 243] |
| date | re2 | 343 [343, 351] |
| date | regex-automata-hybrid | 455 [450, 458] |
| date | regex-meta | 1137 [1134, 1143] |
| date | regex-pikevm | 36.183 [35.170, 36.866] |
| date | safex | 40.105 [40.014, 41.216] |
| ipv4 | re2 | 333 [330, 338] |
| ipv4 | regex-automata-hybrid | 414 [409, 420] |
| ipv4 | regex-meta | 369 [369, 369] |
| ipv4 | regex-pikevm | 13.855 [13.291, 14.327] |
| ipv4 | safex | 13.839 [13.806, 13.856] |
| email-like | re2 | 339 [335, 343] |
| email-like | regex-automata-hybrid | 397 [394, 399] |
| email-like | regex-meta | 870 [868, 894] |
| email-like | regex-pikevm | 27.570 [27.551, 29.100] |
| email-like | safex | 18.061 [17.712, 18.179] |
| hex-colour | re2 | 850 [751, 851] |
| hex-colour | regex-automata-hybrid | 435 [434, 442] |
| hex-colour | regex-meta | 1680 [1319, 1691] |
| hex-colour | regex-pikevm | 291 [286, 297] |
| hex-colour | safex | 217 [217, 218] |
| log-captures | re2 | 332 [331, 332] |
| log-captures | regex-automata-hybrid | 416 [413, 420] |
| log-captures | regex-meta | 754 [747, 762] |
| log-captures | regex-pikevm | 147 [146, 148] |
| log-captures | safex | 42.275 [42.166, 52.258] |
| suffix | re2 | 425 [425, 486] |
| suffix | regex-automata-hybrid | 463 [461, 464] |
| suffix | regex-meta | 436 [436, 436] |
| suffix | regex-pikevm | 35.372 [35.315, 35.465] |
| suffix | safex | 39.473 [31.831, 40.479] |
| quoted | re2 | 500 [493, 515] |
| quoted | regex-automata-hybrid | 347 [346, 363] |
| quoted | regex-meta | 859 [856, 862] |
| quoted | regex-pikevm | 130 [128, 141] |
| quoted | safex | 88.557 [88.340, 89.423] |
| digits | re2 | 86.523 [86.336, 86.782] |
| digits | regex-automata-hybrid | 201 [201, 202] |
| digits | regex-meta | 101 [96.126, 118] |
| digits | regex-pikevm | 67.927 [66.955, 68.071] |
| digits | safex | 23.162 [22.852, 23.358] |
### is_match_dense, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 1090 [1030, 1113] |
| literal | regex-automata-hybrid | 573 [572, 578] |
| literal | regex-meta | 4462 [4459, 4468] |
| literal | regex-pikevm | 3737 [3725, 3795] |
| literal | safex | 22.862 [22.803, 23.353] |
| keywords | re2 | 640 [639, 641] |
| keywords | regex-automata-hybrid | 558 [539, 572] |
| keywords | regex-meta | 1092 [1084, 1111] |
| keywords | regex-pikevm | 1134 [1117, 1142] |
| keywords | safex | 21.467 [20.931, 21.820] |
| date | re2 | 667 [646, 685] |
| date | regex-automata-hybrid | 572 [569, 583] |
| date | regex-meta | 538 [538, 540] |
| date | regex-pikevm | 32.606 [32.552, 33.633] |
| date | safex | 16.297 [16.242, 16.852] |
| ipv4 | re2 | 682 [670, 685] |
| ipv4 | regex-automata-hybrid | 556 [541, 570] |
| ipv4 | regex-meta | 539 [539, 539] |
| ipv4 | regex-pikevm | 9.277 [9.253, 9.296] |
| ipv4 | safex | 4.445 [4.442, 4.453] |
| email-like | re2 | 669 [645, 682] |
| email-like | regex-automata-hybrid | 534 [531, 535] |
| email-like | regex-meta | 264 [264, 265] |
| email-like | regex-pikevm | 37.284 [31.574, 37.405] |
| email-like | safex | 15.276 [15.269, 15.284] |
| hex-colour | re2 | 541 [536, 543] |
| hex-colour | regex-automata-hybrid | 538 [538, 538] |
| hex-colour | regex-meta | 536 [534, 549] |
| hex-colour | regex-pikevm | 37.779 [36.413, 45.004] |
| hex-colour | safex | 22.087 [22.011, 22.098] |
| log-captures | re2 | 648 [645, 822] |
| log-captures | regex-automata-hybrid | 539 [539, 542] |
| log-captures | regex-meta | 245 [244, 245] |
| log-captures | regex-pikevm | 31.467 [31.237, 31.665] |
| log-captures | safex | 16.961 [16.932, 16.991] |
| suffix | re2 | 645 [645, 646] |
| suffix | regex-automata-hybrid | 686 [685, 687] |
| suffix | regex-meta | 538 [537, 538] |
| suffix | regex-pikevm | 33.853 [33.553, 34.075] |
| suffix | safex | 16.831 [16.822, 16.850] |
| quoted | re2 | 538 [538, 679] |
| quoted | regex-automata-hybrid | 536 [535, 538] |
| quoted | regex-meta | 676 [537, 682] |
| quoted | regex-pikevm | 38.356 [37.696, 38.572] |
| quoted | safex | 14.416 [14.000, 14.717] |
| digits | re2 | 818 [814, 819] |
| digits | regex-automata-hybrid | 687 [686, 687] |
| digits | regex-meta | 48676 [48010, 50495] |
| digits | regex-pikevm | 38295 [37706, 38652] |
| digits | safex | 8346 [8261, 8423] |
### find_dense, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 1120 [1109, 1131] |
| literal | regex-automata-hybrid | 539 [538, 588] |
| literal | regex-meta | 4471 [4465, 4477] |
| literal | regex-pikevm | 3834 [3737, 3887] |
| literal | safex | 22.414 [22.361, 22.424] |
| keywords | re2 | 639 [638, 641] |
| keywords | regex-automata-hybrid | 555 [552, 565] |
| keywords | regex-meta | 1152 [1116, 1166] |
| keywords | regex-pikevm | 1085 [1080, 1102] |
| keywords | safex | 21.363 [21.261, 21.626] |
| date | re2 | 644 [643, 644] |
| date | regex-automata-hybrid | 537 [536, 537] |
| date | regex-meta | 538 [538, 553] |
| date | regex-pikevm | 29.213 [29.152, 29.442] |
| date | safex | 16.925 [16.487, 17.037] |
| ipv4 | re2 | 644 [643, 663] |
| ipv4 | regex-automata-hybrid | 540 [537, 544] |
| ipv4 | regex-meta | 562 [537, 591] |
| ipv4 | regex-pikevm | 9.201 [9.187, 9.221] |
| ipv4 | safex | 4.770 [4.507, 4.837] |
| email-like | re2 | 818 [699, 821] |
| email-like | regex-automata-hybrid | 534 [533, 535] |
| email-like | regex-meta | 264 [263, 264] |
| email-like | regex-pikevm | 32.166 [32.101, 32.212] |
| email-like | safex | 14.902 [14.893, 14.921] |
| hex-colour | re2 | 402 [399, 458] |
| hex-colour | regex-automata-hybrid | 537 [534, 543] |
| hex-colour | regex-meta | 550 [534, 561] |
| hex-colour | regex-pikevm | 28.626 [28.592, 28.718] |
| hex-colour | safex | 21.492 [21.472, 21.510] |
| log-captures | re2 | 644 [643, 644] |
| log-captures | regex-automata-hybrid | 536 [535, 538] |
| log-captures | regex-meta | 214 [208, 243] |
| log-captures | regex-pikevm | 25.782 [25.766, 25.805] |
| log-captures | safex | 10.400 [10.331, 10.415] |
| suffix | re2 | 643 [642, 644] |
| suffix | regex-automata-hybrid | 537 [537, 539] |
| suffix | regex-meta | 538 [537, 538] |
| suffix | regex-pikevm | 29.701 [29.576, 29.803] |
| suffix | safex | 16.771 [16.435, 16.958] |
| quoted | re2 | 534 [530, 535] |
| quoted | regex-automata-hybrid | 537 [536, 669] |
| quoted | regex-meta | 512 [505, 513] |
| quoted | regex-pikevm | 26.259 [25.872, 26.531] |
| quoted | safex | 13.379 [13.253, 13.419] |
| digits | re2 | 641 [640, 655] |
| digits | regex-automata-hybrid | 686 [685, 686] |
| digits | regex-meta | 38005 [37866, 38297] |
| digits | regex-pikevm | 37563 [36911, 50620] |
| digits | safex | 8467 [8455, 8476] |

### Compile time, microseconds

| pattern | safex_regex_dialect | safex_ir_with_ambiguity_check | safex_ir_without_ambiguity_check | regex_meta | regex_pikevm | verdict |
|---|---|---|---|---|---|---|
| literal | 1.73 | 5.77 | 1.08 | 1.95 | 3.34 | unambiguous |
| keywords | 6.62 | 34.77 | 3.83 | 33.63 | 40.74 | unambiguous |
| date | 10.25 | 25.28 | 4.38 | 220.23 | 97.81 | unambiguous |
| ipv4 | 12.28 | 138.37 | 8.72 | 76.83 | 29.40 | unambiguous |
| email-like | 4.06 | 11.39 | 2.80 | 53.40 | 6.13 | unambiguous |
| hex-colour | 2.25 | 8.85 | 1.47 | 29.05 | 4.60 | unambiguous |
| log-captures | 7.98 | 21.13 | 3.71 | 112.93 | 28.36 | unambiguous |
| suffix | 2.68 | 12.21 | 2.05 | 32.71 | 3.58 | unambiguous |
| quoted | 2.84 | 7.96 | 1.93 | 74.07 | 19.49 | unambiguous |
| digits | 1.99 | 4.56 | 1.71 | 41.25 | 28.03 | unambiguous |

### Rows: PikeVM work and which were judged

| pattern | prefilter | dense text | operation | PikeVM work | candidates | VM bytes | judged |
|---|---|---|---|---|---|---|---|
| literal | prefilter-exact | restarts | find | scan | 0 | 0 | false |
| literal | prefilter-exact | restarts | find_all | scan | 3356 | 20136 | false |
| literal | prefilter-exact | restarts | find_dense | scan | 0 | 0 | false |
| literal | prefilter-exact | restarts | is_match | scan | 0 | 0 | false |
| literal | prefilter-exact | restarts | is_match_dense | scan | 0 | 0 | false |
| keywords | prefilter-exact | restarts | find | scan | 0 | 0 | false |
| keywords | prefilter-exact | restarts | find_all | scan | 10365 | 69066 | false |
| keywords | prefilter-exact | restarts | find_dense | scan | 0 | 0 | false |
| keywords | prefilter-exact | restarts | is_match | scan | 0 | 0 | false |
| keywords | prefilter-exact | restarts | is_match_dense | scan | 0 | 0 | false |
| date | no-prefilter | restarts | find | vm | n/a | 1048576 | false |
| date | no-prefilter | restarts | find_all | vm | n/a | 1048576 | true |
| date | no-prefilter | restarts | find_dense | vm | n/a | 1048576 | true |
| date | no-prefilter | restarts | is_match | vm | n/a | 1048576 | false |
| date | no-prefilter | restarts | is_match_dense | vm | n/a | 1048576 | true |
| ipv4 | no-prefilter | restarts | find | vm | n/a | 1048576 | false |
| ipv4 | no-prefilter | restarts | find_all | vm | n/a | 1048576 | true |
| ipv4 | no-prefilter | restarts | find_dense | vm | n/a | 1048576 | true |
| ipv4 | no-prefilter | restarts | is_match | vm | n/a | 1048576 | false |
| ipv4 | no-prefilter | restarts | is_match_dense | vm | n/a | 1048576 | true |
| email-like | no-prefilter | restarts | find | vm | n/a | 1048576 | false |
| email-like | no-prefilter | restarts | find_all | vm | n/a | 1048576 | true |
| email-like | no-prefilter | restarts | find_dense | vm | n/a | 1048576 | true |
| email-like | no-prefilter | restarts | is_match | vm | n/a | 1048576 | false |
| email-like | no-prefilter | restarts | is_match_dense | vm | n/a | 1048576 | true |
| hex-colour | prefilter-inexact | restarts | find | scan | 0 | 0 | false |
| hex-colour | prefilter-inexact | restarts | find_all | scan | 11108 | 77756 | false |
| hex-colour | prefilter-inexact | restarts | find_dense | vm | 149797 | 1048576 | true |
| hex-colour | prefilter-inexact | restarts | is_match | scan | 0 | 0 | false |
| hex-colour | prefilter-inexact | restarts | is_match_dense | vm | 149797 | 1048576 | true |
| log-captures | prefilter-inexact | restarts | find | scan | 0 | 0 | false |
| log-captures | prefilter-inexact | restarts | find_all | scan | 11027 | 164175 | false |
| log-captures | prefilter-inexact | restarts | find_dense | vm | 80659 | 967913 | true |
| log-captures | prefilter-inexact | restarts | is_match | scan | 0 | 0 | false |
| log-captures | prefilter-inexact | restarts | is_match_dense | vm | 80659 | 967913 | true |
| suffix | no-prefilter | restarts | find | vm | n/a | 1048576 | false |
| suffix | no-prefilter | restarts | find_all | vm | n/a | 1048576 | true |
| suffix | no-prefilter | restarts | find_dense | vm | n/a | 1048576 | true |
| suffix | no-prefilter | restarts | is_match | vm | n/a | 1048576 | false |
| suffix | no-prefilter | restarts | is_match_dense | vm | n/a | 1048576 | true |
| quoted | prefilter-inexact | single-run | find | scan | 0 | 0 | false |
| quoted | prefilter-inexact | single-run | find_all | scan | 21934 | 151647 | false |
| quoted | prefilter-inexact | single-run | find_dense | vm | 1 | 1048576 | true |
| quoted | prefilter-inexact | single-run | is_match | scan | 0 | 0 | false |
| quoted | prefilter-inexact | single-run | is_match_dense | vm | 1 | 1048576 | true |
| digits | prefilter-exact | no-start | find | scan | 0 | 0 | false |
| digits | prefilter-exact | no-start | find_all | scan | 289942 | 289942 | false |
| digits | prefilter-exact | no-start | find_dense | scan | 0 | 0 | false |
| digits | prefilter-exact | no-start | is_match | scan | 0 | 0 | false |
| digits | prefilter-exact | no-start | is_match_dense | scan | 0 | 0 | false |

### Single search against all matches: `.*[^A-Z]\|[A-Z]` on AAAA

| engine | n | find, ns | find_all, ns |
|---|---|---|---|
| safex | 1000 | 94610 [86810, 100708] | 401292 [352518, 401903] |
| safex | 2000 | 109731 [109502, 110095] | 437470 [421759, 493006] |
| safex | 4000 | 260205 [240400, 282281] | 959732 [952119, 982534] |
| safex | 8000 | 629538 [448299, 745993] | 3189626 [3166901, 3197850] |
| safex | 16000 | 933790 [892214, 1113521] | 3939202 [3888393, 4014565] |
| regex-meta | 1000 | 2071 [2069, 2073] | 1025798 [1023791, 1026379] |
| regex-meta | 2000 | 3783 [3374, 3787] | 3833951 [3795685, 4037020] |
| regex-meta | 4000 | 7548 [7493, 7581] | 15624067 [15175806, 16938655] |
| regex-meta | 8000 | 15790 [15633, 15806] | 63224339 [63168972, 63290965] |
| regex-meta | 16000 | 29807 [27259, 29974] | 242019902 [239291473, 242838065] |
| regex-pikevm | 1000 | 35863 [34058, 36534] | 12374113 [12129495, 12652250] |
| regex-pikevm | 2000 | 45807 [41467, 65328] | 47983689 [47864677, 48163543] |
| regex-pikevm | 4000 | 163509 [161729, 166891] | 209232720 [198507267, 224542168] |
| regex-pikevm | 8000 | 191533 [190334, 198060] | 785355335 [769635581, 821210268] |
| regex-pikevm | 16000 | 675754 [675263, 676183] | 3170912960 [3094582649, 3494951574] |
| regex-automata-hybrid | 1000 | 1963 [1941, 1979] | 1009876 [978266, 1093041] |
| regex-automata-hybrid | 2000 | 3365 [3342, 3580] | 3779986 [3760098, 3812303] |
| regex-automata-hybrid | 4000 | 7515 [7491, 7574] | 14878115 [14835503, 14895232] |
| regex-automata-hybrid | 8000 | 16888 [14885, 17272] | 59814491 [59465958, 60103501] |
| regex-automata-hybrid | 16000 | 29750 [26794, 29801] | 237808784 [237509477, 238144985] |
| re2 | 1000 | 1815 [1790, 1992] | 879658 [877194, 887551] |
| re2 | 2000 | 3251 [3065, 3275] | 3333377 [3306086, 3385421] |
| re2 | 4000 | 5802 [5677, 6339] | 12850076 [12831852, 12893063] |
| re2 | 8000 | 12616 [12584, 12705] | 50566854 [50490446, 50764378] |
| re2 | 16000 | 25036 [24997, 25152] | 200162625 [179367110, 200521648] |

Growth exponents (1 is linear, 2 quadratic):

- safex: find 0.913, find_all 0.946
- regex-meta: find 0.976, find_all 1.981
- regex-pikevm: find 1.054, find_all 2.004
- regex-automata-hybrid: find 1.017, find_all 1.974
- re2: find 0.953, find_all 1.958

</details>

## H2 — safety

| | |
|---|---|
| Corpus patterns (npm + PyPI) | 412,902 |
| Translated by SafeX | 341,199 |
| Screened under PCRE2 | 404,918 (7,914 not accepted by PCRE2; 70 not screened because the deadline stopped them before they showed growth) |
| Super-linear on PCRE2 | **17,526** (5,094 of them hit a PCRE2 limit) |
| … of those, SafeX accepts | **11,719** |
| … of those, SafeX refuses | **5,807** |
| SafeX step-growth exponent on the accepted ones | largest 1.023; 0 above 1.2; 14 typed errors (growth unknown for those) |
| Bound `steps <= P x (N + 1)` | 14,796,609 runs, **0 violations**, worst steps/bound **0.999**, 74 typed budget errors |
| SafeX slowest run on those patterns | 246 ms |
| PCRE2 slowest single search | 388 s; 270 patterns were searched without a deadline |
| Controls | passed (`^(a+)+$` found as exponential, `^a+$` not) |

Refusal diagnostics on the super-linear patterns (one pattern can raise several): Lazy 5,632, Syntax 2,652, Lookahead 1,588, Backreference 429, EmptyIteration 328, Lookbehind 82, StackedQuantifier 76, NotAllowed 62, WordBoundaryKind 56, ClassOperation 16, Conditional 8, Flag 7, Core(CompileLimit) 1, EmptyClass 1.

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

## Compared with the first run (`a489b93`)

This is **one** full run here against **three** H1 runs there (one full and two H1 repeats). Run-to-run spread for this commit is not yet known.

### H1

| SafeX time / PikeVM time | first run, full run | this run |
|---|---|---|
| baseline | PikeVM, no prefilter | PikeVM with a prefilter |
| is_match | 2.351 [2.093, 2.817] (sparse miss text) | 2.011 [1.855, 2.441] (dense miss text) |
| find | 1.947 [1.734, 2.253] (sparse miss text) | 1.929 [1.726, 2.158] (dense miss text) |
| find_all | 2.253 [1.844, 2.695] | 1.651 [1.414, 1.881] |
| **overall** | **2.154 [2.004, 2.352]**, 630 rows | **1.794 [1.606, 1.941]**, 67 judged rows |
| verdict | does not meet the bar | does not meet the bar |

The first run's repeats gave overall medians of 2.070 [1.953, 2.191] and 2.147 [1.979, 2.444].

The hit text (`find_all`) and the sparse miss text are generated the same way in both runs. Workload `find_all` throughput in MB/s on the hit text (both full runs; medians):

| pattern | SafeX, first | SafeX, this | PikeVM, first (no prefilter) | PikeVM, this (prefilter where usable) |
|---|---|---|---|---|
| literal | 35.107 | 380 | 34.760 | 1465 |
| keywords | 5.260 | 230 | 27.446 | 376 |
| date | 11.691 | 40.105 | 23.434 | 36.183 |
| ipv4 | 4.481 | 13.839 | 10.436 | 13.855 |
| email-like | 9.949 | 18.061 | 21.824 | 27.570 |
| hex-colour | 22.636 | 217 | 34.622 | 291 |
| log-captures | 9.115 | 42.275 | 24.149 | 147 |
| suffix | 14.917 | 39.473 | 26.127 | 35.372 |
| quoted | 24.163 | 88.557 | 29.615 | 130 |
| digits | 10.296 | 23.162 | 23.188 | 67.927 |

Do not read these throughput columns as the effect of the code changes alone. Engines that this work did not change are also faster in this run: for example RE2 `find_all` on `literal` went from 1058 to 1566 MB/s, and many compile times (`regex` included) are lower. The cause was not determined. The ratios in the first table are taken within one run.

### H2

| | first run | this run |
|---|---|---|
| screened under PCRE2 | 404,988 | 404,918 |
| not screened (deadline) | no deadline | 70 |
| super-linear on PCRE2 | 17,725 | 17,526 |
| … at a PCRE2 limit | 5,206 | 5,094 |
| … SafeX accepts | 11,828 | 11,719 |
| … SafeX refuses | 5,897 | 5,807 |
| largest SafeX step-growth exponent | 1.023 | 1.023 |
| bound runs / violations | 14,796,936 / 0 | 14,796,609 / 0 |
| worst steps/bound | 0.999 | 0.999 |
| SafeX slowest run | 260 ms | 246 ms |
| PCRE2 slowest search | 1,111 s | 388 s |

Translated patterns (341,199), patterns PCRE2 does not accept (7,914), typed errors (14) and typed budget errors (74) are the same. The 70 unscreened patterns account for the difference in the screened count. Why the super-linear count fell by 199 was not broken down.

### H4

The H4 results in the two `results.json` files are identical.

### Duration

First full run: 20 h 03 m. This one: 12 h 24 m.

## Things that failed, were skipped or look wrong

- **H1 bar missed**: 1.794 against 1.5. The `find_all` interval, [1.414, 1.881], includes 1.5; the pooled one does not. The harness's controls passed and the program exited 0: missing the bar is a result, not a harness failure.
- **The judged set is small**: 67 rows from 56 patterns, against 630 rows in the first run.
- **The `idle` rows**, above: SafeX is about 245,000 times the PikeVM's time on them. Not judged, and not explained here.
- **PCRE2's slowest search took 388 s** although the deadline is 10 s. The harness bounds a search only between chunks, and not at all for the 270 patterns it searches in one call; which of the two this search was is not recorded in the aggregates.
- **full_date: 100% core failures** on only 17 measured patterns. H4's corpus validators come from shape detectors, not hand labels. Label a sample by hand before publishing this row.
- **The harness's `machine.cpu` reads `x86_64`** on Linux. The CPU model above comes from `lscpu`.
- The run used `full`, never `smoke`.

## Files

- `full/results.json`, `full/report.md`: the full run (H1, H2, H4).
- `logs/full-console.log`: console output of the full run (cut at its `full end` line; the lines after it belong to the repeats); `logs/machine.txt`: `lscpu`, `nproc`, `free -g`, `uname -a`, governor, tool versions and `uptime` before the run.

The files in this directory were checked mechanically against the corpus: no file contains a candidate pattern of 12 or more characters except where the corpus happens to hold an ordinary string that these files also use (four short English phrases in this README, the `load average:` text of `uptime`, and a run of spaces). Each was reviewed by hand; none is a corpus pattern copied into these results.
