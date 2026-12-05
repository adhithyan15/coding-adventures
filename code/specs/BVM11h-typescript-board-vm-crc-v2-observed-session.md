# BVM11h — TypeScript Board VM CRC through a Warrant v2 session

**Status:** generic TypeScript v2 runner implementation is complete in this
candidate and under final source/evidence review. The implementation does not
include a Board VM adopter or Board VM evidence manifest, sandbox,
runtime-jail claim, or release claim. This document preserves the design and measured-probe record as a
historical snapshot; its original private operational path locators have been
redacted. The reviewed source snapshot was `2ef9b56e107e70552039eb99b3faaebbc9765865`.

**Scope:** the separate adopter slice described here would execute the
committed `board_vm_crc` corpus against the actual TypeScript Board VM CRC
export, then produce and check evidence using the existing
`warrant-lane-evidence-v2` schema of VER04r §9.1. The generic runner
implementation does not close the multi-language adoption issue #20938 or
implement every Warrant feature.

## 1. Reviewed design-snapshot contracts

The neutral subject is `code/specs/board-vm-crc.warrant`; its generated
`code/specs/fixtures/board-vm-crc-warrant-v2/` contains one full 256-case
`Bytes<1>` suite, one example, and the `xor-lsb` control. Its `README.md` says
the committed corpus contains no binding or observed subject call. The Python
oracle at `code/packages/python/warrant-oracle/tests/test_board_vm_crc_reference.py`
compares the model against Python's independent `binascii.crc_hqx` and catches
a self-consistent wrong-model corpus.

The production TypeScript operation is
`crc16CcittFalse(input: Uint8Array): number`, exported from
`code/packages/typescript/board-vm-client/src/index.ts` and implemented in
`src/codec.ts`. The direct CRC path is pure; importing the package also loads
the client package's other exports. `required_capabilities.json` declares
caller-selected TCP connect/DNS and package-test fixture/process access. The
CRC session must not open a socket or infer that static capability analysis
enforces runtime effects.

The TypeScript Warrant v2 library already exports:

- `loadV2Corpus` and `runSuite` from `src/v2/corpus.ts`;
- `parseV2Binding` and `validateV2Binding` from `src/v2/binding.ts`;
- `makeV2Subject` from `src/v2/subject.ts`;
- `Program` from `src/v2/ir.ts`; a `Program` has a subject callback and counts
  actual `subject_op` calls;
- `runKit` from `src/v2/kit.ts`.

`makeV2Subject` consumes the parser-minted binding, exact loader-returned
`V2Corpus`, host description, and a pre-resolved export map. It validates the
`Bytes -> U16` signature and counts calls. It deliberately does not import a
module, resolve paths, run a suite, or write evidence. `runSuite` currently
checks enumeration and model digests without a subject. `runKit` executes the
shared conformance categories, including `v2-binding`, and does not execute a
Board VM export. Do not add a second subject wrapper.

The existing TypeScript v1 session and manifest are
`typescript/warrant-corpus/src/session.ts` and `src/manifest.ts`. They use the
v1 schema. Their `resolveExports` path demonstrates `realpath` containment
using `relativeInside`; it is not a v2 session or a runtime jail. At the reviewed design snapshot, the TypeScript v2 tree had no session,
source resolver, or v2 manifest/check module. The implementation described
by this candidate adds the generic runner. The Go Warrant package remains v1;
Git tree inspection found no Java or C# Warrant corpus lane at that snapshot.

PR #20875 (merged as `b473935e`) supplied the parser and subject adapter, not
S7b completion. PR #20858 (merged as `3b7a3788`) supplied the neutral CRC
corpus, not an SDK call or manifest. At the time of the reviewed design
snapshot, PR #20855 was open for Rust CRC/IR native evidence. PR #20935, which
supplied the Java codec foundation, has since merged. These are not TypeScript
v2 session dependencies. BVM11g is a historical proposal based on an older
main snapshot; this successor preserves its history.

## 2. Smallest S7b adopter slice

Keep the generic runner and Board VM adopter in separate PRs, as VER04r §13
does for S7b and its adopters.

**PR A: generic TypeScript v2 runner.** Add one generic session path which
composes the existing APIs:

1. Resolve repository root, package directory, corpus directory, and binding
   bytes from explicit runner configuration. Parse the binding once with
   `parseV2Binding`, validate it against the loaded corpus and host, and pass
   the resulting opaque token directly to `makeV2Subject`.
2. Resolve only the binding's declared `source` and `import` paths beneath the
   selected package directory. Canonicalize both with `realpath`, require the
   imported source file to be at or beneath the declared `source` root using
   the existing component-aware `relativeInside` rule (VER04i §7), and reject
   symlinks or non-files according to the Warrant source-tree rules. Do not
   search `node_modules`, resolve an arbitrary package name, follow a path
   outside the source root, or accept caller-injected exports.
3. Construct the export map from the resolved module namespace using the
   normalized `export=` names in the parsed binding. Pass only that map to
   `makeV2Subject`; the session must not parse binding syntax a second time.
4. Run the Warrant example, every live suite and applicable fault control in
   the specified order. Add an observed-suite entrypoint in `src/v2/corpus.ts`
   that reuses the loaded `Suite`'s `admit`, `body`, `expected`, binder domains,
   and chunk walk. For each admitted environment, execute `body.run(env)` with
   the `Program.state.subject` callback bound to the exact `V2Subject.call`,
   require the claim result to be `true`, and count calls at the actual callback
   boundary. Stream the same actual inputs and independent expected values
   while running that loop. Do not duplicate the parser/domain enumerator, call
   `runSuite`'s model-only walk and infer calls from it, or use
   `expected_calls` as observed calls.
5. Run the four inherited v1 conformance categories (`json`, `tagged`,
   `containment`, `label-digest`) and every applicable v2 category at the exact
   TypeScript levels actually declared by the session (`ir.core`, `ir.fixed`,
   and `ir.tuple` on the pinned source). Derive `conformance_sha256` and
   `conformance_run` only from cases that actually passed during this run; do
   not copy expected counts or digest values into a manifest.
6. Emit a canonical manifest only after every required step succeeds. A
   failure, unsupported subject contract, not-live required case/control,
   accepted-blind control, source mismatch, or call-count mismatch must leave
   no new passing manifest.

The current TypeScript kit knows `v2-binding`, but Python's current v2 kit
skips that category. Therefore full S7b conformance equality at the same level
set is an explicit prerequisite: the independent Python S6b runner must execute
`v2-binding` and every other applicable v2 case, and produce its own
run-derived digest/counts. Until that prerequisite is met, the TypeScript
runner may report only the cases it actually executed; it must not claim S7b
cross-lane parity, copy Python's missing cases/counts, or present itself as a
complete S7b lane. The TypeScript generic runner and the Python S6b completion
are separate work.

The generic runner implements the supported binding/subject feature set it
actually exercises. It does not claim support for `inout`, `ensures`,
`ir.data`, `ir.list`, or arbitrary TypeScript values. It preserves D64's
known-higher-level behavior: classify higher-level suites and controls as
`not-live` with their level, rather than silently dropping them. The CRC
adopter profile itself requires its example, suite, and control to be live and
run. Any unsupported contract or required not-live unit fails closed for that
adopter; it cannot become a partial pass.

**PR B: Board VM CRC adopter.** After PR A is reviewed and available, add the
package-root `evidence.bindings`, run/check commands, test routing, and
Warrant manifest for `typescript/board-vm-client`. It uses the generic session
without copying the loader or subject adapter. It owns the real CRC calls and
adopter-specific controls described in §4. PR B cannot substitute for or
silently absorb the generic runner's implementation.

## 3. Source and runtime boundary

The first adopter package is exactly
`code/packages/typescript/board-vm-client`; its lane binding follows the
existing package-root `evidence.bindings` convention, and its generated
manifest remains at `evidence/test-manifest.json` as VER04r §1.3 specifies.
Use the actual source entry `src/codec.ts`, which exports
`crc16CcittFalse` and is inside the declared source root `src`. At this source
snapshot its relative module edges are closed and finite: `codec.ts` imports
`./errors.js` and `./validation.js`; `validation.ts` imports `./errors.js` and
the Node builtin `node:util`; `errors.ts` has no imports. The reviewed loader
maps only those exact `(parent URL, specifier)` pairs to sibling `.ts` files,
permits that exact Node builtin, and refuses any undeclared edge, changed
parent/specifier pair, symlink, or resolution outside `src`. The
`warrant-src-v1` digest rooted at `src` covers the complete production source
tree there, including the imported closure. Do not load the package root
`src/index.ts`, because that entry also imports transport/session modules
unnecessary for the CRC operation.

The path boundary must be checked against real paths, not a string prefix, and
must preserve VER04i's `warrant-src-v1` production-source hashing rules as
incorporated by VER04r. Bind `source_sha256` to exactly the verified source
tree containing the imported `codec.ts`, `errors.ts`, and `validation.ts`;
bind `runner.src_sha256` to the v2 runner source; bind the corpus, Warrant spec,
binding, Node runtime, and conformance kit using fields already required by the
v2 manifest. Do not import `dist` as the Warrant subject, hash only TypeScript
while claiming to have run unverified JavaScript, add a parallel schema, or
write any manifest field by hand.

**Historical source-loader feasibility gate:** before implementation, the
pinned Node runtime and a finite, read-only probe verified the exact source
loader. The probe imported only `src/codec.ts` through the closed `(parent
URL, .js specifier) -> sibling .ts` map above, recorded canonical imported
paths and file hashes, called the actual CRC export on bounded literal
witnesses, and refused an unknown relative edge and a path outside `src`.
That probe did not implement the session, build or install packages, write a
manifest, modify package source, or claim lane evidence.

**Historical measured probe, reviewed by Astra for feasibility only.** The
retained receipt (local operational path redacted; filename
`probe-receipt.json`) has SHA-256
`bb54c56daa2a66f9becb62650bd8e1d7d84de7b53ee4d5ab7daf434b0ef9d3e6`. It
bound the runtime by content and platform, not by a mutable PATH lookup:
Node.js `v22.23.5`, `process.platform=linux`, `process.arch=x64`, binary SHA-256
`2f822d544601dfff107f57d945b649d15c5bf6302595735a6bd9cdc7ee9669bd` (ELF
BuildID `ed3a3e558c6d23af900859fc3d0623b731228988`). The historical probe argv,
in order, used the following executable and script paths (absolute local
locators redacted):

```text
[pinned Node 22.23.5 executable; absolute path redacted]
--experimental-strip-types
--experimental-transform-types
--experimental-loader
[external probe-loader.mjs file URL; absolute local path redacted]
[external probe-runner.mjs path; absolute local path redacted]
```

The pinned subject `entryURL` was the file URL for
`code/packages/typescript/board-vm-client/src/codec.ts`; the absolute checkout
prefix is redacted.
The measured loader SHA-256 is
`e784a41625cf81bf13412c2e1fab4880a7cd2ce6c1946d4be6ed559940931f09`. Its
closed source edges and loaded bytes were:

| Source URL | Edge | Target URL | Loaded-byte SHA-256 |
|---|---|---|---|
| `src/codec.ts` | `./errors.js` | `src/errors.ts` | `06f160280c8b2024cfc4a3601157e71b1d8959f106f7418d55c34299ddafde14` |
| `src/codec.ts` | `./validation.js` | `src/validation.ts` | `fb008cf3750432dcbc44a4f52eabab2397cea3109cb00852c9a73b43f68f2460` |
| `src/validation.ts` | `./errors.js` | `src/errors.ts` | `06f160280c8b2024cfc4a3601157e71b1d8959f106f7418d55c34299ddafde14` |
| `src/validation.ts` | `node:util` | Node builtin | covered by the pinned Node binary |

The full seven-file production `src` tree at the design snapshot had
`warrant-src-v1` SHA-256
`14a53c50e202aef0c7d3ab033c832ba48a814eb6c6802612ae6ed99a296754db`.
Pre-run, loader-observed loaded-byte, and post-run hashes matched; raw
source-edge/load events and argv, cwd, allowlisted environment, stdout and
stderr are retained in the receipt. The successful stderr artifact is named
`positive-source-crc-transform-types.stderr.txt` (SHA-256
`651621ed23dcc899b9e5ee9ae18fefbe9171c65df8ef66355ec8ef8bd64b230f`); it
includes both the `--experimental-loader` and `--experimental-transform-types`
warnings. The strip-only attempt is also preserved in the retained feasibility artifact
named `positive-source-crc.stderr.txt` (absolute local path redacted; SHA-256
`9c95d85424e31001506422bbbded000f0e54028a21b260ebd1433ac3f0f9a1c8`); it
failed on the real parameter property in `errors.ts` with
`ERR_UNSUPPORTED_TYPESCRIPT_SYNTAX`. Thus `--experimental-transform-types` is
required for this measured source path; strip-only mode is insufficient.

Against independent Python `binascii.crc_hqx` values, the actual source export
matched all 256 singleton inputs; empty input was `0xFFFF`, one zero byte was
`0xE1F0`, and `123456789` was `0x29B1`. Probe counters remain distinct: 256
singleton calls, one zero example call, and two direct literal witness calls.
The unknown-edge and outside-root fixtures were refused with
`ERR_PROBE_UNDECLARED_EDGE` and `ERR_PROBE_OUTSIDE_SOURCE_ROOT` before their
target markers executed. These are loader feasibility results only, not a
Warrant session, shipping build, source-proof claim, sandbox, or adoption.

Implementation must keep this runtime, ordered flags, entry boundary, edge
map, builtin allowance, and source semantics unchanged. Any change to the
runtime binary/version, flags, entry URL, dependency map, builtin allowance,
or resolution behavior requires a fresh feasibility receipt and review before
the implementation can claim this path. The eventual generic runner must bind
its own runner and loader sources in the existing manifest; this probe's
external loader is not a permanent product dependency or a substitute for
runner-source custody.

For a later adopter, the ordinary package build has a
separate shipping comparison: cleanly build `board-vm-client` into an isolated
output, load its published `dist/index.js`, and compare the CRC result against
the direct verified-source export over the same finite witnesses and all 256
singleton inputs. This is a build-equivalence control, not a second Warrant
run and not a source-hash substitute. The Warrant manifest binds only the
verified `src` execution; it never says the Warrant subject was the dist file.

The Warrant TypeScript session executes imported package code in its own Node
process today; source containment and static capability analysis do not deny
network, filesystem, or process calls. This CRC run is for trusted repository
source, makes no network call, and must not be described as sandboxed. Do not
add an invented jail, capability exemption, release tier, or manifest key. If
the existing applicable report surface can express it, report `sandbox:
absent` and `release_ready: false`; otherwise keep this a plain trusted-source
test receipt and state the limitation in the report prose until VER04r's
existing report/check path can carry it.

## 4. First adopter and independent checks

Use the committed corpus and binding fixture, not a temporary synthetic
corpus. The binding maps `crc16` to the real `crc16CcittFalse` export with
`Bytes` input represented as a same-realm `Uint8Array` and `U16` represented as
a checked integer `number`. The full `crc16_singleton` suite must invoke the
production export exactly 256 times and report the corpus's `full` label,
one chunk, and observed 256 calls. The `singleton_zero` example also invokes
the real export.

The existing Warrant reference expression and committed chunk expectations
are not copied from the production CRC function. Preserve the separate Python
`binascii.crc_hqx` check as an independent source oracle. Add finite literal
subject witnesses derived independently from that oracle, including empty
input and the published `123456789 -> 0x29B1` value; these direct API witnesses
are separate from the 256-case Warrant count and are not used to inflate it.

The `xor-lsb` negative control must wrap the real export through the same
subject/session path and be caught by the required Warrant suite. It must fail
at the named semantic assertion, not at compilation, process startup, or a
generic error. Retain a source-changed one-bit/polynomial mutant in a separate
copy and prove the named literal or Warrant case fails for the expected value.

Keep the executions and their counts separate in receipts: the clean
`crc16_singleton` suite has 256 cases and 256 observed calls; the
`singleton_zero` Warrant example is one example and one additional observed
call; the `xor-lsb` control is its own faulted suite rerun with its own actual
call count and caught-case result; the empty and `123456789` direct API
witnesses are test controls, not Warrant cases or suite calls. Do not fold
control reruns or direct witnesses into the clean suite count.

Before each baseline or mutant execution, retain exact hashes for the
production source tree, binding/corpus/spec/fixture bytes, test source, runner,
tool/compiler/runtime, executable/build output, and exact argv/cwd/environment
context. Use a fresh output directory for each build and never reuse a
baseline binary for a mutant. Retain stdout, stderr and exit status. A
control's independent judge requires the intended named assertion and result;
a nonzero exit alone is not a caught control.

## 5. Manifest and drift gate

Use the closed `warrant-lane-evidence-v2` schema in VER04r §9.1 without a new
schema name. The run derives its `depth`, `levels`, `not_live`, suite rows,
observed calls, domain labels, chunk digests, `conformance_sha256`, and
`conformance_run` from work actually performed. The manifest writer must not
reuse a prior test result, copy expected counts from the corpus, or infer
observed calls from `expected_calls`.

The same session's `--check` must reload the current corpus, binding, source,
kit, and imported export through the approved resolver, repeat the selected
run, and compare the generated canonical manifest to the committed bytes. It
must fail closed on changed source, binding, corpus, fixture, runner, toolchain,
run depth, level list, expected counts, calls, suite/chunk digest, conformance
digest/counts, unknown keys, and unsupported feature levels. A manually edited
manifest that happens to satisfy structural JSON parsing is not evidence.

Run all four inherited v1 categories and every applicable v2 conformance case
from actual execution; pin which categories ran and which higher-level cases
are `not-live`. Do not omit a known category. The Python current v2 kit skips
`v2-binding`, so no exact same-level TypeScript/Python conformance equality may
be asserted until the independent Python S6b runner executes that category.
That S6b parity is a prerequisite for the S7b cross-lane claim, not a count to
copy into TypeScript's manifest. This session's v2 manifest check is scoped to
the TypeScript lane. The generic `ca-assurance-report` v2 validator remains S9
and is not represented as implemented by this slice.

## 6. Board VM adopter acceptance and non-claims

The generic runner is implemented, but this document does not deliver the
separate Board VM adopter. A future adopter must satisfy the following before
it can claim a checked Board VM CRC run:

- current pinned Node/package build gates and all relevant TypeScript Warrant
  tests;
- exact 256/256 real export calls, the independent oracle and literal
  witnesses, the `xor-lsb` fault caught by the suite, and no failures;
- strict v2 manifest write/check and fresh-source/corpus/runner/kit drift
  controls;
- four inherited v1 categories and every applicable v2 category run and
  recorded honestly; no cross-lane S7b equality claim until Python S6b executes
  `v2-binding` at the same level set and independently matches the values;
- full production-source coverage reported from the exact source-bound run,
  with the actual denominator and remaining misses stated; no imported
  execution path or test code counted as production source coverage;
- an explicit report that sandbox is absent and release readiness is false
  when the existing report surface supports those fields; otherwise a plain
  trusted-source receipt with no new tier or jail claim.

The Board VM CRC adopter is not evidence for Rust, Go, Java, C#, other SDKs, all S7b
features, hardware, TCP behavior, a universal CWE exclusion, fuzzing, or a
CVE-free/release-ready claim. Issue #20938 remains open until each claimed
language lane has its own actual export execution and checked strict v2
manifest; a shared TypeScript session or this readiness spec alone does not
close the multi-language adoption backlog.

## 7. Historical generic-runner implementation plan

Historical PR A described the generic TypeScript runner only. The implemented
runner uses the source-loader semantics above and carries its own tracked
runner/loader source hashes and raw run receipts; it does not depend on the
external probe directory. The original implementation sequence was:

1. Add a v2 session entrypoint composing `loadV2Corpus`,
   `parseV2Binding`/`validateV2Binding`, `makeV2Subject`, `Program`, and
   `runKit`. Keep v1 entrypoints unchanged. Run all four inherited v1 kit
   categories and every applicable v2 category; carry higher levels as
   D64 `not-live` rows instead of dropping them.
2. Add an observed-suite path in `src/v2/corpus.ts` which reuses each loaded
   suite's compiled `admit`, `body`, `expected`, binder domains and chunk
   iteration. Call `Program.state.subject` through the `V2Subject` on the
   actual subject IR, compare each admitted body result, and record actual
   calls/digests in that same loop. Keep the current model-only `runSuite`
   contract for corpus consistency checks.
3. Add the v2 manifest writer/checker under `src/v2/` using the closed §9.1
   schema and existing `warrant-src-v1`/runner digest rules. Emit only from a
   successful run. Bind the loader code in runner source custody; a generated
   external loader is not an untracked execution dependency.
4. Before a passing implementation gate, settle the generic bootstrap
   boundary: the measured probe starts Node with an external loader, but the
   existing TypeScript runner is normally started as a package process. The
   implementation must prove how it passes a validated per-run source root
   and closed import-edge map to the loader before the subject import while
   keeping the loader and runner source-bound. Do not switch to
   `module.register`, a different Node flag order, a broader in-root resolver,
   or an un-hashed `.mjs` helper without new feasibility evidence and review.
5. Test PR A with isolated generic source modules and corpus fixtures. Named
   controls must reject missing/unknown exports, changed source/corpus/runner
   bytes, an unknown internal import edge, an outside-root path, a supported
   CRC wrong-result mutant, and stale/unknown-key manifest fields before
   passing evidence can be written. Controls need pre-execution source/tool
   hashes and named semantic outcomes.

PR A remains generic: it adds no Board VM binding, Board VM manifest, source
adoption claim, or shipping-dist comparison. The Python v2 runner must first
execute `v2-binding` for the same level set before PR A may claim S7b parity.
PR B is a separate Board VM adopter PR after PR A is reviewed and merged; it
adds the package-root binding, actual CRC Warrant session, source-bound
manifest and `--check`, the clean shipping-dist comparison, and adopter-level
controls. Neither PR may claim a runtime jail or a release tier from this
probe.
