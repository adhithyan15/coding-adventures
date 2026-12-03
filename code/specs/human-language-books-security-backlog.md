# Human Languages Books security backlog

Owner: the Books security loop. Baseline: `8deb7efbfe` (2026-11-29).

## Goal and working cycle

Book content arriving in a pull request must not read runner files into a
published artifact, execute a local build configuration, select an unreviewed
publisher implementation, or overwrite newer/immutable publication state.
Keep the build read-only and credential-free; publication retains its separate
least-privilege job and complete-book gates.

Use one active Books PR. Before selecting work, fetch main, inspect open PRs,
re-measure the remaining acceptance and order the queue by security impact and
dependencies. Commit specifications before implementation. Validate real refusal
controls and applicable book builds, obtain independent security review, push,
monitor the current head's required checks/conflicts, and enable auto-merge once
the reviewed head is healthy. Verify the merge and clean its worktree before
the next item. Log discoveries here with their dependencies before reprioritizing.
Do not cancel another run or relax a required gate to make progress.

Current user override (session started 2026-12-02 Pacific): CI is backlogged.
Keep prepared changes local; no pushes, PRs, hosted reruns or publication until
the user says CI is ready. Local preparation is not delivery or issue closure.

## Ordered queue

| Order | Work | Acceptance and dependencies | Status |
|---:|---|---|---|
| 1 | BS01 — TeX input policy (#12753) | Pin `openin_any=p` in the shared driver. Prove that the real driver refuses absolute, parent and dotfile reads while a permissive control reads the same harmless sentinel; local inputs and standard packages still work. Build all 23 books on real TeX Live and retain manifest/log-warning evidence. | Delivered in merged PR #20401 (`97d8b2a236ab4b1e19d6d7cdc68de83b2c048491`), including the #20410 bidi/layout prerequisite. Reviewed final head `5e45cdbc11f0ebd9e3313817835afd12da74989f` has a successful check rollup (11 success, 25 skipped); the PR records real strict acceptance for all 23 books. Reconcile the still-open issue scope; do not repeat BS01. Specification: `book-tex-input-policy.md` |
| 2 | BS06 — Native-reader isolation (#20405) | A real strict-driver PDF stream fixture embeds a harmless external sentinel through xdvipdfmx despite `openin_any=p`. Isolate the native toolchain's filesystem/network and credentials, prove actual stream refusal with a positive control, then validate all books under the effective boundary. | Prepared locally in `73b6695085`: tracked public staging, namespace confinement and bounded PDF/log export. The old unpublished commit could not be recovered; its evidence is not inherited. Nine real native controls and 18 unit tests pass. Matching Debian bidi inputs repaired local layout validation: all five controls and the actual Arabic book now pass with zero warnings. The complete corpus rerun remains pending; independent review/hosted acceptance wait for CI availability. |
| 3 | BS02 — SVG converter boundary (#12754) | Re-inventory the current SVG corpus and installed renderer; test file/network inclusion and entity hazards against real conversion. Implement a bounded, format-aware accepted-input contract if needed; preserve every supported generated figure and validate all books. | Prepared locally in `453ac4c4c5`: all 1,181 SVGs pass unchanged; eight grammar/corpus/driver-dispatch tests pass. Actual native controls verify static figure compilation and local/network/XInclude refusal. Complete final-head native compatibility and required hosted checks remain pending. |
| 4 | BS03 — Action identities (#12754) | The two third-party publishers are already SHA-pinned. Verify their version identity, pin the remaining Books first-party build/cache/artifact actions to reviewed full SHAs and add a non-vacuous workflow contract guard. Keep supported runtimes and credentials unchanged. | Prepared locally in `ff2d0ba53b`: all 15 invocations use nine verified identities; annotated publisher tags peeled to their existing commits and every action's Node 24 metadata checked. Eleven offline guard/mutation tests pass, including hidden encoded YAML action cases. Token permissions and action inputs/environments are unchanged; hosted checks/review pending. |
| 5 | BS04 — Publication ordering and immutable replay (#18279) | The existing read-only preflight already implements ancestry/release checks. Audit its time-of-check/write boundary and asset integrity; test older-run refusal, exact replay and mismatch. Verify an actual main publish and safe replay before closing. | Depends on security controls and exact current-source publication audit |
| 6 | BS05 — Release 403 (#18274) | Explain the effective permission failure with exact job/token/rules evidence and verify tag, source and assets after a justified retry. Keep write credentials out of PR/build jobs. | Safe retry depends on BS04; external repository policy may require owner action |

## Verification dependencies

- #18036: TeX bootstrap/mirror reliability. Fix or diagnose only if it blocks
  current acceptance. Preserve package integrity and watchdogs.
- #18010: runnerless Books jobs. Diagnose current allocation/concurrency if
  required checks cannot run; a delayed success is not a root-cause fix.
- #15531: shared Pages writers. Coordinate serialization with other publishers;
  a Books-only lock cannot prove safety against an unrelated writer.

## Baseline observations and evidence boundaries (before #20401)

- The baseline driver pins shell escape off and `openout_any=p`, but leaves
  `openin_any` at the TeX distribution's default. It uses isolated generated
  compile inputs and checks book-tree symlinks/configuration files.
- A real TeX Live sentinel probe on 2026-11-29 reads an external file under `a`
  and refuses it under `p`. Both engine invocations can exit zero: refusal must
  be demonstrated by the actual read/PDF result, not an assumed exit failure.
- MiKTeX does not promise the same environment-variable policy. BS01 establishes
  the Linux TeX Live gate; it must not claim a cross-distribution sandbox.
- A setting or a version string is not acceptance evidence without an effective
  negative control and the actual supported-input build.
- BS01 compatibility discovery: latexmk expands a root found through
  `TEXINPUTS` into an absolute XeLaTeX argument, which `p` refuses. Keep the
  restriction and use a fixed, trusted `\input{book.tex}` engine entrypoint;
  the existing isolated-input guard is the regression witness for this path.

## Completion ledger

The original planning commit delivered no implementation. Current delivery was
reconciled on 2026-12-02 (Pacific): #20401 is merged at
`97d8b2a236ab4b1e19d6d7cdc68de83b2c048491`; final reviewed head
`5e45cdbc11f0ebd9e3313817835afd12da74989f` has a successful check rollup,
with 11 successful and 25 skipped checks. BS01 and the #20410 compatibility
repair are delivered; native-reader isolation #20405 and the remaining queue
retain their separate acceptance. These observations are not new native tests
or a claim that every still-open issue is closed.

### Historical validation notes (recorded before that merge)

The pending wording below records intermediate findings. #20401's final-source
validation and merge supersede the BS01/#20410 delivery blockers described here.

- Full-corpus compatibility discovery: shared preambles use parent-relative TeX inputs. BS01 must migrate these to basename lookup through the exact `_shared` search root; native font readers remain outside the `openin` claim.

- Native-reader discovery (#20405): xdvipdfmx can include external file bytes in
  a PDF stream despite the TeX read policy. A test-owned sentinel was observed
  in the real driver's PDF; visible PDF text alone would miss this. Keep the
  narrow BS01 claim and prioritize effective process isolation next.
- Local validation was partitioned into four disjoint strict-driver groups
  after Arabic passed. Interrupting Bengali left a partial auxiliary file;
  preserve/reset only known regenerable output and require a clean Bengali
  retry before accepting the union of all 23 manifests.

- BS01 warning prerequisite #20410: original main reproduces deferred bidi chapter-width reset and a trailing table space. Keep baselines unchanged; the real regression fixture is RED before correction, with full-book acceptance required after the shared compatibility fix.

- Final native warning scan: four loose chapter-contents lines across Spanish/Malayalam/Persian and Spanish bold-mono fallback remain acceptance blockers. Repair real edge spacing and font selection under #20410; retain zero-warning baselines and rerun the affected shared layout across all23.

- Full23 final rerun compiled every track, but #20410 remains open: the ordinary-book contents patch partially matched existing ragged-right glue in Japanese/Marwadi/Punjabi (419/223/266 underfull lines). Preserve those definitions, add actual-definition native coverage, and repeat corpus acceptance before closure.
