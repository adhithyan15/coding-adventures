# BVM11g — TypeScript S7b subject-call adapter proposal

**Status:** spec-only proposal. No implementation, S7b completion, adopter, or
Board VM lane credit is authorized by this document.

**Purpose:** choose the next small generic TypeScript v2 runner increment after
the S7b binding parser/kit: turn a parser-owned binding token, a loader-minted
corpus context and one already-resolved host export into a type-checked Warrant
subject call. The operation shape is useful for the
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
by the S7b parser/validator, the exact `V2Corpus` object returned by the
loader, a host description, and a map of pre-resolved callable exports supplied
by the later session loader. It obtains types and raw operation metadata only
through the private loader snapshot. It does not discover exports, read paths,
import modules, read fixture files, schedule cases, or write a manifest.

This is deliberately a first call-path slice, not a complete S7b lane. Its
parameter types are scalar `Bool`, `U8`, `U16`, `U32`, `U64`, `I8`, `I16`,
`I32`, `I64`, `Nat`, and unsized `Bytes`; its result types are `Bool`, the
integer types, and `Nat`. The committed `ct-compare-warrant-v2` corpus
exercises `Bytes` and `U64` parameters and `Bool` results, but has no
numeric-returning operation. Package tests therefore create bounded
temporary corpus directories from that committed corpus, each adding one
otherwise-unreferenced scalar identity operation and matching binding entry,
and load them through the real `loadV2Corpus` path. These temporary corpora
exercise every supported numeric result representation at its minimum,
maximum, and invalid boundary without adding a persistent fixture, registry,
or claim that a production export ran. A temporary `Bytes -> U16` operation
exercises the canonical CRC shape at the adapter boundary. `Int` is
forbidden recursively in op signatures by VER04r §2.1 and R105; model-only
`Int` support is irrelevant to this adapter.
`Nat` is a `bigint` in `0..=2^64-1`, as the current v2 value codec specifies.
Operations in this slice have no `Result` return or mapped error, no `inout`,
no `fresh`, and no `ensures`. The adapter supports no named `width_params`,
literal-width `Bytes<N>`, or runtime-width argument. Any `args=` or `ret=` binding
override must equal the single canonical TypeScript representation below. A valid
binding using other legal v2 features remains valid Warrant data, but this
partial adapter reports a setup refusal when a case attempts to call an
unsupported operation, before that operation is invoked; supported operations
in the same corpus remain callable. A session using this partial adapter must
not turn an unsupported-operation refusal into a passing run. It must not
relabel that refusal `BindingInvalid` or as a v2 case outcome. Missing IR levels remain
`not-live` under VER04r §4.1 and §16.18; the adapter never widens
`IMPLEMENTED_LEVELS`.

The supported host mapping is closed for this increment: `Bool` is primitive
`boolean`; unsigned and signed 8-, 16- and 32-bit integers are integral
`number`s in their exact mathematical ranges; `U64` and `I64` are `bigint`s in
their exact ranges; `Nat` is `bigint` in `0..=2^64-1`; `Bytes` is accepted
only as an input and is a same-realm built-in `Uint8Array`. Byte results,
`Bytes<N>`, `Tuple`, `Option`, `Result`, records,
variants, lists, named widths and `Int` are outside this increment's
subject-call subset. A representation that differs from this mapping is a
setup refusal, not a coercion. For `number`, require a finite integer in the
exact signed or unsigned width range and reject negative zero. For `bigint`,
require the exact `U64`, `I64`, or `Nat` bound. For `Bytes`, require the
same-realm built-in `Uint8Array` with a fixed ordinary `ArrayBuffer`, a live
view, and at most 4096 bytes.

The proposed API is intentionally small and cannot be called with a forged
binding, corpus identity, or caller-built signature:

```ts
export interface V2Subject {
  call(op: string, args: readonly Value[]): Value;
  callsTo(op: string): number;
}

export function makeV2Subject(
  binding: ParsedV2Binding,
  corpus: V2Corpus,
  host: V2BindingHost,
  exports: Map<string, unknown>,
): V2Subject;
```

`ParsedV2Binding` is the opaque parser-owned token defined by BVM11e. The
factory accepts only the exact `V2Corpus` object returned by `loadV2Corpus`
and the exact parser-owned binding token. `V2Corpus` is a mutable public object
and its public `Program` maps are not trusted input. At load time,
`loadV2Corpus` must retain the strict-JSON parsed raw `module`, `types`, and
`ops` from `corpus.json` before `readOp` transforms the op rows—including
`width_params`, `fresh`, `inout`, `ensures` and other metadata that `readOp`
does not retain—into a deeply frozen, plain-data private record. The parse
tree is privately owned, so freeze it in place instead of making a second copy
of attacker-sized nested metadata. After the existing 16 MiB input-byte cap,
apply a bounded iterative walk to the retained type/op trees: at most 65,536
visited JSON values, 1,048,576 UTF-16 code units across string values and
property names, and depth 64. A tree over any snapshot bound is a corpus error
before `readCorpusPart` transforms operations. These are additional loader
limits: a `corpus.json` that fit the prior 16 MiB byte cap can now be rejected
if its types/ops metadata exceeds a snapshot budget. The existing corpus
checks still apply, and the S7b binding-context preflight validates the fields
it consumes; the snapshot alone does not certify ignored metadata.
`readCorpusPart` constructs fresh `TypeTable` and `OpSig` data rather than
retaining references to the private JSON subtrees, so mutation of the public
`Program` maps cannot mutate the snapshot. A module-private `WeakMap` keys that
snapshot by the exact returned `V2Corpus` identity. An internal accessor used only by
`src/v2/subject.ts` rejects a copied, forged, or unrelated corpus object with a
fixed `BindingArgumentError`; it never reconstructs the raw metadata from
caller-visible `part.program.ops`, `levels`, or suite records. It also never
accepts caller-built signatures. The parser validator receives this private
raw `{types, ops}` context and the runtime host description before the subject
wrapper is constructed. It creates a private invocation schema from that raw
snapshot and keeps any derived `TypeTable`, operation signatures and counters
in module-private state; it does not read the caller-visible `Program` maps.
The wrapper exposes no metadata objects or mutable maps.

`V2BindingHost` has the shape defined by BVM11e. In this slice the caller
supplies a trusted host description and a pre-resolved in-process `Map` of
export names to values. This is an explicit assumption for this internal
adapter seam: the factory can check that each normalized `export=` resolves to
a callable value, but it cannot prove that a name came from the declared
`import` or `source` path. The later S7b source resolver must establish that
provenance. The factory reads the map through the built-in `Map` entry
operation captured by the module, not caller-overridden map methods,
snapshots each required callable, and resolves by the actual normalized
`export=` name. Two ops may
name the same export and receive the same callable where the binding contract
allows it; the map is not keyed by op and is not a second binding registry.
Before returning, the factory checks `lane == "typescript"`,
`binding.module == snapshot.module`, total binding coverage, and callable
resolution for every normalized export. It records the support status of each
op in private state but does not reject a whole mixed corpus merely because an
unreached op uses a feature outside this first-call subset. Before an op is
invoked, `call` checks that op against the subset; an unsupported op fails
before the counter changes. A future session cannot write a passing manifest
after such a failure. This lets a test exercise one supported op in a real
committed corpus that also declares `Result` operations without pretending the
partial wrapper implements them. The factory returns an opaque wrapper with
its own copied context and call counters.

The API error boundary is closed and does not add a Warrant result code:

- Invalid JavaScript arguments, a forged `ParsedV2Binding`, a non-loader
  `V2Corpus`, an overridden/non-Map export container, an unknown `call` op,
  invalid canonical argument values, or `callsTo` on an unknown op raise the
  fixed non-echoing `BindingArgumentError` before invoking the subject.
- A valid binding/corpus/host combination whose called operation uses an unsupported
  byte results, `Bytes<N>`, `Tuple`, `Result`, `Option`, data type, named width, `inout`,
  `fresh`, `ensures`, or representation raises a fixed non-echoing
  `SubjectSetupError` with the closed code `unsupported-contract`. Missing or
  non-callable values for a normalized export name are setup errors with code
  `export-resolution`; they
  are not `BindingInvalid` because the binding file may be valid while the
  supplied pre-resolved module is wrong.
- After invocation, an invalid returned value is the existing
  `type-mismatch`; a throw of any value, including a string or non-Error, is
  `unexpected-error`. Those failures count one call. A known bound op not yet
  called has count zero. The factory snapshots the export map, so later map
  changes do not change which function is invoked.

`BindingArgumentError` and `SubjectSetupError` are harness/API errors. They
must never be returned as a v2 kit outcome or relabeled as one of the 39
`v2-binding` file reasons. No path, input text, map key, or thrown payload is
included in their messages.

For each call, the wrapper checks that the op is bound and the argument list is
a dense, exact-arity array of parameter values, using own data values without
calling caller-defined getters or array methods. Caller misuse, an unknown op,
or an invalid canonical argument raises a fixed, non-echoing
`BindingArgumentError` before
the counter changes. For each bytes parameter it validates a genuine, live,
fixed-backing `Uint8Array` with a maximum length of 4096 **before copying**;
resizable and shared backing stores, detached views, proxies and other typed
array classes are refused. Each bytes argument gets its own copy, so two
parameters that refer to the same input view still receive distinct host
buffers. Each argument copy is independent of the canonical Warrant value and
of other arguments.

The wrapper then invokes exactly the resolved export once with no receiver.
The per-op counter advances only at this invocation boundary. Returned values
are checked against their declared host representation without coercion and
copied into canonical values. A wrong host result uses
`type-mismatch`; a synchronous throw of any value uses `unexpected-error` from
VER04i §6.2. Both failures count the one invocation. Under the trusted-host
assumption that exports return ordinary same-realm native promises with the
standard `Promise` constructor and species, such a returned `Promise` is not
awaited: the wrapper attaches a rejection sink through the captured intrinsic
and reports `type-mismatch`. It does not read or invoke a caller-defined
`.then` property. This does not promise rejection suppression for decorated,
subclassed, cross-realm, or otherwise hostile promise objects, nor does it
install a process-wide rejection hook. A test uses a normally settled ordinary
promise with standard constructor/species and observes its sink. A hostile
thenable-like object with a `.then` getter is rejected as an invalid result
without reading that getter. An invalid argument or a refusal before
calling the export leaves the count unchanged. `callsTo` returns zero only for
a known bound op that has not yet run; an unknown op is `BindingArgumentError`.
No new Warrant refusal reason or manifest field is added.

The API is a call wrapper, not a case runner: the later session compares its
return value and `callsTo` result with corpus expectations. No call outcome is
persisted here.

## 3. Tests and falsification controls

Tests exercise `makeV2Subject` and the loader-minted context from the package's
existing v2 test suite. They do not add a second CLI, runner, fixture
registry, corpus, or Warrant evaluator. Context/identity tests load the
committed `ct-compare-warrant-v2` corpus through `loadV2Corpus`; they then
mutate public `V2Corpus` fields and `Program` maps and show that the private
snapshot and subject call remain based on the bytes that were loaded. A spread
copy or caller-built `V2Corpus` and a forged parser token must fail before any
call. The committed corpus also supplies metadata counterexamples: `eq_fixed`
has a named `width_params` entry, while `select_bytes` has `fresh: true` and a
`Result` return, despite `readOp` not retaining those fields. Those operations
must fail as unsupported before invocation; `eq` and `eq_u64` exercise
supported calls. The call controls use small deterministic test exports, but
signatures and metadata come from an actual loaded corpus, not a test-built
`Program`. The test binding is formed in memory from the package's committed
v1 binding bytes with only the required v2 `depth` and `levels` directives;
there is no second checked-in binding or registry.

Required positive cases:

- A real function is invoked once per `call`; `callsTo` distinguishes zero,
  one, and repeated calls.
- The `ct-compare` `eq` operation receives the exact `Bytes` inputs in order
  and its Boolean result is returned as a canonical `Value`; `eq_u64` exercises
  the `bigint` host representation.
- A map entry is selected by the normalized export name, not the Warrant op
  name. The committed `ct-compare` binding's `eq` operation calls `ctEq`; a
  decoy under the `eq` key remains unused. Two ops naming one export resolve
  to the same captured callable.
- The wrapper accepts exactly the closed representations above and rejects
  invalid numeric ranges, wrong arity, sparse or proxied argument arrays,
  non-integer numbers, `NaN`, infinities, forbidden `-0`, over-limit,
  resizable, shared, detached or wrong-class byte views, and wrong result
  shapes without coercion.
- Host mutation of a copied byte argument does not mutate the canonical input
  held by the caller; two byte parameters referencing one input arrive as two
  independent buffers. Post-load mutation of public corpus maps does not
  change the private binding snapshot.

Required named semantic negative controls:

- A deterministic test export for `Bytes -> Bool` is compared with
  independently pinned equality results. A test-local wrong export that flips
  the Boolean disagrees on the same public adapter path; an export-side
  witness independently records one invocation. This is a test-local subject
  falsification control, not an adapter mutant or a claim that the Board VM
  export ran.
- An adapter mutant that passes the caller's original `Uint8Array` rather than
  a copy is caught by a host function that mutates its input and by a post-call
  assertion over the original canonical bytes.
- An adapter mutant that skips the subject call but increments its own counter
  is caught by the independently observed export-side witness (a private
  closure count plus call log), even if a cached or hard-coded expected result
  is returned.
- A result mutant that coerces a non-Boolean value into a Boolean is caught by
  the named invalid-result case. The exact `Bytes -> U16` range check remains
  a required later CRC-adopter test against its canonical shared corpus; this
  generic adapter slice does not claim that check has been exercised.
- A thrown string or non-Error is `unexpected-error`; an invalid return is
  `type-mismatch`; both increment the counter exactly once. Bad arguments and
  unsupported op metadata leave it at zero. An ordinary same-realm native
  Promise with standard constructor/species is not awaited and yields
  `type-mismatch`; its rejection sink is observed in the test. No rejection
  suppression is claimed for decorated or hostile promise objects, and a
  hostile `.then` getter is never read.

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
