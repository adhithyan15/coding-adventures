# One-group capture storage: held after broader timing

This is an experiment, not a released performance improvement. One group has
two offsets, so an inline pair inside the existing Rc header removes the need
for a second allocation on first Save and copy on write. Larger groups use a
boxed slice. The storage header and all frozen workspace charges remain
unchanged. No Save instruction, priority, trace site or weight was removed.

## Qualification and measurement

The source blob `27ac5122212be4a46c848bf6c3c996c15a35db30` passed the complete
package BUILD, package fmt, all-target trace-feature Clippy with warnings denied,
and a read-only security review (tree `c8831eae37979cdd3703787cec672b8ba45e599a`).
The boundary test checks independent clone writes for one and two groups.
Both native interpreter configurations matched 14,378 ordinary accounting
records byte for byte, including errors, captures and every Usage field.

Two focused ABBA experiments use six disclosed slow indices, seventeen samples
and a 20 ms floor. The first retains the earlier held outlined-look prototype;
the second uses the production look interpreter. With production look, the
one-group index 21464 averages 126.0 ms before and 101.9 ms after (about 19% less).
These selected cases do not establish an overall gain.

The broader experiment covers the 49 VM-classified find_all rows in the
unchanged selection of 200 accepted patterns from the verified 63,343-candidate
PyPI file. Five samples, 2 ms floor, 1 MiB text, one pinned CPU; run order is
before/inline/inline/before. No builds overlap timing. The table averages each
version's two per-run medians; it is not a confidence interval. All 49 cases
preserve match counts and every Usage field across all four runs. H1 does not
execute PCRE2. The native integration base and other front ends are fixed
between versions; this is a VM comparison, not qualification of those older
front ends against current main.

The median per-case after/before core ratio is 1.0168: 21 cases faster and 28 slower. One-group cases have a median ratio of 0.9195; zero-group cases 1.0645. The first broader pair alone looked better; the reverse pair materially changes that conclusion.

Several regressions cost tens of milliseconds, including two-group 11898
and zero-group 11755/4132. They are retained here. A zero-group path does not
execute the new storage operations, so allocation savings alone cannot explain
these timing differences. Compiler layout and run variation need further
isolation. The VM search symbol is 18915 bytes before and 18445 after: it shrank,
so these results do not prove code-size growth caused the regressions. Capture
allocation/copy code still sits inside that large hot method. A separate
outlining experiment will test that placement.

No fixed ratio target is applied. This version stays held because its broader
tradeoff is unconvincing, despite a concrete one-group allocation saving.

| Index | Groups | Before core ms | Inline core ms | After / before |
|---|---:|---:|---:|---:|
| 2203 | 0 | 68.920 | 85.763 | 1.244 |
| 4132 | 0 | 59.551 | 78.551 | 1.319 |
| 5580 | 2 | 221.565 | 229.957 | 1.038 |
| 10053 | 0 | 78.303 | 102.850 | 1.313 |
| 11108 | 0 | 100.450 | 87.336 | 0.869 |
| 11207 | 1 | 203.567 | 192.546 | 0.946 |
| 11755 | 0 | 72.993 | 104.674 | 1.434 |
| 11898 | 2 | 119.758 | 145.878 | 1.218 |
| 13296 | 0 | 74.882 | 75.270 | 1.005 |
| 14144 | 0 | 73.117 | 74.001 | 1.012 |
| 15447 | 2 | 129.639 | 149.260 | 1.151 |
| 16144 | 1 | 20.855 | 20.786 | 0.997 |
| 20272 | 0 | 119.199 | 105.932 | 0.889 |
| 21256 | 1 | 29.011 | 27.453 | 0.946 |
| 21464 | 1 | 134.050 | 100.520 | 0.750 |
| 21668 | 0 | 55.323 | 60.457 | 1.093 |
| 22397 | 0 | 20.078 | 26.826 | 1.336 |
| 28399 | 0 | 24.771 | 20.513 | 0.828 |
| 28612 | 0 | 28.046 | 26.994 | 0.963 |
| 29999 | 0 | 47.018 | 49.685 | 1.057 |
| 30910 | 0 | 0.135 | 0.219 | 1.625 |
| 32328 | 0 | 45.328 | 59.786 | 1.319 |
| 33134 | 1 | 110.036 | 98.413 | 0.894 |
| 33357 | 0 | 16.921 | 15.778 | 0.932 |
| 35244 | 2 | 52.196 | 55.370 | 1.061 |
| 35989 | 0 | 23.022 | 28.564 | 1.241 |
| 37297 | 0 | 70.934 | 77.458 | 1.092 |
| 37329 | 1 | 44.323 | 41.873 | 0.945 |
| 39871 | 1 | 47.123 | 41.972 | 0.891 |
| 40648 | 0 | 22.274 | 30.116 | 1.352 |
| 40884 | 1 | 159.373 | 130.064 | 0.816 |
| 42537 | 0 | 39.921 | 37.581 | 0.941 |
| 42753 | 0 | 51.770 | 61.945 | 1.197 |
| 45474 | 0 | 79.242 | 80.429 | 1.015 |
| 45542 | 0 | 209.939 | 225.133 | 1.072 |
| 45979 | 1 | 118.725 | 103.117 | 0.869 |
| 46817 | 4 | 40.850 | 44.056 | 1.078 |
| 47243 | 0 | 20.961 | 17.329 | 0.827 |
| 50005 | 1 | 51.007 | 44.978 | 0.882 |
| 50273 | 0 | 178.352 | 181.354 | 1.017 |
| 51281 | 1 | 77.112 | 85.105 | 1.104 |
| 52341 | 0 | 62.918 | 65.446 | 1.040 |
| 52680 | 1 | 13.273 | 16.283 | 1.227 |
| 53530 | 3 | 85.604 | 74.668 | 0.872 |
| 53640 | 2 | 180.967 | 164.681 | 0.910 |
| 55175 | 0 | 70.625 | 68.195 | 0.966 |
| 56711 | 0 | 70.191 | 76.351 | 1.088 |
| 59659 | 3 | 110.379 | 140.207 | 1.270 |
| 59672 | 2 | 115.003 | 114.294 | 0.994 |

Raw timings, binary hashes, source blobs, corpus hashes, and sampling/run order
are in `capture-storage-20261227.json`. The driver snapshot and broader scan /
capture-contract context are preserved on the profiling warehouse at
[commit 0597583b00](https://github.com/adhithyan15/coding-adventures/tree/0597583b008df0ffa829cf3b3058c1531d21a207/code/packages/rust/safex-bench/results/profiling-20261227).
The Pike timings in the raw diagnostic collect spans; the SafeX keep mode also
retains groups. These are different output contracts and no full-capture parity
claim is made. The optimization comparison itself keeps SafeX output unchanged.
