# Single-atom look-window experiments

These are focused diagnostics, not an established net production improvement.
Each experiment uses six disclosed slow-case indices from the fixed PyPI
candidate order, 1 MiB texts, seventeen samples / 20 ms floor, one pinned CPU,
and baseline/candidate/candidate/baseline order. Builds and checkouts finish
before timing. Raw corpus patterns remain outside git.

## Direct atom versus general interpretation

A look body consisting only of `Char` or `Class` then `Match` can test the
adjacent scalar directly. Direction, negation, line boundaries and instruction
charge order are preserved. Two boundary-heavy cases improved materially,
but several other controls slowed down. The table is the arithmetic mean of
two per-run VM medians, in milliseconds; it is not a confidence interval.

| Corpus index | before core ms | direct core ms |
|---|---:|---:|
| 11108 | 89.4 | 96.3 |
| 42753 | 52.4 | 48.5 |
| 11898 | 115.2 | 125.2 |
| 5580 | 212.8 | 169.3 |
| 50273 | 155.5 | 124.5 |
| 21464 | 124.6 | 133.3 |

The first direct implementation's source blob is
`19774f12ef37d7edf07cf5d1e9fa2f147b232ed1`. Results and immutable binary hashes
are in `look-direct-20261227.json`.

## Explicit dispatch/interpreter boundaries

A second experiment applies `inline(never)` to the dispatcher and general
interpreter, keeping their code separate. It uses the same capture-aware
diagnostic driver for both binaries. It further improves one boundary case,
but the capturing control at index 11898 regresses. Other small changes overlap
run-to-run variation. Do not concatenate these two experiments into one
controlled overall speedup.

| Corpus index | direct core ms | outlined core ms |
|---|---:|---:|
| 11108 | 89.5 | 92.5 |
| 42753 | 51.4 | 49.4 |
| 11898 | 112.3 | 131.5 |
| 5580 | 170.5 | 146.0 |
| 50273 | 103.4 | 106.2 |
| 21464 | 115.7 | 117.7 |

The outlined source blob is `e73120949fafd976dc4f47fb605332e215445b17`.
See `look-outlined-20261227.json` for raw VM/adapter/PikeVM times and ratios.
PikeVM timing also varies between runs, so ratios alone can conceal changes
in the VM's absolute time. These mixed controls require further investigation
before releasing the prototype.

## Correctness and qualification limits

14,378 ordinary comparisons have identical results, captures, step/decode
charges, fixed workspace, memo telemetry and typed errors, including the
outlined variant. Output SHA-256 is
`f455370633954fb18bf4f6847f76349aa5bba317b029e9e1840174d0e5732b2e`.
Dedicated direct/general tests compare answers and exact charge vectors;
context and word-boundary tests pass.

The first full BUILD stopped at a wall-time assertion in the sparse-memo
workspace test while another full VM qualification shared the four-CPU quota.
The failed case's memory/accounting checks passed. After competing runs ended,
the unchanged isolated case passed in 2.274 seconds against 6.194 seconds
allowed, and its second paced call took 2.523 seconds against 12.344 seconds.
This isolated rerun does not complete the full branch qualification. The
outlined version also needs its full qualification after a layout is chosen.
