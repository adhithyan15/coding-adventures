# KILN10 — A standalone Go action-key brick

## Scope and authority

Extract the existing pure Go Kiln action-key implementation into
`code/packages/go/action-key`, using package name `actionkey` and module path
`github.com/adhithyan15/coding-adventures/code/packages/go/action-key`.
The package owns the protocol computation; Kiln explicitly imports it through
an internal compatibility facade. There must be one implementation of every
encoder and digest operation, rather than copied implementations that can drift.

[KILN02](KILN02-key-encoding.md) remains normative for key-schema version 1.
[KILN03](KILN03-legacy-keys.md) and [KILN04](KILN04-traced-read-sets.md)
retain their existing semantics. This extraction changes package ownership,
not the meaning, validation, encoding, hashing, error strings or ownership
behavior of their values. The existing SHA-256 computation is required pure
computation: add no algorithm option, provider abstraction, tool kind, key
section, semantics version or generic serialization framework.

This brick does not associate an execution with an action key. Native recipe
semantics, frozen-snapshot projection, input-bound receipts, cache admission,
restore, execution skipping and dependency cutoff remain separate work. It
does not establish deterministic tools, hermetic reads, source-to-artifact
correspondence, authenticated producers, release approval or Warrant evidence.
It changes no native receipt or execution/publication behavior.

## Pure package boundary

Move the existing `code/programs/go/kiln/internal/key/key.go` and `traced.go`
computations together. They share private framing and validation helpers;
those helpers remain private instead of becoming a general framing API.
Preserve the literate explanations and existing exported names:

- Schema, phase, file/tool kind, environment-origin and traced-entry constants.
- `FileEntry`, `Consumed`, `Tool`, `EnvVar`, `Action`, `NamedFile`,
  `ListingEntry` and `EntryDigest`, including the deep-copy `Action.Clone`.
- `ValidatePath`, `Validate`, `Preimage`, `Key`, `KeyOfPreimage` and `Hex`.
- `ToolsDigest`, `EnvDigest`, `FilesDigest` and `ConsumedDigest`.
- `LegacyRecipeFiles` and the existing `LegacyRecipe` compatibility operation.
- `AbsentDigest`, `DirectoryDigest`, `FileDigest`, `LinkDigest`,
  `MissingPackageDigest`, `NotDirectoryListingDigest`, `ListingDigest`,
  `TracedPackageDigest`, `CheckEntryName`, `StrongConsumed` and `SortedConsumed`.

Preserve parameter/result types, ordering, nil/empty behavior, copying versus
borrowing, refusal cases and exact error text. Do not strengthen validation
or make borrowed slices immutable as incidental migration changes. In
particular, the encoder refuses noncanonical order; it does not sort caller
actions. Callers retain responsibility for validating the truth and authority
of their supplied facts. A successful key computation establishes only the
specified encoding and digest of those values.

The runtime package accepts values and bytes. It imports no Kiln program or
other repository module, and requests no host resource: no filesystem, native
path/descriptor, process, environment, clock, randomness, network, standard
stream or platform FFI. Its capability declaration has an empty capabilities
array and validates against the existing required-capabilities schema. There
is no external resource operation for which to generate or inject an
interface. Do not invent a service dependency merely to wrap pure SHA-256.

## Kiln compatibility and conformance boundary

Keep the path `code/programs/go/kiln/internal/key` available. Alias moved
types and constants, and provide ordinary forwarding functions for moved
operations. Type aliases preserve assignability and methods such as
`Action.Clone`; do not use new wrapper value types. Functions must not be
mutable exported function variables. The facade owns no encoder or digest
implementation. Existing Kiln consumers may retain their current imports.

Keep the vector JSON types, parser, verifier and generator in Kiln. The
`ReadVectorFile` native adapter, its bounded reader/regular-file checks and
platform-specific open implementations also remain there. Neither vector
file loading nor JSON conformance helpers become public library authority.
The facade and conformance helpers call the public brick, with no import from
the public brick back into Kiln.

The single committed corpus remains
`code/specs/fixtures/kiln/key-vectors-v1.json`, byte-for-byte unchanged.
Keep its existing generator and its checked-in definitions as the explicit
maintenance tool; do not invoke regeneration as an extraction step. Existing
preimage/key/refusal and traced-vector checks continue to exercise this corpus
through the facade. Add no copied corpus or per-package vector registry.

Move pure white-box assertions with the implementation. Carefully split tests
that mix private encoder checks with JSON builders or native file loading:
retain every existing assertion, using public action values directly where
needed, while native/vector assertions remain at their owning boundary.
Do not export private helpers or import Kiln into the new package to make its
tests compile. The new package's tests require no fixture-file or host I/O.

## Module, build and selection integration

Give the public package its own Go module, BUILD, BUILD_windows, README,
changelog and schema-valid capability manifest. Build/test commands include
uncached tests and vet. Add a local require/replace from Kiln and tidy the
affected modules; preserve the existing in-repository-only dependency policy.

Use existing Go discovery/dependency resolution and source-input rules:
recursive `.go` sources and module metadata already describe this brick.
No new source-hasher policy, shared registry fingerprint or external fixture
dependency is introduced by this scope. Verify existing boundary sync checks;
if an unexpected generated/source-ownership change is required, report it for
review before widening scope. Protected site-policy/hash and Warrant work
remain outside this extraction.

Extend the existing explicit Kiln gate dependency/package/path selection and
the dedicated declared-package workflow's path triggers to include the new
module. Verify the existing resolver supplies its sparse dependency closure;
do not add another discovery or selection framework. Other execution and
failure-control commands retain their behavior.

## Acceptance and limits

The extracted package must exceed 95% statement coverage with meaningful
normal and invalid-input tests, including hand-written preimage checks,
collision controls, all section validators/digests, deep-copy behavior and
legacy/traced operations. Report coverage for this package independently;
the predecessor combined package's coverage is not its qualification.

Run the existing corpus/conformance and facade tests uncached (`-count=1`),
including invalid inputs and tampered expected-vector controls. Confirm the
committed corpus bytes are unchanged. Compile all Kiln packages/tests and run
affected legacy, record, ledger, source and CLI/dependency-policy tests with
the new module binding. Exercise a separate consumer importing the public
module and computing known keys without a Kiln import or runtime host service.

Verify Go formatting/vet, module tidiness, capability schema, selection/sparse
closure and source-boundary metadata. Inspect production imports and calls for
ambient host dependencies; report the examined scope and analyzer/runtime
coverage gaps. Pure computation and interface discipline are not OS sandbox
qualification. Cross-target compilation, if performed, is compile-only
evidence and makes no browser-runtime or all-host native execution claim.

Complete independent correctness/security review at the final integration
head before any publication. Keep this extraction separate from native action
projection, site replay/cache policy and protected release/Warrant work.
