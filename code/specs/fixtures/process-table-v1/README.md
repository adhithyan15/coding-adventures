# HOS04a Process Table Fixture v1

This is the first public `process-table-v1` corpus for
[HOS04a](../../HOS04a-process-table.md). It is a new reconstruction with a
new digest. The earlier private fixture was not recovered; this file does not
claim to reproduce or retain its bytes.

## Provenance and digest

The cases are derived directly from the public HOS04a v1 contract. Their
expected effects and snapshots are independently enumerated from the written
operations and table rules, not captured from a language implementation. The
Python package's external adapter checks the same portable JSON in the native
package's build only; package runtime code does not read this repository file.

```text
File: processes.json
SHA-256: f488fd6ad0b9f0bbe831460fcaf9cf627b68dfa9a369db1f0a5618f12d81c759
Schema: schema.json (JSON Schema Draft 2020-12)
```

The digest covers the exact UTF-8 bytes of `processes.json`, including its
final newline. Recompute it with `sha256sum processes.json` or
`Get-FileHash -Algorithm SHA256 processes.json`.

## Contents

- Seven operation histories with 37 total requests and a complete expected
  snapshot/effect or typed error after every request.
- Eleven invalid constructor configurations and twelve invalid snapshot seeds.
- A valid snapshot seed with `1.0`/`1e0` integral number spellings, canonical
  parsed snapshot, suffix transitions, and a restore-and-continue checkpoint.
- A valid near-limit snapshot whose next create would exceed the complete
  candidate snapshot node bound; it must return `E_LIMIT_EXCEEDED` and leave
  the snapshot unchanged.
- Explicit coverage for retained exit records, parent references, reset-only
  PID reuse, capacity vs PID exhaustion precedence, malformed vs
  well-formed-but-unknown identities, and terminal records.

The schema deliberately permits malformed request objects and invalid
snapshot values inside the negative-test arrays so implementations can prove
they reject them with the contract's stable error codes. The external adapter
also verifies case/step counts, IDs, exact expected keys, restore indexes,
and the digest declared above; schema validity alone is not a pass.
