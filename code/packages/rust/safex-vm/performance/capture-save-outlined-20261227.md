# Outlined capture writes: held after wider timing

Move only the lazy capture initialization and copy-on-write mutation into a
non-inlined helper. Keep the same inline pair / boxed-slice storage as the
[first experiment](capture-storage-20261227.md), every Save instruction and
charge/trace order. This version is also held, with no Ready record or PR.

## Evidence

Source blob `6f31057e74dc47f2657facf36fe74237971ed73c` passed the ten affected VM
unit tests and read-only security review at tree
`ac4975147a49e83b8d46ebfe2c8e4f9728c779a9`. All 14,378 ordinary accounting records
match production byte for byte, including captures, typed errors and every
Usage field. The complete BUILD/fmt/all-target Clippy in the first report
qualified the earlier inline source, not this placement variant. Full package
qualification was not repeated for this held variant.

The native comparison uses the production look interpreter and the same fixed
lab base, other source overlays, driver, candidate order and capture-preserving
output in both binaries. Rust 1.100.0 release defaults and pinned RE2 are
unchanged. H1 does not execute PCRE2. The correctly rebuilt outlined binary is
`2975f9b891c6eb7d74113220fc4bbec6700c8a1f00f8078f389321249e85d168`.
A stale binary caught by its unchanged hash before measurement is excluded.

Four runs use before/outlined/outlined/before order, one pinned CPU, 1 MiB texts,
five samples and a 2 ms floor. They cover all 49 VM-classified find_all rows in
the unchanged 200 accepted-pattern selection. All 49 preserve match counts,
group counts and every Usage field. No builds run concurrently. Cgroup
`nr_throttled` and `throttled_usec` are unchanged across the complete comparison;
there was no container CPU-quota throttling. This does not exclude host noise.

The VM search symbol shrinks from 18,915 production bytes (18,445 in the first
prototype) to 17,748, plus a 744-byte helper. Code placement changed; smaller hot
code alone does not establish a speedup.

The median per-case core after/before ratio is 1.0072, and the adapter ratio is 1.0322. There are 22 faster and 27 slower core cases. One-group cases have median core ratio 0.9273; zero-group cases 1.0633.

Index 21464 again benefits from the one-group representation, but zero-group
56711/50273 and two-group 11898 retain meaningful regressions. These results
are descriptive short diagnostics, not confidence intervals or an overall H1
result. The table averages the two per-run medians for each version. No fixed
ratio target is used. The broader tradeoff remains unconvincing, so outlining
is not released as an improvement.

## Structural comparison with PikeVM

The installed `regex-automata 0.4.18` source confirms a different capture-storage
strategy: PikeVM's caller-owned Cache retains active-state SlotTables; each
table is one contiguous allocation with rows indexed by NFA state, and closure
execution copies into those rows. SafeX creates a fresh VM workspace inside
matching operations and lazily allocates reference-counted capture storage on Save,
then copies it on shared writes. The harness reuses PikeVM's cache across timed
calls. This identifies cache reuse and capture-state storage as concrete
mechanisms to investigate, beyond reducing a tiny header allocation.

A contiguous table is also a memory and initialization tradeoff, especially
for sparse captures. Any redesign must retain SafeX's bounded workspace,
fallible admission, priority and exact resource accounting. No table/arena or
caller-owned cache implementation is included here. The upstream source file
hash and observed locations are recorded in the JSON; this is static analysis,
not evidence that a particular redesign will improve performance.

The Pike baseline currently collects spans while SafeX keep mode also retains
groups. A full-capture comparison must request equivalent outputs. Allocation
and copy traffic should be measured alongside that comparison. None of
these experiments substitutes discard mode for the capture-preserving API.

| Index | Groups | Before core ms | Outlined core ms | After / before |
|---|---:|---:|---:|---:|
| 2203 | 0 | 66.492 | 65.272 | 0.982 |
| 4132 | 0 | 54.731 | 63.414 | 1.159 |
| 5580 | 2 | 237.408 | 207.243 | 0.873 |
| 10053 | 0 | 79.036 | 73.909 | 0.935 |
| 11108 | 0 | 89.474 | 86.588 | 0.968 |
| 11207 | 1 | 192.264 | 177.294 | 0.922 |
| 11755 | 0 | 72.082 | 72.273 | 1.003 |
| 11898 | 2 | 108.536 | 119.613 | 1.102 |
| 13296 | 0 | 71.814 | 67.151 | 0.935 |
| 14144 | 0 | 60.173 | 63.877 | 1.062 |
| 15447 | 2 | 117.188 | 120.570 | 1.029 |
| 16144 | 1 | 22.817 | 20.430 | 0.895 |
| 20272 | 0 | 91.463 | 92.981 | 1.017 |
| 21256 | 1 | 26.427 | 25.125 | 0.951 |
| 21464 | 1 | 125.696 | 102.430 | 0.815 |
| 21668 | 0 | 56.322 | 52.241 | 0.928 |
| 22397 | 0 | 17.666 | 20.258 | 1.147 |
| 28399 | 0 | 18.752 | 19.865 | 1.059 |
| 28612 | 0 | 23.689 | 25.419 | 1.073 |
| 29999 | 0 | 44.577 | 48.291 | 1.083 |
| 30910 | 0 | 0.107 | 0.114 | 1.067 |
| 32328 | 0 | 40.553 | 43.968 | 1.084 |
| 33134 | 1 | 91.012 | 86.370 | 0.949 |
| 33357 | 0 | 18.197 | 16.265 | 0.894 |
| 35244 | 2 | 51.840 | 52.646 | 1.016 |
| 35989 | 0 | 20.588 | 24.121 | 1.172 |
| 37297 | 0 | 61.017 | 69.161 | 1.133 |
| 37329 | 1 | 42.166 | 40.077 | 0.950 |
| 39871 | 1 | 44.682 | 38.395 | 0.859 |
| 40648 | 0 | 19.311 | 20.726 | 1.073 |
| 40884 | 1 | 141.449 | 118.473 | 0.838 |
| 42537 | 0 | 28.564 | 35.304 | 1.236 |
| 42753 | 0 | 46.373 | 49.386 | 1.065 |
| 45474 | 0 | 79.793 | 64.062 | 0.803 |
| 45542 | 0 | 183.624 | 196.339 | 1.069 |
| 45979 | 1 | 97.398 | 90.829 | 0.933 |
| 46817 | 4 | 37.976 | 37.067 | 0.976 |
| 47243 | 0 | 19.124 | 19.769 | 1.034 |
| 50005 | 1 | 50.837 | 38.389 | 0.755 |
| 50273 | 0 | 141.595 | 153.941 | 1.087 |
| 51281 | 1 | 62.963 | 65.575 | 1.041 |
| 52341 | 0 | 58.862 | 57.727 | 0.981 |
| 52680 | 1 | 11.402 | 12.165 | 1.067 |
| 53530 | 3 | 74.531 | 73.983 | 0.993 |
| 53640 | 2 | 138.653 | 153.458 | 1.107 |
| 55175 | 0 | 64.198 | 64.539 | 1.005 |
| 56711 | 0 | 55.521 | 73.312 | 1.320 |
| 59659 | 3 | 112.704 | 106.795 | 0.948 |
| 59672 | 2 | 100.778 | 101.504 | 1.007 |

Raw timings, binary/source hashes, run order and cgroup statistics are in
`capture-save-outlined-20261227.json`. No raw corpus patterns are committed.
