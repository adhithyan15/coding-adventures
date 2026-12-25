# SafeX evaluation results

## Machine

- cores: 4
- cpu: x86_64
- engines: {"pcre2":true,"re2":true}
- os: Linux 6.18.44-fc-v5705 x86_64
- profile: release
- rustc: rustc 1.100.0 (0ef1bc386 2026-11-09)
- uptime_and_load_at_start: 07:03:03 up 20:04,  0 user,  load average: 0.37, 0.82, 0.94

## H1: speed

Haystacks of 1048576 bytes. SafeX budgets are raised for throughput. Medians with 95% confidence intervals.

### is_match, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 60679 [60594, 60732] |
| literal | regex-automata-hybrid | 517 [516, 518] |
| literal | regex-meta | 28701 [27943, 28848] |
| literal | regex-pikevm | 38.538 [32.208, 39.323] |
| literal | safex | 33.151 [26.596, 35.843] |
| keywords | re2 | 639 [634, 644] |
| keywords | regex-automata-hybrid | 567 [560, 570] |
| keywords | regex-meta | 8839 [7389, 9906] |
| keywords | regex-pikevm | 50.065 [48.502, 50.867] |
| keywords | safex | 7.980 [7.068, 8.412] |
| date | re2 | 633 [631, 635] |
| date | regex-automata-hybrid | 680 [664, 682] |
| date | regex-meta | 122163 [121935, 122285] |
| date | regex-pikevm | 36.412 [32.215, 53.908] |
| date | safex | 14.638 [14.566, 15.272] |
| ipv4 | re2 | 601 [601, 633] |
| ipv4 | regex-automata-hybrid | 538 [537, 566] |
| ipv4 | regex-meta | 681 [676, 683] |
| ipv4 | regex-pikevm | 17.967 [17.558, 18.050] |
| ipv4 | safex | 8.574 [8.484, 8.662] |
| email-like | re2 | 627 [598, 717] |
| email-like | regex-automata-hybrid | 534 [512, 542] |
| email-like | regex-meta | 71099 [57008, 72410] |
| email-like | regex-pikevm | 22.606 [22.332, 22.757] |
| email-like | safex | 18.330 [17.885, 18.501] |
| hex-colour | re2 | 93629 [93058, 94096] |
| hex-colour | regex-automata-hybrid | 564 [558, 568] |
| hex-colour | regex-meta | 51985 [50131, 53084] |
| hex-colour | regex-pikevm | 55.948 [55.316, 56.722] |
| hex-colour | safex | 37.116 [36.714, 37.162] |
| log-captures | re2 | 681 [665, 684] |
| log-captures | regex-automata-hybrid | 557 [538, 571] |
| log-captures | regex-meta | 9895 [9883, 9900] |
| log-captures | regex-pikevm | 47.387 [46.688, 48.835] |
| log-captures | safex | 13.188 [12.798, 13.663] |
| suffix | re2 | 624 [624, 625] |
| suffix | regex-automata-hybrid | 533 [531, 536] |
| suffix | regex-meta | 622 [538, 683] |
| suffix | regex-pikevm | 33.618 [33.424, 33.707] |
| suffix | safex | 24.117 [23.979, 24.170] |
| quoted | re2 | 92898 [92598, 93166] |
| quoted | regex-automata-hybrid | 685 [681, 685] |
| quoted | regex-meta | 90018 [89081, 90667] |
| quoted | regex-pikevm | 57.185 [56.177, 58.008] |
| quoted | safex | 36.946 [36.421, 37.150] |
| digits | re2 | 587 [586, 587] |
| digits | regex-automata-hybrid | 501 [497, 512] |
| digits | regex-meta | 38260 [37808, 38464] |
| digits | regex-pikevm | 56.263 [48.998, 56.899] |
| digits | safex | 33.577 [33.473, 33.633] |
### find, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 64939 [61325, 68026] |
| literal | regex-automata-hybrid | 536 [514, 543] |
| literal | regex-meta | 28889 [28740, 28958] |
| literal | regex-pikevm | 30.063 [28.924, 33.154] |
| literal | safex | 36.231 [35.802, 36.888] |
| keywords | re2 | 641 [633, 643] |
| keywords | regex-automata-hybrid | 534 [529, 549] |
| keywords | regex-meta | 5637 [5566, 5767] |
| keywords | regex-pikevm | 41.905 [37.195, 42.749] |
| keywords | safex | 8.697 [8.266, 8.992] |
| date | re2 | 651 [639, 666] |
| date | regex-automata-hybrid | 532 [530, 533] |
| date | regex-meta | 86151 [37807, 91181] |
| date | regex-pikevm | 61.079 [59.443, 61.273] |
| date | safex | 14.936 [14.836, 15.088] |
| ipv4 | re2 | 591 [590, 592] |
| ipv4 | regex-automata-hybrid | 532 [528, 533] |
| ipv4 | regex-meta | 562 [534, 576] |
| ipv4 | regex-pikevm | 17.450 [10.113, 17.823] |
| ipv4 | safex | 8.418 [8.182, 8.610] |
| email-like | re2 | 602 [601, 605] |
| email-like | regex-automata-hybrid | 503 [502, 506] |
| email-like | regex-meta | 68761 [68686, 68830] |
| email-like | regex-pikevm | 20.728 [20.640, 21.043] |
| email-like | safex | 18.551 [18.327, 18.592] |
| hex-colour | re2 | 97052 [95389, 97379] |
| hex-colour | regex-automata-hybrid | 574 [568, 583] |
| hex-colour | regex-meta | 50780 [50223, 52823] |
| hex-colour | regex-pikevm | 32.322 [32.139, 39.953] |
| hex-colour | safex | 25.891 [25.307, 29.215] |
| log-captures | re2 | 686 [682, 693] |
| log-captures | regex-automata-hybrid | 564 [554, 567] |
| log-captures | regex-meta | 9876 [9840, 9895] |
| log-captures | regex-pikevm | 38.690 [38.233, 39.190] |
| log-captures | safex | 12.786 [12.332, 12.870] |
| suffix | re2 | 621 [621, 622] |
| suffix | regex-automata-hybrid | 533 [532, 534] |
| suffix | regex-meta | 684 [583, 685] |
| suffix | regex-pikevm | 31.307 [31.263, 31.404] |
| suffix | safex | 11.000 [10.941, 11.178] |
| quoted | re2 | 91146 [89777, 92001] |
| quoted | regex-automata-hybrid | 532 [491, 667] |
| quoted | regex-meta | 91312 [91060, 92990] |
| quoted | regex-pikevm | 50.605 [50.018, 52.511] |
| quoted | safex | 37.248 [36.778, 38.205] |
| digits | re2 | 641 [626, 666] |
| digits | regex-automata-hybrid | 507 [506, 509] |
| digits | regex-meta | 38647 [38544, 38922] |
| digits | regex-pikevm | 40.114 [32.236, 45.189] |
| digits | safex | 31.278 [31.157, 39.033] |
### find_all, MB/s

| pattern | engine | MB/s |
|---|---|---|
| literal | re2 | 1142 [1131, 1360] |
| literal | regex-automata-hybrid | 462 [461, 463] |
| literal | regex-meta | 8676 [8383, 8888] |
| literal | regex-pikevm | 30.241 [29.926, 30.478] |
| literal | safex | 34.771 [34.143, 35.294] |
| keywords | re2 | 352 [351, 353] |
| keywords | regex-automata-hybrid | 431 [425, 439] |
| keywords | regex-meta | 1523 [1371, 1553] |
| keywords | regex-pikevm | 44.644 [43.234, 47.428] |
| keywords | safex | 5.305 [5.252, 5.387] |
| date | re2 | 344 [342, 346] |
| date | regex-automata-hybrid | 432 [421, 442] |
| date | regex-meta | 1192 [1148, 1213] |
| date | regex-pikevm | 46.217 [46.058, 46.284] |
| date | safex | 12.243 [12.162, 12.473] |
| ipv4 | re2 | 246 [246, 246] |
| ipv4 | regex-automata-hybrid | 357 [340, 360] |
| ipv4 | regex-meta | 344 [340, 365] |
| ipv4 | regex-pikevm | 10.480 [10.449, 13.187] |
| ipv4 | safex | 6.622 [6.347, 6.689] |
| email-like | re2 | 267 [266, 269] |
| email-like | regex-automata-hybrid | 340 [339, 353] |
| email-like | regex-meta | 800 [797, 801] |
| email-like | regex-pikevm | 19.295 [19.182, 19.525] |
| email-like | safex | 12.206 [10.251, 12.625] |
| hex-colour | re2 | 828 [806, 842] |
| hex-colour | regex-automata-hybrid | 463 [446, 482] |
| hex-colour | regex-meta | 1143 [911, 1262] |
| hex-colour | regex-pikevm | 31.524 [30.887, 33.705] |
| hex-colour | safex | 22.346 [21.875, 28.761] |
| log-captures | re2 | 340 [334, 347] |
| log-captures | regex-automata-hybrid | 441 [440, 444] |
| log-captures | regex-meta | 460 [456, 808] |
| log-captures | regex-pikevm | 38.026 [37.667, 38.232] |
| log-captures | safex | 13.171 [10.509, 13.365] |
| suffix | re2 | 449 [370, 529] |
| suffix | regex-automata-hybrid | 456 [452, 458] |
| suffix | regex-meta | 443 [434, 460] |
| suffix | regex-pikevm | 36.272 [36.116, 37.837] |
| suffix | safex | 22.118 [21.450, 27.285] |
| quoted | re2 | 504 [504, 507] |
| quoted | regex-automata-hybrid | 397 [390, 416] |
| quoted | regex-meta | 918 [879, 920] |
| quoted | regex-pikevm | 42.978 [42.496, 43.232] |
| quoted | safex | 31.845 [28.379, 36.200] |
| digits | re2 | 44.503 [43.957, 45.988] |
| digits | regex-automata-hybrid | 115 [112, 117] |
| digits | regex-meta | 106 [95.912, 109] |
| digits | regex-pikevm | 21.003 [20.790, 21.872] |
| digits | safex | 14.932 [14.549, 15.251] |

### Compile time, microseconds

| pattern | safex_regex_dialect | safex_ir_with_ambiguity_check | safex_ir_without_ambiguity_check | regex_meta | regex_pikevm | verdict |
|---|---|---|---|---|---|---|
| literal | 2.40 | 8.45 | 1.05 | 2.46 | 4.18 | unambiguous |
| keywords | 5.92 | 34.28 | 3.67 | 32.97 | 12.07 | unambiguous |
| date | 9.87 | 24.08 | 3.14 | 200.90 | 97.41 | unambiguous |
| ipv4 | 19.90 | 191.28 | 9.29 | 100.74 | 26.16 | unambiguous |
| email-like | 7.16 | 14.11 | 2.67 | 90.71 | 10.28 | unambiguous |
| hex-colour | 2.57 | 8.31 | 1.32 | 35.46 | 4.26 | unambiguous |
| log-captures | 6.43 | 20.79 | 4.07 | 113.00 | 10.03 | unambiguous |
| suffix | 2.21 | 12.51 | 1.68 | 32.27 | 3.32 | unambiguous |
| quoted | 2.64 | 7.55 | 1.52 | 73.65 | 18.37 | unambiguous |
| digits | 2.80 | 6.02 | 2.30 | 63.57 | 4.24 | unambiguous |

### SafeX time over PikeVM time, median of ratios

- is_match: 2.135 [1.974, 2.591]
- find: 1.965 [1.767, 2.223]
- find_all: 2.131 [1.792, 2.459]
- all_searches: 2.070 [1.953, 2.191]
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
| safex | 1000 | 54029 [53521, 55069] | 341546 [249455, 384523] |
| safex | 2000 | 117913 [111659, 129373] | 494502 [478194, 536935] |
| safex | 4000 | 227819 [194582, 241271] | 1729620 [1705710, 1753070] |
| safex | 8000 | 437169 [429289, 451822] | 1441057 [1424857, 1456360] |
| safex | 16000 | 954802 [922946, 974748] | 3915535 [3817797, 4027746] |
| regex-meta | 1000 | 2041 [2018, 2180] | 1022330 [1013506, 1028757] |
| regex-meta | 2000 | 3984 [3957, 3996] | 3968381 [3948011, 3978249] |
| regex-meta | 4000 | 6736 [6653, 6777] | 16397841 [16197552, 16692218] |
| regex-meta | 8000 | 11922 [11902, 11938] | 58845122 [58298899, 59290556] |
| regex-meta | 16000 | 25200 [23694, 28766] | 226901174 [208049607, 237642137] |
| regex-pikevm | 1000 | 36931 [35581, 37830] | 12888064 [12662208, 13611020] |
| regex-pikevm | 2000 | 68513 [54628, 70529] | 49032641 [39315642, 51586398] |
| regex-pikevm | 4000 | 154570 [152957, 156340] | 318650402 [315946733, 322220451] |
| regex-pikevm | 8000 | 307748 [206190, 310504] | 814531066 [793723639, 1152908772] |
| regex-pikevm | 16000 | 618938 [616370, 624230] | 3390111229 [3168799764, 3886875759] |
| regex-automata-hybrid | 1000 | 2100 [2051, 2140] | 997406 [981617, 1011190] |
| regex-automata-hybrid | 2000 | 3052 [3015, 3122] | 3382777 [3052511, 3711099] |
| regex-automata-hybrid | 4000 | 8581 [8516, 8746] | 14939345 [14564760, 15090605] |
| regex-automata-hybrid | 8000 | 14943 [14916, 14958] | 60020662 [59665276, 60587540] |
| regex-automata-hybrid | 16000 | 29696 [29483, 30452] | 250184386 [246964240, 250805272] |
| re2 | 1000 | 1747 [1728, 1790] | 947099 [893773, 962472] |
| re2 | 2000 | 3359 [3283, 3496] | 3343623 [3319276, 3377278] |
| re2 | 4000 | 6126 [6025, 6303] | 12343500 [12181505, 12429174] |
| re2 | 8000 | 12616 [12601, 12671] | 51137549 [50908530, 51329364] |
| re2 | 16000 | 25125 [25062, 25214] | 232344562 [203951445, 238425330] |

Growth exponents (1 is linear, 2 quadratic):

- safex: find 1.018, find_all 0.858
- regex-meta: find 0.883, find_all 1.948
- regex-pikevm: find 1.030, find_all 2.013
- regex-automata-hybrid: find 0.994, find_all 2.009
- re2: find 0.960, find_all 1.981
