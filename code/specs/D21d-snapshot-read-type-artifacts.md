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
