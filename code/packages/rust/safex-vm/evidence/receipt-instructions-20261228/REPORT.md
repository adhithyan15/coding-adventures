# Fixed-work receipt instruction profile — HELD source

This is a separate host-only profiling experiment on source `bdf6f657dd3f8be9e4e6f21702edc8ede6525269` versus `40bd392b4f67fb31944404b062a1cf8d62d88a33`. It does not change runtime code/defaults or the frozen timed benchmark artifacts. Fresh profile executables link the exact frozen rlibs and retain the same core hot-symbol sizes, but caller code and link addresses differ from the timed executables. These results do not establish hardware latency or explain away observed regressions.

The driver has no clocks. A host-only noinline marker collects fixed API calls plus loop/black_box overhead and descendants; setup, validation, warmup and printing are outside collection. Sixteen owned cases cover repeated tiny regressions, long-hit gains, Reference/reported controls and empty inputs. Both drivers validate exact result/Usage/receipt outputs.

## Counts and limits

68 profiles comprise the 16×2-variant×100/200-call grid and four exact repeats. Every repeated event/stdout vector matches. Independent audit checks summary==totals, exclusive function Ir sums, grid completeness, outputs and all slopes. Per-query values below are `(events200-events100)/100`, not wall-time measurements.

| Case | Control Ir/query | Helper Ir/query | Delta Ir | Conditional branches control/helper | Modeled conditional misses control/helper |
| --- | ---: | ---: | ---: | --- | --- |
| bulk-four-early-reported | 257 | 262 | +5 | 25/26 | 0/0 |
| bulk-four-long-find | 410 | 394 | -16 | 55/56 | 2/1 |
| bulk-four-early-usage | 271 | 270 | -1 | 27/28 | 0/0 |
| bulk-long-hit-usage | 36,230 | 30,095 | -6,135 | 8224/8225 | 2/1 |
| bulk-long-hit-bool-usage | 36,108 | 29,973 | -6,135 | 8216/8217 | 2/1 |
| bulk-long-hit-reported | 36,234 | 35,219 | -1,015 | 8223/8224 | 2/2 |
| ref-four-early-reported | 2,038 | 2,038 | +0 | 246/246 | 1/2 |
| ref-four-long-find | 3,297 | 3,297 | +0 | 410/410 | 2/4 |
| ref-four-early-usage | 2,050 | 2,050 | +0 | 248/248 | 0/2 |
| ref-long-hit-usage | 381,795 | 381,795 | +0 | 56947/56947 | 20/18 |
| ref-class-hit-bool-usage | 2,359 | 2,359 | +0 | 293/293 | 3/4 |
| bulk-one-empty-bool-usage | 226 | 230 | +4 | 22/23 | 0/0 |
| bulk-one-empty-bool | 209 | 213 | +4 | 22/23 | 0/0 |
| bulk-four-long-reported | 406 | 411 | +5 | 53/54 | 2/2 |
| bulk-long-hit-bool | 36,091 | 29,956 | -6,135 | 8216/8217 | 2/1 |
| bulk-long-hit-find | 36,238 | 30,103 | -6,135 | 8225/8226 | 2/1 |

Ir is guest instruction references, not hardware retired instructions. Branch/cache counts use declared simulated models: 32KiB 8-way I1/D1, 8MiB 16-way LL, 64-byte lines, plus Callgrind branch simulation. These do not establish actual cache misses, hardware mispredictions or their contribution to native latency. Reference Ir is unchanged in every selected case despite modeled branch/cache differences.

## Boundary attribution

For the 4-byte early reported query, flat self-cost is scan 44→47 and literal 73→75 Ir/query; workspace remains 56 and the host loop remains 22. Disassembly shows three extra scan instructions for forwarding the sixth literal argument (load/push/stack cleanup net change), followed by its two-instruction test/branch in the helper. The extra stack data traffic is visible in Dr/Dw. This is a concrete boundary cost, not a complete explanation of the native 18.47→27.91 ns medians.

The 4-byte long find uses fewer total Ir (410→394), and early find_usage is essentially flat (271→270), while both had repeated native regressions. Instruction count therefore cannot be substituted for latency. The 1024-byte hit usage query drops 36230→30095 Ir; its literal self-cost drops 35911→29773 while scan grows 57→60 and workspace stays 56. Required reported literal self-cost also drops 35911→34893, with counters retained, showing compiler/code-generation effects beyond metadata omission. Within this artifact, Record versus Omit long-hit literal self-cost differs by 5120 Ir (5×1024); do not attribute the entire cross-artifact gain only to report stores.

Workspace modeling costs 56 guest Ir per call in all selected K1 cases. It is a meaningful fixed prefix for tiny calls but a small share of the long character loop. No workspace cache or dynamic comparison was removed.

## Provenance and trust

Original rlib object bytes are hash-bound; hot disassembly and symbol sizes are retained. Profile collection is a distinct binary/layout, so modeled address effects are not evidence of the timed binary's hardware behavior. The tool inventory records launcher, actual amd64 engine and preload hashes AFTER execution, not as preflight-bound attestations. Loader, kernel/glibc and trusted installation assumptions remain. Raw profile files identify Callgrind 3.24.0 and models.

The batch took 41.06 seconds of coordinator-stage resource time (job launch/collection/parsing, excluding final manifest serialization), with child peak RSS 30920 KiB and about 1.29 MiB raw output. These are profiler resource windows, not API latency. No native timing rerun occurred.

## Next isolated hypothesis

Keep bdf6 and its qualified evidence HELD. The confirmed argument/dispatch cost motivates an independent main-based boundary experiment: retain one nongeneric scanner, select the typed Record/Omit path at the bulk call site and call private literal entries with the original five-argument ABI. Inspect emitted boundaries before choosing any explicit noinline constraint; record such a choice if needed. Preserve every workspace/budget/Usage/error check and truthful required receipt. No cache, length shortcut, decoder change, default or authority change belongs in that experiment. Benefit remains a hypothesis requiring its own functional and measured evidence.
