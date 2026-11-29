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
SHA-256: 532dccf9f9e9e7bbafaef53d2feedd59b8368d6711dc0281f8eb3dbdac2f5b2d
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
- A bounded `exit-result-null-array` recipe that an external adapter expands
  into the ordinary 99,999-node snapshot. Its next create would produce a
  100,004-node candidate; it must return `E_LIMIT_EXCEEDED` and leave the
  expanded snapshot unchanged. The recipe is capped and validated before the
  adapter allocates the array; no generated snapshot is checked in.
- Explicit coverage for retained exit records, parent references, reset-only
  PID reuse, capacity vs PID exhaustion precedence, malformed vs
  well-formed-but-unknown identities, and terminal records.

The schema deliberately permits malformed request objects and invalid
snapshot values inside the negative-test arrays so implementations can prove
they reject them with the contract's stable error codes. The external adapter
also verifies case/step counts, IDs, exact expected keys, restore indexes,
and the digest declared above. The node-bound recipe is fixture syntax only:
the adapter expands it into an ordinary `from_snapshot` input before invoking
the native implementation. Schema validity alone is not a pass.
