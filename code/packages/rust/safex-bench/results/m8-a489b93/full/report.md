# SafeX evaluation results

## Machine

- cores: 4
- cpu: x86_64
- engines: {"pcre2":true,"re2":true}
- os: Linux 6.18.44-fc-v5705 x86_64
- profile: release
- rustc: rustc 1.100.0 (0ef1bc386 2026-11-09)
- uptime_and_load_at_start: 10:59:29 up 1 min,  0 user,  load average: 0.25, 0.07, 0.02

## H1: speed

Haystacks of 1048576 bytes. SafeX budgets are raised for throughput. Medians with 95% confidence intervals.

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

### SafeX time over PikeVM time, median of ratios

- is_match: 2.351 [2.093, 2.817]
- find: 1.947 [1.734, 2.253]
- find_all: 2.253 [1.844, 2.695]
- all_searches: 2.154 [2.004, 2.352]
- within the 1.5x bar: false

The DFA engines (regex-meta, regex-automata-hybrid) are reported above; no parity with them is claimed.

### Corpus patterns

- available: 63343
- tried: 251
- not_expressible_by_all: 51
- measured: 200
- failures: 0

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

## H2: safety

- patterns: 412902
- translated by SafeX: 341199
- attack strings: generated by this harness; the FSE18 artifact ships patterns only

### Modelled bound

- formula: steps <= P x (N + 1)
- runs: 14796936
- typed_budget_errors: 74
- violations: 0
- worst_steps_over_bound: 0.999

### Backtracking engine (PCRE2)

- controls: {"exponential_pattern_found":true,"linear_pattern_found":false,"passed":true}
- not_accepted_by_it: 7914
- of_those_at_its_limit: 5206
- rejection_codes: {"Backreference":441,"ClassOperation":18,"Conditional":8,"Core(CompileLimit)":1,"EmptyClass":1,"EmptyIteration":329,"Flag":7,"Lazy":5678,"Lookahead":1634,"Lookbehind":82,"NotAllowed":62,"StackedQuantifier":76,"Syntax":2700,"WordBoundaryKind":56}
- safex_largest_step_growth_exponent: 1.023
- safex_slowest_ns: 259814705
- safex_step_growth_above_1_2: 0
- safex_typed_errors_on_them: 14
- screened: 404988
- slowest_ns: 1110923282932
- super_linear: 17725
- super_linear_compiled_by_safex: 11828
- super_linear_rejected_by_safex: 5897

## H4: fewer bugs

| format | built-in passes | patterns measured | core failures [95% CI] | core false accept | with strict vectors |
|---|---|---|---|---|---|
| uuid | true | 113 | 22.1% [15.5, 30.6] | 22.1% [15.5, 30.6] | 50.4% [41.4, 59.5] |
| ipv4 | true | 96 | 51.0% [41.2, 60.8] | 47.9% [38.2, 57.8] | 83.3% [74.6, 89.5] |
| hex_colour | true | 131 | 14.5% [9.5, 21.5] | 14.5% [9.5, 21.5] | 93.1% [87.5, 96.3] |
| full_date | true | 17 | 100.0% [81.6, 100.0] | 100.0% [81.6, 100.0] | 100.0% [81.6, 100.0] |
| semver | true | 93 | 24.7% [17.1, 34.4] | 24.7% [17.1, 34.4] | 96.8% [90.9, 98.9] |
| email | true | 381 | 35.7% [31.0, 40.6] | 28.3% [24.1, 33.1] | 85.8% [82.0, 89.0] |
