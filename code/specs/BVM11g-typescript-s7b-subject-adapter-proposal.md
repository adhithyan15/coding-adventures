# BVM11g — TypeScript S7b subject-call adapter proposal

**Status:** spec-only proposal. No implementation, S7b completion, adopter, or
Board VM lane credit is authorized by this document.

**Purpose:** choose the next small generic TypeScript v2 runner increment after
the S7b binding parser/kit: turn one already-resolved host export into a
type-checked Warrant subject call. The operation shape is useful for the
canonical Board VM CRC operation (`Bytes -> U16`), while this increment remains
independent of Board VM and does not execute a Board VM export.

## 1. Current state and dependencies

This inventory is based on `origin/main` at `460234f710fa093782f9c9f2fa5bf114efef217e`.

The TypeScript `warrant-corpus` package has the S7a library under
`src/v2/`: strict corpus/chunk readers, IR values and evaluation, enumeration,
fault compilation, `loadV2Corpus`, `runSuite`, `checkWork`, and a kit runner for
six categories. `runKit` digest-checks each indexed fixture file, but
`KNOWN_CATEGORIES` does not yet include `v2-binding`; unknown v2 categories are
skipped and counted unrunnable if their required level is implemented. The
public `src/v2/index.ts` explicitly calls the binding, session, and manifest
the S7b layer.

The portable backlog records the old TypeScript L0 lane WD-102 as delivered;
that is the v1 `ct-compare` runner and does not close S7b. Its CV2-S1–S13 row
predates some current v2 source and is a historical queue snapshot. For this
proposal, VER04r §13 is the staging contract: S7b follows S5d, has to implement
the v2 binding/session/manifest path and byte-identical `conformance_sha256`
and `conformance_run` values, and S7c is a separate `ct-compare` migration.
The current source tree confirms the S7a library exists, while the S7b modules
do not.

The accepted local proposal `BVM11e` and exact candidate `30c24b629f9051d31ba2ec4897f3eff86e430681`
cover only the pure binding parser, validator and all 176 committed
`v2-binding` cases, with opaque parsed handles and kit integration. That work
is local and is not on this proposal's main-based parent. It is a prerequisite
for the subject adapter: the adapter consumes the parser-owned normalized
binding and may not parse `evidence.bindings` a second time.

The TypeScript v1 package already has `src/binding.ts`, `src/session.ts` and
`src/manifest.ts`. They demonstrate the repository's established export
resolution and subject-call seams, but v2 must implement the VER04r v2
contract over `V2Corpus`, `Program`, `Value`, and the v2 binding shape. This
proposal does not copy a second runner or change v1.

The TypeScript Board VM package and its source-loading prerequisite are also
local, unpublished branches. Checkpoint `39e427890e1a2a94e96e6510ded8bc524ce84d9b`
qualifies Node 22 source imports and the actual CRC export as a package
regression only. It is not a generic v2 source resolver, a lane run, or a
manifest. The eventual adopter additionally depends on the shared neutral
corpus in open PR #20858 (`board_vm_crc`, `crc16(data: Bytes) -> U16`, claim
domain `Bytes<1>`); open PR #20855 is the native Rust CRC adopter and roadmap,
not a TypeScript runner. Neither PR implements the S7b subject/session path.

## 2. Proposed bounded increment

Add one production module, `typescript/warrant-corpus/src/v2/subject.ts`, with a
small, opaque `V2Subject` call wrapper. It receives a normalized binding minted
by the S7b parser/validator, the already-validated `V2Corpus` type/signature
metadata, and a map of actual callable exports supplied by the later session
loader. It does not discover exports, read paths, import modules, read fixture
files, schedule cases, or write a manifest.

The initial supported signature subset is deliberately the plain value path
needed for useful first calls: `Bool`, fixed-width integer types, `Nat`, `Int`,
`Bytes`, `Bytes<N>`, and tuples composed of those values where the lane's
implemented levels permit them; operations have no `Result` return, no mapped
errors, no `inout`, and no `fresh` requirement. Unsupported live operation
metadata is a harness refusal before any case runs. A missing IR level is
handled by `loadV2Corpus` as `not-live` under VER04r §4.1 and §16.18; the
adapter must not silently widen `IMPLEMENTED_LEVELS` or compile missing-level
types.

The proposed API is intentionally small and cannot be called with a forged
binding or caller-built signature:

```ts
export interface V2Subject {
  call(op: string, args: readonly Value[], width?: number): Value;
  callsTo(op: string): number;
}

export function makeV2Subject(
  binding: ParsedV2Binding,
  corpus: V2Corpus,
  host: V2BindingHost,
  exports: ReadonlyMap<string, (...args: unknown[]) => unknown>,
): V2Subject;
```

`ParsedV2Binding` is the opaque parser-owned token defined by BVM11e. The
factory revalidates it against the already-validated corpus and runtime host
description, snapshots the resulting normalized data into private state, and
validates export completeness before the first call. It returns an opaque
wrapper. `V2BindingHost` is the shape defined by BVM11e. The export map is
keyed by Warrant op name and is made only after the future source resolver has
verified the binding's declared `export=` names. It is not a second binding
registry.

For each call, the wrapper checks arity and any declared width, converts the
canonical Warrant values to the lane host forms, invokes exactly the resolved
export once with no receiver, checks the returned host value against the
declared Warrant result type without coercion, and converts it back to a
canonical `Value`. In particular, `Bytes`/`Bytes<N>` arguments are fresh copies
so host mutation cannot alter evaluator-owned bytes; a `U16` host value is a
finite integer in `0..65535`, not a rounded, wrapped, or string-coerced value.
The call counter increments at the invocation boundary and is queryable per
op. A wrong type or value uses the existing `type-mismatch` failure id; an
unmapped throw uses `unexpected-error` from VER04i §6.2. Neither is converted
to a success value. This slice adds no new Warrant refusal reason or manifest
field.

The API is a call wrapper, not a case runner: the later session compares its
return value and `callsTo` result with corpus expectations. No call outcome is
persisted here.

## 3. Tests and falsification controls

Tests exercise the public `makeV2Subject` API from the package's existing v2
test suite. They do not add a second CLI, harness, fixture registry, corpus, or
Warrant evaluator. The controls use small deterministic test exports and
spec-authored local signatures so they test the production adapter seam rather
than copied test logic.

Required positive cases:

- A real function is invoked once per `call`; `callsTo` distinguishes zero,
  one, and repeated calls.
- A `Bytes -> U16` export receives the exact input bytes in order and its
  integer result is returned as a canonical `Value`.
- The wrapper accepts exactly the host representations required by VER04r
  §7.2–§7.3 and rejects invalid ranges, wrong arity, wrong widths, non-integer
  numbers, `NaN`, infinities, `-0` where the representation forbids it, and
  wrong result shapes without coercion.
- Host mutation of a copied byte argument does not mutate the canonical input
  held by the caller; mutating input after a previous call cannot change that
  call's result or retained metadata.

Required named semantic negative controls:

- A deterministic test export for a `Bytes -> U16` probe is compared with
  independently pinned expected results. A test-local wrong export that flips
  one result bit disagrees on the same public adapter path; the observed call
  count remains one. This is a test-local adapter falsification control, not a
  claim that the Board VM export ran.
- An adapter mutant that passes the caller's original `Uint8Array` rather than
  a copy is caught by a host function that mutates its input and by a post-call
  assertion over the original canonical bytes.
- An adapter mutant that skips the subject call is caught by a required call
  count assertion, even if a cached or hard-coded expected result is returned.
- A result mutant that coerces a fractional or out-of-range `number` into a
  `U16` is caught by the named invalid-result case.

Each control must fail when its corresponding deliberately wrong adapter rule
is enabled in an isolated test copy and pass with production code. Controls
identify the exact test case, exercise the public module, and leave source and
committed evidence unchanged. No mutation writes a manifest. These controls
show the call-wrapper seam only; they do not establish source provenance, a
complete corpus session, or manifest integrity.

## 4. Boundaries and later S7b steps

This increment does **not**:

- resolve `import` or `source` against a package root or load actual production
  modules;
- construct the runtime `host` description for the `v2-binding` validator;
- execute `V2Corpus` suites, examples, controls, aliasing probes, `fresh`,
  error discriminators, `inout`, or `ensures`;
- calculate `conformance_sha256` / `conformance_run`, write or check a v2
  `warrant-lane-evidence-v2` manifest, or establish source-bound evidence;
- compare TypeScript's conformance values byte-for-byte with the Python S6b
  runner;
- modify the v1 compiler, v1 corpus, or ct-compare v1 binding; or
- create a Board VM Warrant lane, import the CRC package, or claim CRC results.

The remaining S7b work still needs (1) a secure source resolver and actual
module import, (2) a corpus session that drives suites, examples, negative
controls, aliasing/fresh/error/inout semantics and checks expected calls, and
(3) the v2 manifest writer/check plus exact conformance digest parity. These
steps must follow VER04r §7, §9, §11, §13 and §14. The complete S7b lane is a
gate before S7c; this proposal does not infer that S7c has started or redefine
its scope.

## 5. Same-increment evidence refresh and review gate

Any production change under `typescript/warrant-corpus/src` changes the v1
`runner.src_sha256`, because the current v1 digest covers the complete `src`
tree, including `src/v2`. The implementation PR for this component therefore
must mechanically regenerate both `typescript/ct-compare/evidence/test-manifest.json`
and `domain-labels.json` in that same increment with the package's existing
producer, preserving v1 cases, bindings, corpus/spec digests, and outcomes.
Only mechanically produced digest/toolchain fields may change. A spec-only
proposal does not change the digest. Do not migrate ct-compare to v2 as part of
this refresh.

The generic adapter implementation requires review of the exact source head,
all v2 package checks, full coverage of the added module, named mutant
controls, and the mechanically refreshed v1 outputs. That review grants no
Board VM or other adopter credit. A later source-resolved session and v2
manifest must pass the complete v2 kit and all VER04r S7b requirements before
the CRC adopter can bind the real TypeScript export. The CRC adopter then uses
the canonical shared `board_vm_crc` source and `Bytes<1>` claim, imports the
actual public `crc16CcittFalse` export from the accepted source-loading
prerequisite, and separately proves its one-byte results against the
independent Python fixture and the committed `crc16 xor-lsb` control. Fuzz
remains deferred, and no package-wide, MCU, AOT, physical-board, CVE, or release
claim follows from this sequence.
