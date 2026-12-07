# Deterministic ordering for Go capability analyzer findings

## Purpose

The Go capability analyzer must present a repeatable order for the ordinary findings it already detects. Repeating the same analysis over the same admitted source and validated offline type-export bundle must produce the same ordered detection, banned-construct, and violation lists, independent of Go map iteration and process lifetime.

This specification covers ordering and event identity only. It does not change which source forms are classified, capability grants, type-resolution policy, offline export validation, CLI exit codes, or the human-readable wording of any finding.

## Physical source identity

Each finding emitted by the existing analyzer carries an internal source-order key consisting of:

1. The source path normalized to slash-separated, package-relative form from the analyzer's existing relative filename key; normalize actual platform separators from that key before sorting.
2. The physical byte offset of the reported source use, obtained from the corresponding `token.File.Offset(pos)`.

The offset uses the original token file and is not a line number, `token.Pos` from a cross-file file set, or a `token.Position` line after `//line` adjustment. The key must not contain an absolute checkout, temporary, or test-root path. Existing displayed file, displayed line, evidence, kind, message text, and output format remain unchanged.

The event position is the AST use that the current detector reports: an import spec for an import-level event, the existing call/statement/selector/identifier for its current detector, the existing call or escaped argument node for a current typed-network event, and the existing import/call/selector/comment for a banned construct. When `coarseNetFinding` emits its existing single file-level wildcard for a file without a `net` import (display line 1), preserve that one event and anchor its order at file start (offset 0); do not invent an import or emit one event per candidate call. If it has a `net` import, use that existing import spec position. Classification must not infer a different helper origin or role to obtain an ordering key.

## Event identity and multiplicity

A capability event's semantic identity remains its existing `(Capability, Evidence)` pair. A banned-construct event's semantic identity remains its existing `(Construct, Kind)` pair. A capability emission is an exact duplicate only when physical path, physical byte offset, and both semantic fields agree. Dedupe may collapse that exact duplicate report of one AST use; it must retain distinct AST uses even when their displayed file, displayed line, capability, and evidence are otherwise identical.

The full physical-event ledger is the multiplicity oracle. On controls without a same-line identity collision, output multiplicity remains equal to the prior source-derived multiset. On a deliberate same-line collision fixture, retain each distinct ledger event and explicitly record any occurrence previously lost by line-key dedupe. Do not deduplicate banned constructs by line or otherwise add a new loss rule.

## Ordering

Production and test scopes remain separate. Within each scope:

- Detected capabilities sort by normalized relative path bytes, numeric physical byte offset, capability, then evidence.
- Disallowed banned constructs sort by normalized relative path bytes, numeric physical byte offset, canonical construct ID, then existing display kind.
- Combined CAP001/CAP002 violations sort by normalized relative path bytes, numeric physical byte offset, violation code, then semantic primary and semantic secondary. CAP001 uses capability then evidence; CAP002 uses canonical construct ID then display kind.

The compatibility flattened result concatenates the fully sorted production lists followed by the fully sorted test lists. Do not globally sort the flattened result in a way that erases scope ownership. The CLI continues to print production before tests and uses the existing message formatting.

## Non-goals

- Changing capability or banned-construct classification, exemptions, grant checks, network semantic precision, export-bundle handling, or scope admission.
- Changing private helper summaries or adding helper-origin, baseline-role, argument-role, or A1 proof-origin fields.
- Changing manifests, taxonomy, generated capability files, SDK scanning, dispatch, fallback behavior, CLI exit status, or human-readable finding text.
- Claiming whole A1 freshness or private-helper conformance from this ordering change.

## Conformance evidence

Tests use an independently written literal ledger of source events, including scope, physical path, physical byte offset, unchanged display fields, and semantic fields. The fixture spans multiple files, production and test scopes, granted and ungranted capabilities, non-network and ordinary typed-network findings, and CAP002 constructs. It includes two distinct same-line uses, plus a `//line` directive whose displayed line does not track physical offset order.

The oracle checks the scoped API, flattened API, and actual compiled public CLI. The same fixture is run in at least three fresh CLI processes and compared with the fixed ledger and with each other. A wrong-sort control must preserve the full candidate multiset and exit classification while failing exact order. A separate collapse-offset control must fail the same-line multiplicity check. These controls are deterministic; fuzzing is not part of acceptance.
