# D21d — Deterministic snapshot reader type artifacts, still partial DATA

Work item #22036, child of #22032, after reviewed D21c head
53177253d4daf4e82dd165cc025f622ec7b437aa. Commit before tests/code.
No sealed guard/issuer/provider, executable generator boundary, arg-target
adoption, actual source/CI closure qualification or capability authority is
implemented. #22032/#22033/#22034 and all F13 blockers remain open.

## 1. Pure input and partial output

Extend the existing package, not a parallel generator. Add two fixed-arity APIs:
`emitSnapshotReadTypes(manifestBytes, catalogBytes)` and
`requireSnapshotReadTypes(manifestBytes, catalogBytes, actualGeneratedBytes)`.
Both re-admit the document inputs through D21c. Do not accept caller-supplied
catalog projections, parser/hash/provider callbacks, output paths or limits.
Existing document APIs, schema/taxonomy/profile/limits and fixed refusals stay
unchanged. Reuse their captured native element/ordinary-buffer brand checks.

Return frozen owned metadata: `kind: types-only-data`, descriptive
`generatorFormat: d21-snapshot-types-v1`, `runtimeGuard: unavailable`,
`authorization/eligibility: not-evaluated`, canonical manifest/catalog strings,
and one frozen artifact with fixed path `src/capabilities.generated.ts` and
ASCII `content`. This is canonical input correspondence, not original raw
source-byte identity, authenticated generator origin, a capability certificate
or an implemented runtime guard. Emit no weak guard or success stub.

## 2. Fixed type contract and safe source encoding

The sole file contains comments and erased TypeScript declarations only. No
imports, value exports, class/constructor, mint, backend, host objects or runtime
code. Use a non-exported declared unique-symbol type brand and exported readonly
types for SnapshotReader, Capabilities, error kinds and read/close outcomes.
The brand deters accidental structural construction; a cast defeats it and no
sealed authority is claimed. The trusted future guard must check a private grant
record independently, not object fields or this type brand.

SnapshotReader has exactly `read(requestedBytes: number)` returning a Promise
of readonly `{kind: data, bytes: Uint8Array, eof: boolean}` or readonly
`{kind: error, error: SnapshotReadErrorKind}`, and `close()` returning a Promise
of readonly `{kind: closed}` or the same error. The exact eight error strings
are D21c InvalidRequest/Denied/Closed/BudgetExceeded/Busy/Interrupted/Io/Unsupported.
Capabilities is a readonly bag with exactly the admitted resource label as a
quoted property key and SnapshotReader type. No path/list/write/open/parent or
public mint surface. A type-level readonly byte property does not freeze its
contents; the eventual provider must return owned copies as D21b requires.
No binding protocol/cancellation implementation is implied by these types.

Include the generator format tag and canonical input strings in single-line
comments, each represented as a JSON string with every non-printable/non-ASCII
UTF-16 code unit escaped as a fixed lowercase four-digit Unicode escape. There
are never actual CR/LF/Unicode line separators inside caller-derived comment
text; block/comment markers remain inert in that single-line comment. All other
source fragments are fixed text, the quoted admitted ASCII resource label and
fixed error names. Never splice caller justification or unchecked identifiers
into executable syntax, block comments, paths or directives. Preserve exactly
one terminal LF and deterministic key/order/escaping behavior.

## 3. Drift bytes and fixed budgets

Generated ASCII content is nonempty and at most 65,536 bytes. Reject a larger
output with fixed `generated` data error; no truncation. The exact emitted source
is the sole expected artifact for this profile; another/orphaned path cannot be
selected through this API. The drift API accepts only nonempty genuine native
Uint8Array data over ordinary buffers, capped at65,536 before copying; shared/
non-byte/proxy views and caller getter/iterator hooks remain unsupported. Compare
exact bytes, not whitespace-normalized text, and refuse mismatches with fixed
`drift` code. On match, return the same partial metadata; matching is not release
approval. Existing input/catalog/manifest codes/messages are unchanged; only the
new APIs use generated/drift codes.

Refactor private byte ownership into one small module with two fixed exported
internal entry functions (document cap 16,384; generated cap 65,536), sharing the
captured native slot checks. No public adjustable limit or hostile test seam.
Keep the strict JSON reader/field policy unchanged; verify structural provenance
apart from moving that byte helper. Canonical-equivalent formatting preserves
the output; raw-source whitespace identity still belongs to #21161. Future
#22032 must bind actual catalog/schema/generator/build inputs and drift CI via
the existing source-input infrastructure before any qualifying activation.

## 4. Compiler and rejection controls

Test real emitted declarations with pinned TypeScript using owned temporary
inert source files. Test-only fixed compiler subprocesses have no shell, a 10s
timeout and 64 KiB output cap; cleanup only the owned temporary directory. Compile
positive read/close/data narrowing, and meaningful expect-error controls for
write/open/list/parent/mint/value construction/unknown resource and readonly
bag changes. Check missing private brand using a methods-only Pick, not an
unrelated invalid expression. Excess-property controls are compile-time checks,
not exact runtime sealing. Exercise the type checker by requiring a deliberately
invalid fixture without expect-error to fail; do not count a disabled compiler
or unchecked directive as a negative-control pass. Verify actual erased JS has
only the empty module marker after compiler comment removal.

Exercise original/lowered catalog and canonical-equivalent inputs, actual byte
mismatches/stale/orphan-shaped data, unsupported fields/operations, error arity,
all native byte-brand controls, immutability, and caller text with raw Unicode
line separators, controls, directive/comment markers and quotes. Check the
ASCII/header/output boundary using whole emitted files; do not lower constants
or replace globals/host/compile functions to create evidence. No generated JS
is executed and no native Rust/candidate/compiler/container is invoked.

Keep runtime dependency tables empty and dev tool lock identities unchanged;
bump the local unreleased package version to 0.2.0, add build/test script coverage
for both explicit test files, update README/changelog. No new package, shared
configuration dependency, auditor counts or manifest grants. Run meaningful
coverage>=95%, strict build/compiler tests, old data regressions, candidate
policy scope, relevant unchanged metadata/provenance and docs/lessons/whitespace;
then independent exact-head review and verified local shelf. Preserve the
borrowed checkout and two-PR queue/free-slot/fresh-main delivery obligations.

The emitter size guard is defensive: the admitted v1 fields/justification bounds
keep complete outputs below that ceiling. Exercise the real65,536/+1 boundary
on supplied drift bytes and label padded-at-cap mismatch data accurately; do
not claim a complete valid maximum output or patch limits to hit the guard.
Move the prior catalog implementation verbatim to catalog.ts behind an index
barrel so the type emitter can import it without a circular dependency; prove
that module text and original test file remain exact.


## 5. Standalone main delivery after actual catalog admission

This delivery starts at fresh main6f472cdeab679aec8419f5260c0d9c07dc83c093,
after catalog#22060 actually merged asd58a0b76284a6c8dbd0e66c08dcb2820f149168f
at expecteda1d3e8f2d9fbf50c4b47ebb43569c6e0cd56b1c0 with both native
required gates successful. All fourteen current generator package blobs exactly
match the original catalog dependency53177253d4daf4e82dd165cc025f622ec7b437aa.
The later upstream Rust game-asset-pack change is preserved, not exercised or
qualified by this TypeScript-only slice.

Preserve the complete reviewed type-artifact slice at
74a0e5c9e6aca6948a9d658eab62bf1fb59e4f28: thirteen non-spec changed paths
byte-for-byte, plus this entire original normative prefix. Add only this main
delivery appendix and validation observations to the specification. No later
catalog-input/binding/registry/guard warehouse features enter this delivery.
Retain current main D21b/D21c and portability inventories; no project is added.
Commit this delivery specification before tests and source copies.

Keep the old catalog source verbatim in catalog.ts behind the barrel, original
catalog test exact, and prove the strict JSON logic changed only by moving its
native byte helper into bytes.ts. Only local package version records advance
to0.2.0; all development lock identities remain exact. Preserve metadata/BUILD/
capabilities/config/shared schemas and all Go/model/CI behavior. Recheck the
actual original diff rather than treating every inherited file as a new feature.

Run fresh strict build, all old/new Node groups and meaningful library coverage,
actual compiler positives/negatives and erased output checks, targeted metadata/
taxonomy/scoped policy/docs/lessons/whitespace and exact source/lock/blob/mode/
unchanged-main proofs. A fixed compiler fixture is not runtime guard execution,
source/tool/CI authenticity, complete effects, sealed authority or qualification.
Require independent exact-final-head review before normal push, PR attachment
and protected squash auto-merge. Verify actual merge twice plus both native
named gates, archive/fetch/prove final AND original shelf reachability, then
remove only the clean OWNED delivery checkout. This copied delivery does not
make the original shelf an ancestor; preserve both histories. Max two own PRs;
active failures/conflicts/actual merges interrupt lower-priority warehouse work.
No nativeSDK/candidate/LLVM/container/private actual evidence/registry/publication/
key/account/enrollment/signing/F13 or package qualification operation.

Fresh observations: ten Node groups pass with zero skips; library coverage is
100%lines/functions and99.05%branches. The emitter's defensive size refusal
remains unreachable under admitted v1 fields; supplied-artifact65,536/+1 controls
do not claim a complete maximum output.28targeted taxonomy/TypeScript metadata
tests pass;8scoped TS files have zero policy findings; docs/3003lessons/whitespace
pass. All13non-spec blobs/modes match the reviewed original. The catalog source
and its original test are exact531772; JSON is byte-exact after only the native
helper removal/import/call, and the moved native logic differs only by a private
fixed-role cap parameter. Lock data changes only two owned version fields.

The fresh existing Go main-source binary ran only a metadata dry-run at
9c3b2fbd5d0c05da97cdfd134ebc03caf150be94: exit0/stderr0,6458discovered packages,
exactly typescript/capability-ts-generator affected, no BUILD execution. This
validation appendix changes no source/test/config/tool input from that checked
head. All unrelated upstream Rust, shared schema, auditor, Go/model, allowance
and CI bytes remain exact the stated actual main. No runtime/qualification pass
is inferred from these bounded development checks.
