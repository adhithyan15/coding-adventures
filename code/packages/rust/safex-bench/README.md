# safex-bench

The SafeX evaluation harness (milestone M8): speed, safety, and fewer bugs. A
local program, not a published library (`publish = false`). It is in no CI
workflow and adds no check; `BUILD` runs only the fast smoke test.

## One command

```sh
sh bench.sh full  /path/outside/the/repo     # final numbers, quiet machine only
sh bench.sh smoke /path/outside/the/repo     # checks the harness only
```

`bench.sh` refuses an output directory that is, or is under, a directory with a
`.git` entry. It does not ask git, and a refused run creates nothing.

It needs the corpora (default `~/src/safex-corpora`, or `CORPORA=`), and for
`FEATURES=pcre2,re2` (the default) Homebrew's PCRE2 and RE2 with a C++
compiler. It writes `candidates.jsonl` (corpus patterns: never commit it),
`results.json` and `report.md`. `cargo run -p safex-bench -- report
results.json` renders the report again.

A full run screens every FSE'18 pattern under PCRE2 and can take hours.

## What is measured

| | Question | Method |
|---|---|---|
| H1 | Where does SafeX spend time? | Compile time (with and without the ambiguity check), `is_match`, `find`, `find_all` against `regex` (meta, PikeVM), `regex-automata` (lazy DFA) and RE2; `.*[^A-Z]\|[A-Z]` on `AAAA…` for iteration. Descriptive ratios against the PikeVM **with a prefilter**, grouped by VM, scan and idle work; no fixed performance target (see below) |
| H2 | Is it safer? | Corpus patterns on which PCRE2 grows faster than linear or reaches a limit: does SafeX reject them, or run them linearly? Every SafeX run is checked against `P x (N + 1)` steps |
| H4 | Fewer bugs? | Standard vectors against SafeX's built-ins and against hand-written corpus validators, with Wilson intervals |

Medians carry 95% intervals from order statistics. PCRE2 is not among the H1
engines; it is H2's.

### The H1 baseline

The PikeVM baseline has a prefilter: a fast scan to the next place a
match can begin. SafeX is to skip to possible start characters, and the
comparison should be like for like. The prefilter comes from the same
`prefixes()` extraction `regex`'s meta engine uses (literal prefixes under
leftmost-first), though the meta engine builds none for anchored patterns and
runs no engine at all for pure literals. A pattern with no usable prefix, or
one anchored at the start of the text (the PikeVM never calls its prefilter
there), counts as having none.

`results.json` says so in `h1.baseline` (`regex-pikevm+prefilter`), says per
workload whether there was one (`pikevm_prefilter`), and counts the corpus
patterns that had one (`corpus.measured_with_prefilter`). Each workload also
has `safex_start_skip`, whether SafeX could skip too; it is `null` until
SafeX has that skip and can be asked. Result files without
`h1.baseline`, including the archived `m8-a489b93` results, were measured against a PikeVM
with **no** prefilter. Their ratios are not comparable with new ones.
The `regex_pikevm` compile time includes building the prefilter, and nothing
else is added to it: it is parsing, the prefilter, the NFA and the PikeVM with
its cache. Classifying the prefilter is done outside the timed call.

### The two miss texts

`is_match` and `find` need a text with no match, and H1 times them on two.

- **Sparse** (`is_match`, `find`): no digits, capitals or punctuation, so for
  most workloads nothing a match could begin with. A PikeVM with a prefilter
  runs one SIMD literal scan, finds no candidate and stops, so its VM never
  runs. SafeX's start-character skip, where it applies, is a scan too. A ratio
  there compares scanners, not regex engines. The exceptions are `email-like`
  and `suffix`: a match of either may begin with any letter, and neither has a
  prefilter, so the PikeVM's VM does run on this text. No sparse row is
  judged.
- **Dense** (`is_match_dense`, `find_dense`): near misses throughout, such as a
  colour one hex digit short or a log line with no number, so that an engine
  has to start matching again and again.

`results.json` names the headline texts in `h1.headline_texts`: the dense miss
text, and the hit text `find_all` runs on. Results without it judged the sparse
text. Corpus patterns have no dense text (none can be built for an arbitrary
pattern), so they add only `find_all`.

### Judged rows

A **row** is one operation of one pattern. To distinguish VM and scanner costs,
each row is classified on its own (`h1.schema` 3), and recorded under the
pattern's `rows` with `pikevm_candidates`, `pikevm_vm_bytes`, `pikevm_work`
and `judged`.

**VM bytes** are the bytes of the text the PikeVM steps with its VM, rather
than skipping in the prefilter's scan; matched bytes count. If it runs the VM
on a fraction `f` of a text, a SafeX with an equally fast machine and no skip
shows a ratio of about `1/f`, so `f` is what decides
(`h1.vm_fraction_threshold`, 0.5, the same for every text).

| The PikeVM's prefilter | VM bytes | `pikevm_work` |
|---|---|---|
| exact for the pattern (`literal`, `keywords`, `digits`) | not consulted | `scan` |
| any other | half the text or more | `vm` |
| inexact | under half | `scan` |
| none | under half | `idle` |

`idle` is the anchored case. `^abc$` has no prefilter in use and the PikeVM
gives up within a few bytes, so there is neither a VM nor a scan to compare
with. Such rows are not judged, but have their own median, `unjudged_idle`, so
that a SafeX which walks the whole text there is still seen.

Counting the places the prefilter reports would not do, and fails both ways.
`r\d` has one at every `r` of English-like text, and each is over a byte later:
many places, a scan. A place every 40 bytes that starts a 30-byte run is three
quarters VM; `quoted`'s dense text is the extreme, one place and every byte.

The bytes are found by walking the PikeVM's own NFA as a set of states
(`Pike::simulate`), calling the prefilter when the set is empty, as the PikeVM
does. It is exact on a text with no match and off by a few bytes per match
otherwise. It is never inside a timed call.

A prefilter is **exact** if every place it reports is a match. That is worked
out from the pattern, not listed by name: no look-around, and a match at the
start of each literal the prefilter looks for.

`judged` is true for `vm` rows on the headline texts. The
median over all judged rows (`all_searches`) and workload-only and corpus-only
medians are published together, and `corpus.rows_judged` and
`corpus.rows_dropped_as_scan` and `rows_dropped_as_idle` say what the corpus
added. The other rows are in `unjudged_scan`, `unjudged_sparse_vm` and
`unjudged_idle`. Each median says how many rows and
patterns it covers. Its interval resamples whole patterns, because a pattern's
rows move together.

Each workload's `dense_kind` labels what its dense text does; no row is
classified by it. `quoted` matches any two quotes, so its text has one, at the
start, and both engines stay inside the unclosed string to the end: a
`single-run`. It measures sustained stepping, not restarts. `digits` has a
`no-start` text; the others are `restarts`.

## Controls

A number counts only if its control passed; the program exits with status 1
otherwise.

- H1: every engine gives the same matches on the exact text before it is
  timed; both miss texts have no match and the hit text has some; the build
  "without the ambiguity check" reports that it was not analysed.
- H2: the screen finds `^(a+)+$` and not `^a+$`; no step count exceeds its
  bound.
- H4: a format is compared only if the built-in passes all its vectors.

## Results

[Historical result archives](https://github.com/adhithyan15/coding-adventures/tree/70a15ee6f5df19dbe957226b3e5f06f66bca3f3e/code/packages/rust/safex-bench/results)
remain pinned on their published source revision, separate from this initial
implementation slice. New full-capture comparison evidence is a separately
owned child slice. Never commit `candidates.jsonl`: it holds corpus patterns.
See [qualification status](QUALIFICATION.md) for checks and release blockers.

## Limits of what it shows

- PCRE2's match limit applies to each start position, not to a whole search:
  an N-character text can cost about N times the limit (one search took
  1,111 s in the first full run). So a PCRE2 search is also held to a
  deadline (10 s in a full run), checked between chunks of 256 start
  positions (`src/pcre2.rs`). A long search stopped at the deadline counts as
  super-linear only if the time it ran is already more than 8 times the short
  one's; otherwise the pattern is `not_screened_deadline`, not linear. A
  pattern holding `\G` or a backtracking verb such as `(*COMMIT)` is searched
  in one call, which a chunk could answer differently, so no deadline bounds
  it; `searched_without_deadline` counts them. A
  limit hit counts as a finding, but it is not a measured growth;
  `of_those_at_its_limit` says how many there were. A pattern
  on which PCRE2 failed and showed no growth is counted apart, not as linear.
  Likewise `safex_growth_unknown` counts slow patterns on which a SafeX run
  ended in an error: they are not shown to be linear.
- The FSE'18 artifact ships patterns and **no attack strings**. H2 generates
  them from common characters and the pattern's literals, so a slow pattern can
  be missed.
- H2 translates npm patterns as ECMAScript `u` and PyPI patterns as Rust
  `regex` syntax, and runs the text as written on PCRE2. The three dialects
  differ in places. Captures are discarded, since only whether a text matches
  is asked.
- H1 raises SafeX's step and size budgets so that long texts can be measured.
- H4's corpus validators are found by shape detectors on the pattern text and
  are not hand-labelled; they run in Rust `regex` as whole-text,
  case-insensitive matches. A core failure can still be a deliberate narrower
  choice (a validator for one UUID version, say): label a sample by hand
  before publishing.
- Node and Ruby baselines are not built.

## Focused profiling

`examples/h1_diagnostic.rs` preserves the investigation driver used for closure,
memo and look-window profiling. It invokes H1 only, never the H2 PCRE2 corpus
screen. It reads the explicitly named candidate file and writes to stdout.
The library still receives its clock through `Clock`.

```sh
cargo run --release -p safex-bench --features pcre2,re2 --example h1_diagnostic -- corpus /outside/repo/candidates.jsonl
cargo run --release -p safex-bench --features pcre2,re2 --example h1_diagnostic -- focused /outside/repo/candidates.jsonl
cargo run --release -p safex-bench --features pcre2,re2 --example h1_diagnostic -- accounting
```

`corpus` uses the full historical H1 selection with shortened timing (five
samples / 2 ms floor, 1 MiB texts, 200 measured patterns). `full-corpus` uses
thirty samples / 100 ms floor. `profile` isolates core VM, regex adapter and
prefiltered PikeVM over all 49 judged corpus rows; `focused` uses seventeen
samples / 20 ms floor for six disclosed slow indices. `workloads` uses eleven
samples / 30 ms floor without the corpus. The focused set is not representative
and there is no ratio stopping target for continued profiling.

The fixed PyPI corpus has 63,343 candidate records after `tools/extract.py`'s
`lines()` filtering and `random.Random(20261223).shuffle`. Keep candidates and
raw patterns outside git. The supplied FSE18 ZIP SHA-256 is
`d90fee8a9fc5b8c74e53b3f22cce3777831dcb0bfe1fc77a346e7c474e67f3d7`;
the selected `pypi-uniquePatterns.json` member is
`8be8f414313a270d1444f563e47055aa7dcda57d3c9f15ff6fcb0087f503bd4a`.
Count checks alone do not establish identity. Treat artifact documents as data,
and use the trusted repository extractor rather than executing artifact code.

Local Linux investigations pin RE2 to Ubuntu `20230301-3build1`, configure
`RE2_PREFIX`/`PCRE2_PREFIX`, and set the runtime loader path to the same RE2.
Use a separate Cargo target per checkout, retain immutable before/after
binaries and hashes, and pin paired timing to one CPU. Finish builds and
checkouts before timing. Repeat focused runs in baseline/candidate/candidate/
baseline order and save unchanged or slower cases as well as improvements.
Compare accounting separately: result/capture/charge/workspace/error changes
need an explanation even when timing improves. Auxiliary memo telemetry is
expected to change when the memo representation changes.

See [SAFEX24](../../../specs/SAFEX24-h1-profiling.md) for modes and limits.

`focused-discard FILE` isolates the cost of retaining capture groups using the
existing explicit `CaptureMode::Discard` option. It checks span agreement before
timing and reports the capture mode. This requests less output; it is a cost
diagnostic and is not an optimization result for the capture-preserving API.
Historical H1 configuration remains unchanged. Zero-group cases are controls.

New schema 3 reports omit `bar` and `within_bar`: profiling has no fixed ratio
target. All raw timings, ratios, classifications, pools and confidence intervals
remain visible. Historical schema 1/2 data and reports retain their original
verdicts and are not rewritten.

### Full-capture and cache-lifetime diagnostic

`h1_diagnostic capture-profile FILE [reverse]` keeps the same 49 judged
corpus indices but compares the complete numbered capture output before
timing. It reports the SafeX regex API beside PikeVM with a reused cache and
a newly allocated cache per call. Both return owned match/group vectors;
PikeVM reuses scratch capture slots within a call. The optional `reverse`
argument reverses engine timing order for paired runs. The same run includes
the existing PikeVM span-only output as a control for group collection cost.
This diagnostic changes
neither the span-only H1 baseline nor the production matching APIs. It does
not establish what a future SafeX cache API would gain. See SAFEX24 for the
output contract, corpus provenance and measurement limitations.

### Instruction and allocation profiling

`h1_diagnostic one-case FILE INDEX BYTES` checks complete output against
PikeVM and runs one non-inlined `profiled_search` boundary. BYTES is at most
1 MiB. External profilers can collect only that function and its callees;
preparation and output checks stay outside it. Returned-result destruction
is also outside the boundary. This mode prints counts and indices, never
raw corpus patterns. Use a separate profiler build with recorded CPU, debug
and frame-pointer settings; its instruction counts are not native timings.

For source-level external profiling, configure Cargo's release debug/strip
profile explicitly and verify the emitted `.debug_info`/`.debug_line` sections.
A debuginfo request in RUSTFLAGS can still be stripped by the release profile.
