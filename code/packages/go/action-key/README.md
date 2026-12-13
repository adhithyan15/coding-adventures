# Action key

`actionkey` computes Kiln's existing schema-1 action keys and related section
and traced-state digests. It is a standalone Go module with only standard
library dependencies. Its value-in, bytes-out API is usable without the Kiln
program, a filesystem, a process runner or a default service provider.

The normative byte contract is [KILN02](../../../specs/KILN02-key-encoding.md),
with legacy semantics in [KILN03](../../../specs/KILN03-legacy-keys.md) and
[KILN04](../../../specs/KILN04-traced-read-sets.md). The extraction contract is
[KILN10](../../../specs/KILN10-standalone-action-key.md). It preserves existing
keys, validation errors, ordering and copy behavior.

## Compute a key

```go
import actionkey "github.com/adhithyan15/coding-adventures/code/packages/go/action-key"

action := actionkey.Action{
    OS: "linux", Arch: "x64", Target: "example", Phase: actionkey.PhaseBuild,
    Recipe: []byte("caller-specified canonical recipe"),
}
preimage, err := actionkey.Preimage(action)
if err != nil {
    // Refuse malformed facts rather than repairing them.
    return err
}
key, err := actionkey.Key(action) // SHA-256 of those exact preimage bytes.
_ = preimage
_ = key
```

`Action` describes platform, optional host identity, target/phase, opaque
canonical recipe bytes, inputs, reads, consumed dependencies, tools and
environment. The caller supplies these facts and their meaning. Files,
dependencies, tools and environment must already be strictly ordered as their
contracts specify. Validation refuses duplicates, invalid UTF-8, malformed
paths, unsupported tags and incorrectly sized identities. SHA-256 is mandated
by this protocol; it is not an injected host service or configurable algorithm.

`Validate` checks an action; `Preimage` returns its length-framed bytes; `Key`
hashes them. `KeyOfPreimage` and `Hex` hash raw bytes and format a digest.
`FilesDigest`, `ConsumedDigest`, `ToolsDigest` and `EnvDigest` retain the exact
section framing. `LegacyRecipeFiles` and `LegacyRecipe` frame existing legacy
recipe bytes. State/listing/package digest helpers and `StrongConsumed` retain
the existing traced-key protocol; `SortedConsumed` is an explicit composition
helper, whereas action validation never silently sorts.

## Ownership and bounds

Values contain caller-owned mutable slices and an optional `HostImageID`
pointer. Calls are synchronous: do not concurrently mutate any reachable
value while a call uses it. Use `Action.Clone()` explicitly when an independent
snapshot is needed. `Clone` copies nested digest/identity slices and host
identity. `SortedConsumed` copies rows but retains the nested key-byte slices;
the extraction intentionally preserves that shallow-copy behavior.

The package makes allocations proportional to supplied inputs and preimages.
It adds no new aggregate budgets. An adapter accepting untrusted data must
bound acquisition, counts and aggregate lengths before constructing values.
The key validates representation, not the truth of supplied input facts or
the authority of their producer. It does not read a source tree or observe an
execution. Equal keys alone establish no deterministic execution, complete
read set, cache eligibility, reusable output, certificate or Warrant result.

## Boundaries and verification

The runtime directly uses byte/string operations, sorting, SHA-256, hex and
pure error construction. It has no host-service calls and declares an empty
capability set. Standard-library implementation dependencies are not a claim
that every transitively linked package lacks host symbols. No new runtime
sandbox or whole-program effect-analysis qualification is asserted.

Kiln's `internal/key` facade aliases the public values and delegates operations
to this implementation. The vector JSON parser/verifier, the native vector
file reader and the maintenance generator stay in Kiln. The single unchanged
golden corpus remains `code/specs/fixtures/kiln/key-vectors-v1.json`; the public
module's tests use in-memory values and hand-written expected bytes.

Run `go vet ./...` and `go test -count=1 -cover ./...` from this module. Run
`go test -count=1 ./internal/key` from Kiln to check the shared corpus and the
facade. The uncached flag matters because that corpus is outside Kiln's module
directory. Host-specific native execution qualification remains a separate
Kiln gate.
