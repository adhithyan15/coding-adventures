# BR11 — Venture performance parity

**Status:** specification. Nothing in this document is implemented yet. §9
lists the issues that carry the work.
**Parents:** [VER07](VER07-microbenchmarks.md) (single-benchmark harness,
counters, budgets); [VER07b](VER07b-polyglot-microbenchmark-comparisons.md) and
[VER07e](VER07e-rust-microbenchmark-port.md) (paired comparisons, Rust);
[VER07t](VER07t-paired-report-runner.md) (report replay); B06 (only shipping
third-party dependencies are gated); BR10 (Venture fault-injection and CWE
standard: hardening declarations, PR #23615); BR12 (the Venture headless
engine, PR #23614);
[PF02](PF02-every-page-responsive-acceptance.md); `CLAUDE.md` rules 16, 17, 20.
**Scope:** every Rust package in the dependency closure of a Venture
composition root (same scope as BR10).

## 0. The rule

Venture code is heavily validated and must not be much slower than the code
people already use. Three statements a script can check:

- **P1.** Every Venture package with a hot path ships benchmarks for it.
- **P2.** Every such benchmark that has a reference implementation is compared
  with it, and the ratio is published.
- **P3.** A ratio over its threshold has a committed, checked justification
  naming what the time buys, or it is a bug with an open issue. There is no
  third state.

And one that matters more than any ratio:

- **P4.** Cost grows as the specification says (linear unless stated), shown by
  a deterministic count at two sizes.

## 1. What this reuses, and what is missing

| need | exists | gap |
|---|---|---|
| single benchmark, budgets on steps, heap bytes, instructions | `test-bootstrap::bench` (VER07), `tests/microbenchmarks.rs` with `harness = false` | no Venture package uses it. Hardware instruction counter reads `not-live` in committed evidence. BUILD files run these under `cargo test`, i.e. unoptimised: allocation budgets are meaningful, timings are not |
| paired ours-vs-other comparison with exact interval | `microbenchmark` + `rank-statistics` (VER07b/e), injected clock | only an indexed-array driver. One batch size for both sides: with a 5,000x gap the calibration ran for minutes and had to be stopped |
| report replay | `benchmark-tool paired-replay` (VER07t) | no ledger, no history, no page |
| evidence | `evidence/bench-manifest.json` (verdicts only) | no numbers are published anywhere. VER07z, despite its name, only keeps full CI logs for one Kiln step |
| instruction counting | none in the harness apart from `perf_event` | a simulator (callgrind) backend is needed |
| external references | none; the harness is zero-dependency | allowed as test-only dependencies once the shipping-only dependency gate lands (§3) |

BR11 adds to these packages. It does not add a second harness.

Required VER07 amendments (specs first):

1. `CostCounter` backend that reports instructions from callgrind, `NotLive`
   when valgrind is absent. It is a host service and is injected.
2. Paired collection: a wall-clock cap per comparison, and per-variant batch
   sizes (ratio of per-operation times) when the two sides differ by more than
   the cap allows. Either is recorded in the report.
3. A statement that timing runs use `--release`.

## 2. Benchmarks every package ships (P1)

`tests/microbenchmarks.rs`, `harness = false`, as in `ct-compare`. Each
benchmark states:

| field | meaning |
|---|---|
| `id` | `<pkg>/<operation>/<fixture>` |
| fixtures | at least three: **tiny** (fixed per-call cost), **typical**, **large** (throughput). Committed, or generated from a committed seed |
| oracle | the output is checked outside the timed region. A benchmark of wrong output is a failure, not a number |
| counts | heap allocations and bytes; instructions; bytes, pixels or items processed |
| growth | the same shape at n and 4n: instructions(4n)/instructions(n) <= 4.4 for linear paths |

The oracle rule is not theoretical. In the baseline, `origin/main`'s JPEG
decoder returned `Ok` with wrong pixels on 4:2:0 input (mean error 53 to 72 of
255), and looked faster than the correct decoder.

A package with no hot path says so in its performance declaration (§4) with a
reason.

## 3. References (P2)

| package kind | required reference | also reported |
|---|---|---|
| JPEG | libjpeg-turbo (TurboJPEG API) | `zune-jpeg`, `jpeg-decoder`, `image` |
| GIF | giflib | `gif`, `image` |
| PNG, zlib, deflate | libpng, zlib | `png`, `miniz_oxide` |
| WebP | libwebp | `image` |
| CSS lexer / parser | `cssparser` (tokens), `lightningcss` (rules) | — |
| HTTP head | `httparse` | — |
| URL | `url` | — |
| HTML tokenizer / tree | `html5ever` | — |
| layout, paint, orchestration | none. Own-history ratchet and growth only (§6) | — |

Rules:

- **Where they live.** One marker crate, `venture-parity-refs`
  (`publish = false`, `[package.metadata.coding-adventures] ships = false`, no
  binary, tests only), so the dependency gate can verify that nothing reaches
  customers. No shipping crate depends on it. This relies on the B06 change
  that gates only third-party dependencies that ship, which is pending at the
  time of writing; the crate does not land before it. C references are called
  over FFI from this crate only, or run out of process.
- **Pinned.** Exact versions, a committed lockfile, and the C library version
  and origin recorded in each result.
- **Equal work.** Same input bytes, same output form (e.g. RGBA), single
  thread, both outputs checked. Differences that cannot be removed are written
  in the result (e.g. `jpeg-decoder` emits RGB; giflib emits indices and the
  harness expands them).
- **Both built the same way.** Release, default target CPU, as shipped. A
  second column with `-C target-cpu=native` is allowed for information.
- **In process** for thresholds. Process spawn (`djpeg`) costs more than a
  small decode; it is used only when FFI is impractical, and then on large
  inputs with the empty-run time subtracted.
- **Feature parity is stated.** A reference doing less (no error recovery, no
  limits) is still the reference; the difference goes in the justification.

## 4. Thresholds and the "good reason" rule (P3)

Ratio = ours / reference, per fixture, median.

| reference class | at or under: pass | over: justification required | over: bug, justification not enough |
|---|---|---|---|
| Rust reference (the fastest of those listed) | 1.5x | 1.5x to 3x | > 3x |
| C reference, base tier | 2.0x | 2x to 3x (to 5x where the reference uses SIMD and we forbid `unsafe`) | > 3x (> 5x in that SIMD case) |
| SIMD C reference, opt-in tier (§4A) | 1.5x | a breach under P3 | a breach under P3 with no justification |
| ourselves (previous commit) | 1.02x instructions | 1.02x to 1.25x | > 1.25x, unless it fixes wrong output or a listed CWE |
| growth, 4x input | 4.4x | — | > 4.4x (not justifiable) |
| tiny input (fixed cost) | the reference ratio, or under 2 us per call | — | otherwise |

These are the thresholds for the **base tier** (§4A). The opt-in SIMD tier is
judged against SIMD C references at **1.5x or under**; over that is a breach
under P3, so it is justified by measured costs or filed as a bug.

Why these numbers:

- 1.5x for safe Rust: the reference pays for bounds checks too. The hardened
  GIF decoder measured 0.9x to 1.2x of the `gif` crate and giflib in wall time
  on the large files (1.4x instructions on the smallest), so full validation
  and parity are compatible.
- 3x as the ceiling: it leaves room for limits, error reporting and owned
  output. The costs profiled above 3x in the baseline were implementation
  choices (regex recompilation, per-pixel `roundf`, float IDCT, a heap string
  per header), not checks.
- 5x for SIMD C in a `forbid(unsafe_code)` crate: safe scalar Rust relies on
  autovectorisation. This allowance is to be revisited after the JPEG fixes;
  tighten it if they reach 3x.
- The 2 us floor: a 0.2 us operation at 6x costs nothing a user can see; a
  1.2 ms stylesheet lex called per `style` attribute does.

## 4A. SIMD tiers

SIMD follows the two-tier pattern SafeX uses (SAFEX21, start scanning).

| tier | crate | `unsafe` | evidence |
|---|---|---|---|
| base | the package itself | forbidden | the repo's ordinary bar and BR10 |
| opt-in | a separate crate | allowed, for SIMD | everything the base has, plus Miri, a conformance suite shared with the scalar path, and security review |

- The base tier never depends on the opt-in tier and is complete without it.
- The opt-in tier uses SIMD instructions when the machine has them.
- The application injects it at its boundary (`CLAUDE.md` rule 16). No library
  selects it for itself.
- The two tiers are two security tiers. Results say which was measured.
- **Shared kernels.** SIMD is generalised, not rewritten in each package.
  Venture packages call shared kernel crates (byte scanning and validation,
  bulk copy and transform, IDCT, upsampling, colour conversion, filters),
  injected at the application boundary. The kernel design follows in its own
  specification; BR11 does not define it.

### 4.1 The justification record

One file per package, `code/specs/<pkg>.perf.json`, next to BR10's
`<pkg>.hardening.json`:

```json
{
  "package": "rust/image-codec-jpeg",
  "workloads": [{
    "id": "decode/photo-420",
    "reference": "libjpeg-turbo 2.1.5",
    "ratio": {"wall": 8.5, "instructions": 11.0},
    "status": "bug",
    "issue": 23230,
    "costs": [
      {"name": "pixel-limit check", "kind": "validation", "cwe": [789],
       "method": "limit-raised", "instructions_fraction": 0.001}
    ]
  }]
}
```

`status` is `pass`, `justified` or `bug`. A checker rejects:

- a ratio over threshold with `status: pass`;
- `justified` unless the `validation` costs, removed from our figure, bring the
  ratio under the threshold (the guard must actually explain the gap);
- a cost naming a CWE the package's hardening file does not declare;
- `bug` without an open issue number;
- a recorded ratio that differs from the fresh measurement by more than the
  tolerance (stale records fail).

"We are safe code" or "we validate more" without a measured number is not a
justification.

### 4.2 Measuring what a guard costs

BR10 §2.3 forbids feature flags or switches that turn a guard off in a library.
BR11 does not weaken that. Allowed methods, in order:

1. `limit-raised`: the guard is a public limits value; run at default and max.
2. `twin`: an unguarded copy of an isolated operation in bench code, both
   measured (the BR10 unguarded twin, reused).
3. `ablation`: a committed patch applied to a scratch copy of the source in the
   nightly job. It never enters the library or a shipped artifact. A patch that
   no longer applies fails the job.
4. `profile`: callgrind attribution, for checks too fine to remove
   (e.g. bounds checks). Weakest; says so in the record.

## 5. Noise control

| measure | use | gates? |
|---|---|---|
| instructions (callgrind, `Ir(k=2) - Ir(k=1)`) | ratchet, growth, guard cost | yes, on PRs |
| heap allocations and bytes (VER07 `AllocCounter`) | budgets | yes, on PRs |
| hardware instructions (`perf_event`) | when live | no |
| paired wall clock (VER07b, 40 pairs, 1.05 factor) | parity thresholds | nightly only |
| single wall clock | information | never |

- Instruction counts are load-independent. They are not time: SIMD and cache
  behaviour differ (JPEG: 11x instructions, 8.5x time; URL: 1.3x
  instructions, 0.42x time). So PRs gate on **our own** instruction history,
  and **reference** thresholds are judged on nightly paired time.
- callgrind (valgrind) is the CI instruction counter, installed as a pinned
  apt tool. PRs gate on instruction and allocation counts. Nightly runs judge
  paired wall-time ratios on GitHub-hosted runners.
- Tolerance 2%: `HashMap` seeds and allocator differences move counts slightly.
- Toolchain, reference versions and valgrind version are recorded. A change to
  any of them re-baselines in its own commit.
- PR runs: affected Venture packages, small and typical fixtures,
  instructions and allocations. Target: a few minutes.
- Nightly: all packages, all fixtures, paired timing, ablations, on
  GitHub-hosted runners. Those are shared machines, so a threshold breach needs
  two consecutive nights before it opens an issue, and each result records the
  runner's CPU.
- Following the repo's lessons: no bare wall-clock asserts; both variants read
  the same prebuilt input; show that a gate fails against a bad implementation.

## 6. Ratchets

Committed per package: instructions and allocations per fixture, and the parity
status.

- Instructions and allocation bytes may not rise past tolerance without an
  updated record in the same PR, with the reason.
- A workload's `status` may not move from `pass` to anything else without a
  reviewer-visible diff of the reason.
- The number of `bug` entries is shrink-only, except when a new package or a
  new reference is added.
- A measured improvement over 10% lowers the baseline in the same PR.
- A security or correctness fix is never blocked by this gate; it records the
  new cost and, if over threshold, opens the issue.

## 7. Publication

- **Committed data** (source of truth), one file per package to avoid merge
  collisions: `code/benchmarks/venture/parity/<pkg>.json`: the deterministic
  counts, the last measured ratios, date, revision, CPU, OS, toolchain,
  reference versions.
- **Raw evidence**: VER07b reports as nightly CI artifacts, replayable with
  `benchmark-tool paired-replay`; full log kept on failure (the retention rule of [VER07z](VER07z-microbenchmark-ci-evidence.md)).
- **Page**: generated from the data by a repo program and deployed with the
  existing Pages workflows. One table per package: ours, references, ratio,
  status, linked justification and issue. It must meet PF02 at 320 px: tables
  in a labelled, focusable local scroll region, light and dark, no page-level
  overflow.
- Release notes for Venture link the page. A slow entry is shown, not hidden.

## 8. Phasing

| phase | content | exit |
|---|---|---|
| 0 | fix what makes numbers meaningless: main decode bugs (JPEG, GIF), CSS rejecting Bootstrap | references and ours agree on output |
| 1 | VER07 amendments; `venture-parity-refs`; `*.perf.json` checker with negative controls | checker fails on a planted breach |
| 2 | benchmarks for JPEG, GIF, CSS, HTTP, URL; seed ledger from the baseline, every breach an issue | ledger committed |
| 3 | PR instruction/allocation ratchet; growth checks | gate live |
| 4 | nightly paired run; published page | page live |
| 5 | HTML tokenizer/tree, PNG, WebP, layout, paint | all closure packages declared |

## 9. Issues

| issue | work |
|---|---|
| #23270 (with #23091) | css-parser rejects Bootstrap |
| #23269 | css-lexer fixed cost per call, and pattern-by-pattern throughput |
| #23230 | JPEG decode speed |
| #23595 | HTTP response head parsing |
| #23596 | css-parser parse speed |
| #23597 | Venture packages have no benchmarks |
| #23598 | the reference comparison crate |
| #23599 | ledger, justification checker, page |
| #23600 | instruction counter in CI, release builds |
| #23601 | paired collection with very different speeds |

## Appendix: baseline, 2026-12-26

Dated evidence that informed the thresholds. It is a snapshot, not the ledger.

**Conditions.** Intel Xeon 2.10 GHz, 4 vCPU KVM guest, load average 13 to 34
from other work, rustc 1.100.1, default release profile. Measured with the
VER07b paired library from a scratch harness that is not committed, using 9
pairs (6 for the 4096x4096 JPEGs), below VER07b's 40: indications, not
verdicts. Instruction counts (callgrind) do not depend on load.

**References.** libjpeg-turbo 2.1.5, giflib 5.2, `zune-jpeg` 0.4.21,
`jpeg-decoder` 0.3.2, `gif` 0.13.3, `image` 0.25.10, `cssparser` 0.35.0,
`lightningcss` 1.0.0-alpha.72, `httparse` 1.10.1, `url` 2.5.9.

**Revisions.** main `3346f647f56`; hardened branches, not merged then: JPEG
`74a4def01af` (#23315), GIF `3ffda4a8aa1` (#23304), HTTP `da18445f6c2`, CSS
`15cb82822a7` (#23317 line of work).

Ratios are ours / reference; "br" is the hardened branch.

| workload | ours | reference | wall ratio | instructions |
|---|---|---|---|---|
| JPEG 33x29 4:2:0, br | 54 us | turbo 21 us | 2.6x | - |
| JPEG 960x1280 4:2:0, br | 26 Mpx/s | turbo 224, zune 154 Mpx/s | 8.5x, 6.4x | 11x turbo |
| JPEG 4096x4096 4:2:0, br | 22 Mpx/s | turbo 173 Mpx/s | 7.7x | - |
| JPEG 4096x4096 4:4:4, br | 20 Mpx/s | turbo 162 Mpx/s | 7.8x | - |
| JPEG 4096x4096 4:4:4, main | 1.7 Mpx/s | turbo 93 Mpx/s | 54x | - |
| GIF 100x100, br | 107 us | giflib 100, `gif` 88 us | 1.10x, 1.21x | 1.43x, 1.28x |
| GIF 4096x4096 photo, br | 52 to 74 Mpx/s | giflib, `gif`, `image` | 0.90x, 1.07x, 1.03x | 1.21x giflib |
| GIF 4096x4096 flat, br | 135 to 145 Mpx/s | giflib, `gif` | 0.55x, 1.10x | 0.71x giflib |
| CSS lex, Bootstrap 281 KB, main / br | 7.9 / 6.1 MB/s | `cssparser` 198 MB/s | 25x / 32x | 28x / 32x |
| CSS lex, 15-byte sheet, main / br | 1.2 ms | `cssparser` 0.24 us | about 5,000x | 4,400x / 5,600x |
| CSS parse, 270 KB, main / br | 1.0 / 0.9 MB/s | `lightningcss` 30 MB/s | 34x / 36x | br 33x |
| HTTP head, 11 headers | 1.21 us | `httparse` 0.21 us | 5.2x | 3.2x |
| HTTP head, 99 headers | 12.8 us | `httparse` 1.85 us | 6.9x | 8.0x |
| HTTP client, injected transport, br, 11 / 99 headers | 3.8 / 40 us | `httparse` head parse only | 19x / 21x | 17x / 24x |
| URL parse | 0.20 us | `url` 0.47 us | 0.42x | 1.3x |

Notes on reading it:

- The CSS parse input is Bootstrap 5.3.3 without the 20 of 1,312 top-level
  rules css-parser rejected (#23270).
- The HTTP client row is not like for like: it includes URL parsing, the
  request and the body.
- **Two correctness failures on main at that revision.** The JPEG decoder
  returned `Ok` with wrong pixels on 4:2:0 input (mean error 53 to 72 of 255
  against libjpeg-turbo; 0.02 on the branch), so no 4:2:0 timing of main is
  given. The GIF decoder rejected all three test GIFs with an invalid LZW code,
  so main has no GIF figures. #23315 and #23304 carry the fixes.
- Hardened branches against main where both were right: CSS lexing cost 15 to
  26% more instructions; the HTTP client over loopback took 1.04x (11 headers)
  and 1.33x (99 headers) as long; JPEG 4:4:4 was 8x faster.
- Not measured: HTML, PNG, WebP, layout, paint, peak memory.
