# SafeX evaluation results

## Machine

- cores: 4
- cpu: x86_64
- engines: {"pcre2":true,"re2":true}
- os: Linux 6.18.44-fc-v5705 x86_64
- profile: release
- rustc: rustc 1.100.0 (0ef1bc386 2026-11-09)
- uptime_and_load_at_start: 10:57:04 up 23:58,  0 user,  load average: 1.09, 1.03, 1.01

## H1: speed

Haystacks of 1048576 bytes. SafeX budgets are raised for throughput. Medians with 95% confidence intervals.

### is_match, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 57959 [57626, 58612] |
| literal | regex-automata-hybrid | 538 [537, 538] |
| literal | regex-meta | 26652 [26319, 27394] |
| literal | regex-pikevm | 31.834 [30.828, 35.584] |
| literal | safex | 35.412 [34.106, 36.329] |
| keywords | re2 | 628 [619, 639] |
| keywords | regex-automata-hybrid | 535 [533, 537] |
| keywords | regex-meta | 8527 [5676, 9535] |
| keywords | regex-pikevm | 38.883 [38.197, 39.071] |
| keywords | safex | 8.917 [8.525, 9.393] |
| date | re2 | 663 [637, 773] |
| date | regex-automata-hybrid | 537 [534, 538] |
| date | regex-meta | 90117 [89471, 90686] |
| date | regex-pikevm | 58.306 [56.661, 64.196] |
| date | safex | 17.171 [15.261, 17.813] |
| ipv4 | re2 | 648 [646, 654] |
| ipv4 | regex-automata-hybrid | 535 [531, 543] |
| ipv4 | regex-meta | 560 [487, 595] |
| ipv4 | regex-pikevm | 17.322 [16.891, 17.841] |
| ipv4 | safex | 8.451 [8.221, 8.522] |
| email-like | re2 | 509 [490, 520] |
| email-like | regex-automata-hybrid | 480 [480, 481] |
| email-like | regex-meta | 50258 [49469, 52396] |
| email-like | regex-pikevm | 20.074 [19.116, 20.421] |
| email-like | safex | 9.518 [9.357, 9.621] |
| hex-colour | re2 | 52622 [51953, 53336] |
| hex-colour | regex-automata-hybrid | 480 [479, 482] |
| hex-colour | regex-meta | 54269 [53448, 57577] |
| hex-colour | regex-pikevm | 33.059 [32.512, 33.207] |
| hex-colour | safex | 37.085 [36.096, 37.808] |
| log-captures | re2 | 553 [517, 567] |
| log-captures | regex-automata-hybrid | 528 [520, 534] |
| log-captures | regex-meta | 5485 [5211, 5781] |
| log-captures | regex-pikevm | 31.644 [28.364, 34.820] |
| log-captures | safex | 9.848 [7.957, 11.495] |
| suffix | re2 | 508 [503, 518] |
| suffix | regex-automata-hybrid | 474 [463, 479] |
| suffix | regex-meta | 614 [608, 615] |
| suffix | regex-pikevm | 20.300 [19.402, 20.936] |
| suffix | safex | 10.509 [10.135, 11.032] |
| quoted | re2 | 55866 [55527, 55991] |
| quoted | regex-automata-hybrid | 476 [476, 477] |
| quoted | regex-meta | 51303 [50048, 52396] |
| quoted | regex-pikevm | 55.750 [55.172, 56.498] |
| quoted | safex | 20.138 [18.889, 20.600] |
| digits | re2 | 626 [602, 642] |
| digits | regex-automata-hybrid | 537 [518, 565] |
| digits | regex-meta | 44888 [42770, 46376] |
| digits | regex-pikevm | 35.546 [35.109, 37.333] |
| digits | safex | 26.129 [25.956, 39.102] |
### find, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 58501 [56870, 59752] |
| literal | regex-automata-hybrid | 534 [524, 536] |
| literal | regex-meta | 27355 [26783, 27847] |
| literal | regex-pikevm | 30.515 [29.574, 36.177] |
| literal | safex | 35.798 [35.420, 36.609] |
| keywords | re2 | 604 [601, 606] |
| keywords | regex-automata-hybrid | 540 [536, 550] |
| keywords | regex-meta | 10306 [10141, 10531] |
| keywords | regex-pikevm | 35.366 [31.354, 40.171] |
| keywords | safex | 8.782 [8.590, 8.835] |
| date | re2 | 623 [613, 640] |
| date | regex-automata-hybrid | 542 [535, 557] |
| date | regex-meta | 86743 [84298, 90450] |
| date | regex-pikevm | 49.237 [47.851, 53.894] |
| date | safex | 14.571 [14.449, 14.615] |
| ipv4 | re2 | 517 [491, 636] |
| ipv4 | regex-automata-hybrid | 546 [504, 553] |
| ipv4 | regex-meta | 535 [521, 557] |
| ipv4 | regex-pikevm | 15.706 [14.948, 16.438] |
| ipv4 | safex | 7.987 [5.291, 8.415] |
| email-like | re2 | 522 [513, 541] |
| email-like | regex-automata-hybrid | 610 [608, 611] |
| email-like | regex-meta | 52889 [52096, 53706] |
| email-like | regex-pikevm | 18.140 [17.826, 18.407] |
| email-like | safex | 9.598 [9.174, 10.044] |
| hex-colour | re2 | 51609 [51106, 52622] |
| hex-colour | regex-automata-hybrid | 475 [471, 507] |
| hex-colour | regex-meta | 85310 [79086, 87633] |
| hex-colour | regex-pikevm | 28.370 [28.177, 28.499] |
| hex-colour | safex | 36.493 [30.688, 37.359] |
| log-captures | re2 | 549 [546, 551] |
| log-captures | regex-automata-hybrid | 508 [501, 521] |
| log-captures | regex-meta | 5910 [5817, 5953] |
| log-captures | regex-pikevm | 29.208 [26.859, 33.483] |
| log-captures | safex | 7.203 [6.869, 7.625] |
| suffix | re2 | 515 [502, 524] |
| suffix | regex-automata-hybrid | 468 [457, 475] |
| suffix | regex-meta | 607 [496, 612] |
| suffix | regex-pikevm | 16.879 [16.564, 17.471] |
| suffix | safex | 10.016 [9.821, 10.306] |
| quoted | re2 | 57970 [56651, 59511] |
| quoted | regex-automata-hybrid | 469 [466, 471] |
| quoted | regex-meta | 54936 [51827, 68828] |
| quoted | regex-pikevm | 47.095 [34.369, 47.888] |
| quoted | safex | 19.996 [19.481, 20.681] |
| digits | re2 | 626 [619, 627] |
| digits | regex-automata-hybrid | 493 [488, 503] |
| digits | regex-meta | 35194 [34407, 36904] |
| digits | regex-pikevm | 48.116 [45.880, 48.726] |
| digits | safex | 30.094 [29.593, 31.168] |
### find_all, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 1101 [1082, 1156] |
| literal | regex-automata-hybrid | 456 [455, 457] |
| literal | regex-meta | 7866 [7391, 8222] |
| literal | regex-pikevm | 30.624 [30.577, 30.675] |
| literal | safex | 33.071 [32.129, 33.748] |
| keywords | re2 | 283 [281, 285] |
| keywords | regex-automata-hybrid | 423 [418, 429] |
| keywords | regex-meta | 1408 [1385, 1442] |
| keywords | regex-pikevm | 37.104 [30.806, 39.735] |
| keywords | safex | 8.535 [8.209, 8.836] |
| date | re2 | 279 [276, 288] |
| date | regex-automata-hybrid | 427 [418, 438] |
| date | regex-meta | 1123 [1092, 1146] |
| date | regex-pikevm | 37.354 [36.534, 38.095] |
| date | safex | 13.522 [12.329, 15.886] |
| ipv4 | re2 | 207 [204, 210] |
| ipv4 | regex-automata-hybrid | 315 [313, 317] |
| ipv4 | regex-meta | 353 [349, 360] |
| ipv4 | regex-pikevm | 12.376 [11.983, 12.725] |
| ipv4 | safex | 3.594 [3.496, 3.737] |
| email-like | re2 | 225 [221, 229] |
| email-like | regex-automata-hybrid | 388 [314, 396] |
| email-like | regex-meta | 564 [552, 576] |
| email-like | regex-pikevm | 16.964 [16.742, 17.469] |
| email-like | safex | 8.787 [8.665, 8.932] |
| hex-colour | re2 | 407 [396, 455] |
| hex-colour | regex-automata-hybrid | 336 [332, 345] |
| hex-colour | regex-meta | 1110 [948, 1182] |
| hex-colour | regex-pikevm | 26.942 [26.653, 27.250] |
| hex-colour | safex | 19.937 [19.599, 20.308] |
| log-captures | re2 | 243 [236, 253] |
| log-captures | regex-automata-hybrid | 326 [324, 329] |
| log-captures | regex-meta | 467 [464, 469] |
| log-captures | regex-pikevm | 31.234 [30.268, 34.715] |
| log-captures | safex | 6.206 [6.000, 6.541] |
| suffix | re2 | 307 [304, 311] |
| suffix | regex-automata-hybrid | 365 [362, 369] |
| suffix | regex-meta | 359 [356, 370] |
| suffix | regex-pikevm | 20.753 [20.171, 21.287] |
| suffix | safex | 12.028 [11.859, 12.514] |
| quoted | re2 | 337 [331, 339] |
| quoted | regex-automata-hybrid | 364 [340, 388] |
| quoted | regex-meta | 604 [594, 621] |
| quoted | regex-pikevm | 24.614 [24.567, 24.701] |
| quoted | safex | 15.872 [15.611, 16.110] |
| digits | re2 | 48.635 [48.309, 49.130] |
| digits | regex-automata-hybrid | 111 [105, 137] |
| digits | regex-meta | 97.437 [95.521, 98.217] |
| digits | regex-pikevm | 31.209 [28.822, 33.393] |
| digits | safex | 15.129 [14.690, 18.122] |

### Compile time, microseconds

| pattern | safex_regex_dialect | safex_ir_with_ambiguity_check | safex_ir_without_ambiguity_check | regex_meta | regex_pikevm | verdict |
|---|---|---|---|---|---|---|
| literal | 3.10 | 9.26 | 1.04 | 3.07 | 3.91 | unambiguous |
| keywords | 9.20 | 51.18 | 6.06 | 42.84 | 17.28 | unambiguous |
| date | 16.00 | 33.49 | 3.56 | 241.50 | 142.20 | unambiguous |
| ipv4 | 26.31 | 276.84 | 15.81 | 170.48 | 33.89 | unambiguous |
| email-like | 7.48 | 21.83 | 4.09 | 88.23 | 8.02 | unambiguous |
| hex-colour | 2.71 | 9.14 | 1.92 | 31.21 | 4.41 | unambiguous |
| log-captures | 11.62 | 35.65 | 5.69 | 188.28 | 16.58 | unambiguous |
| suffix | 4.31 | 21.08 | 2.97 | 52.61 | 5.35 | unambiguous |
| quoted | 4.46 | 10.28 | 2.12 | 124.67 | 34.30 | unambiguous |
| digits | 2.63 | 6.47 | 2.31 | 54.49 | 3.50 | unambiguous |

### SafeX time over PikeVM time, median of ratios

- is_match: 2.410 [1.978, 2.878]
- find: 2.011 [1.788, 2.386]
- find_all: 2.155 [1.869, 2.545]
- all_searches: 2.147 [1.979, 2.444]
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
| safex | 1000 | 82647 [82210, 82935] | 345016 [339651, 436392] |
| safex | 2000 | 185471 [185394, 185615] | 534822 [489846, 771452] |
| safex | 4000 | 419922 [418583, 421207] | 888266 [877834, 922567] |
| safex | 8000 | 423555 [414873, 439628] | 1852773 [1835010, 2000952] |
| safex | 16000 | 1667861 [1661525, 1672149] | 6645940 [6628764, 6658346] |
| regex-meta | 1000 | 2124 [2110, 2135] | 1043237 [1039225, 1077290] |
| regex-meta | 2000 | 3049 [3035, 3167] | 3732643 [3164350, 3860614] |
| regex-meta | 4000 | 7548 [7520, 7578] | 15105996 [15018489, 15310223] |
| regex-meta | 8000 | 14992 [14697, 15546] | 58391114 [57677326, 59150417] |
| regex-meta | 16000 | 30877 [30792, 30928] | 246182729 [245575588, 246569784] |
| regex-pikevm | 1000 | 41109 [39924, 41482] | 12844085 [12565230, 13885648] |
| regex-pikevm | 2000 | 57360 [52379, 64106] | 51495023 [50062810, 52145876] |
| regex-pikevm | 4000 | 92290 [86630, 98356] | 194302960 [191615209, 195229979] |
| regex-pikevm | 8000 | 198551 [197051, 201941] | 853223092 [815458763, 1249177248] |
| regex-pikevm | 16000 | 374632 [369491, 377459] | 3182520939 [3109563875, 3433926919] |
| regex-automata-hybrid | 1000 | 1928 [1917, 2012] | 982041 [981278, 982626] |
| regex-automata-hybrid | 2000 | 3726 [3649, 3810] | 3776658 [3720982, 3819834] |
| regex-automata-hybrid | 4000 | 7498 [7455, 7523] | 14917707 [14899157, 14941134] |
| regex-automata-hybrid | 8000 | 14698 [14579, 14891] | 58054079 [57165915, 58408636] |
| regex-automata-hybrid | 16000 | 23414 [23387, 23452] | 228417326 [224780568, 237359913] |
| re2 | 1000 | 1871 [1870, 1871] | 983598 [983129, 984050] |
| re2 | 2000 | 3341 [2817, 3492] | 3482889 [3434466, 3647458] |
| re2 | 4000 | 6394 [6366, 6437] | 12889871 [12500063, 13107164] |
| re2 | 8000 | 13453 [12847, 13614] | 55017162 [54911192, 55106714] |
| re2 | 16000 | 23823 [23630, 24049] | 200553758 [200400481, 201137604] |

Growth exponents (1 is linear, 2 quadratic):

- safex: find 0.986, find_all 1.033
- regex-meta: find 1.002, find_all 1.973
- regex-pikevm: find 0.817, find_all 1.996
- regex-automata-hybrid: find 0.918, find_all 1.967
- re2: find 0.935, find_all 1.932
