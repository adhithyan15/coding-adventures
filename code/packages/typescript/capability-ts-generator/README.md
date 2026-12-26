# Capability TypeScript Generator — DATA admission and partial types

D21c admits bounded operation-catalog and schema-v1 requirement
bytes. It emits frozen data with authorization/eligibility `not-evaluated`.
D21d additionally emits narrow erased type declarations and checks their exact
bytes. Executable guards, closure/CI identity checking, sealed bindings and
providers are not implemented here. No package is qualified for publication.

```typescript
import { decodeOperationCatalog, admitReadRequirement } from "@coding-adventures/capability-ts-generator";
// Both byte arrays are supplied explicitly by the caller; no files are opened.
const catalog = decodeOperationCatalog(catalogBytes);
const requirement = admitReadRequirement(manifestBytes, catalogBytes);
```

The fixed fs/read profile describes one immutable snapshot and read/close only.
The catalog may lower positive ceilings within 64 KiB per read, 8 MiB total
reservations and 4,096 attempts; a read ceiling cannot exceed total reservations.
Admission of data is not approval of a changed policy. A future generator must
bind exact reviewed catalog/source/tool identities; a future trusted issuer
must prove actual resource scope, attenuation and lifecycle separately.

The manifest projection supports exactly one fs/read requirement, no exceptions,
and a concrete lowercase resource label (one ASCII component, up to 64 chars).
It is a strict subset of the existing shared schema; broader legitimate
manifests, arg targets and directory profiles are explicitly unsupported here.
Canonical output preserves Unicode data without normalization and is independent
of input whitespace/key order. It is data correspondence, not trusted origin.

Catalog/manifest inputs are genuine ordinary-buffer Uint8Array data, copied
after the 16 KiB cap.
The private strict reader refuses duplicate keys (including escaped aliases),
unsafe/non-integer numeric spellings, malformed UTF-8/Unicode, trailing syntax,
more than eight containers or 1,024 values/object keys. Fixed errors carry no
caller text. Frozen outputs contain immutable canonical strings and owned
metadata; no caller callbacks or provider hooks are accepted. VM intrinsic
integrity is assumed, not established as ambient-host/kernel isolation.

The private reader adapts the pure technique in warrant-corpus/src/jsonio.ts;
that host-aware module is not imported or changed. Production sources import
no node host APIs and acquire no backend. Development dependencies are pinned
compiler/type inputs only; runtime dependency tables are empty. The self-contained
configs and compiled output remain inside this package.

Run `npm ci --ignore-scripts`, `npm run build` and `npm run test:coverage`.
The package's portable BUILD recipes run the same checks; no platform result
beyond the actual exercised host is implied. See [D21c](../../../specs/D21c-snapshot-catalog-data-admission.md)
and [D21b](../../../specs/D21b-single-snapshot-reader-adoption.md). Follow-ups:
#22032 generation, #22033 bindings and #22034 separate codec consumer. Native,
browser, complete-effect, source/origin/runtime and F13 checks remain blockers.

## Partial snapshot type artifacts

`emitSnapshotReadTypes(manifestBytes, catalogBytes)` returns one frozen
`types-only-data` artifact at `src/capabilities.generated.ts`. Its metadata says
`runtimeGuard: unavailable` and keeps authorization/eligibility unevaluated.
`requireSnapshotReadTypes(manifestBytes, catalogBytes, actualGeneratedBytes)`
refuses any byte difference. The document cap remains 16 KiB; supplied generated
bytes have their separate fixed 64 KiB cap and the same native byte/ordinary
buffer checks. There is no caller-controlled output path, limit or provider.

The file exposes only branded readonly read/close types and the declared
resource bag. The private nominal brand is a compile-time hint, defeated by a
cast; it is not a sealed runtime handle. Canonical input strings are safely
ASCII-escaped inside single-line comments. They bind canonical meaning rather
than original raw input bytes or authenticated generator/source identity.
Future shared source/build/CI closure and real guards remain #22032 work.

Tests use the pinned compiler on owned temporary sources: positive usage,
meaningful forbidden-operation/brand/readonly controls, a genuinely failing
compiler negative control, and erased JS containing only an empty module marker.
No generated JavaScript is executed. The output-size guard is defensive under
the admitted v1 fields; actual 64 KiB/+1 supplied-artifact tests do not claim a
complete valid maximum generated source. See [D21d](../../../specs/D21d-snapshot-read-type-artifacts.md)
and #22036. This partial formatter does not close #22032 or qualify a package.

## Actual shared inputs in the build

D21e adds a trusted test boundary for the two fixed shared catalog/schema files,
with bounded regular-file reads and strict syntax/constant correspondence
checks. This is not a general JSON Schema executor or a qualified native file
provider; concurrent ancestor/source mutation remains outside its cooperative
test-checkout checks. The Go build tool selects this package for those exact
raw paths and records them in existing cache/graph/plan metadata. Only owned
temporary files are mutated by the controls. Runtime guards, actual source/CI
identity qualification and F13 remain separate.

D21l additionally declares nine exact registry source/config/metadata files for
one fixed trusted compiler fixture, retaining the two catalog inputs. Their
complete eleven-path union participates in selection, fallback cache hashing
and graph/plan exports. The model keeps repository data and TypeScript lane
source in separate exact-origin rows; no directory or runtime grant is added.

The fixture acquires bounded ordinary files (64KiB each,512KiB aggregate), checks
actual package/lock/empty capabilities and matching development pins, compiles
an owned copy of the real registry and exercises only fixed memory/context
read/close controls. It executes compiled registry source, not generated guard
code or an arbitrary supplied program. Cooperative source checks are not hostile
filesystem confinement or authenticated source freezing. Parent generator
coverage measures its library, not child registry execution. D21k guard emission,
closed assembly/source/effect/origin adoption and qualification remain blocked.
See [D21l](../../../specs/D21l-registry-fixture-build-inputs.md) and #22050/#22051.

## Pure binding metadata

D21g adds `admitSnapshotReadBinding(manifestBytes, catalogBytes, bindingBytes)`.
It re-admits the original manifest/catalog and checks the closed D21f binding
format: exact declared resource label/read-only profile and positive limits no
greater than the catalog. The binding is 1..4,096 bytes, at most eight containers
and 256 values/object keys. Other document and generated-artifact bounds remain
unchanged. Unknown fields, broader operations, mismatched labels and malformed
native-byte/JSON inputs refuse with fixed diagnostics.

The frozen `binding-data` result contains resource/limit metadata and canonical
manifest/catalog/binding strings, with authorization and eligibility explicitly
`not-evaluated`. Binding canonicalization uses the specified field order; it
normalizes key order/whitespace/escaped labels and binds no raw-byte provenance.
The new `binding` DATA error identifies unsupported well-formed binding shapes;
syntax/byte/budget errors keep `input`, and catalog/manifest diagnostics retain
their precedence. A matching label does not select or authenticate a resource.

No parent record, issuer token, runtime handle, provider or verifier option is
accepted or produced. Parent allocation, sealing and actual lifecycle remain
#22033 implementation work; executable guards and compiled closure remain
#22032. The syntax-budget tests use valid JSON that is not a maximum valid
binding schema; existing test files and generated type outputs stay unchanged.
See [D21g](../../../specs/D21g-snapshot-binding-data-admission.md),
[D21f](../../../specs/D21f-sealed-snapshot-binding-contract.md) and #22039.
