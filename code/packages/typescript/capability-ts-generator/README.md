# Capability TypeScript Generator — catalog DATA receiver

This first D21c slice admits bounded operation-catalog and schema-v1 requirement
bytes. It emits frozen data with authorization/eligibility `not-evaluated`.
Executable generation, drift/closure checking, sealed bindings and providers
are not implemented here. No package is qualified for publication.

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

Inputs are genuine ordinary-buffer Uint8Array data, copied after the 16 KiB cap.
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
