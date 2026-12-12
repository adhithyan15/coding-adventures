# DB05e2a — Publish one flash mapping record on an isolated NAND page

Compose the durable flash mapping record codec with the admitted
ascending-prefix program-cut model. This slice uses one exact 53-byte
metadata page per record. Bytes `0..<52` store the exact encoded record.
Byte 52 is zero when written and `0xff` when erased. Persisting the
terminal zero establishes that all 52 preceding bytes were written
under this model's ascending byte order. [Record format](DB05e1-ftl-mapping-record-codec.md) · [NAND program cuts](DB04b-nand-page-program-cuts.md)

## Pure API and page classification

Add a Go `ftl-mapping-record-page` package. `Program` accepts an exact
`nandpageprogramcuts.PageState`, a `ftl-mapping-record.Record`, and a
`nandpageprogramcuts.Cut`. It validates and encodes the record, appends
the terminal zero, and runs the lower program operation at size 53.
Return a zero `nandpageprogramcuts.Outcome` with any typed codec or
page-operation refusal.
The successor page follows the lower operation's ownership semantics.
The caller's acknowledgement comes from the lower outcome.

`Inspect` accepts one `PageState` and returns the decoded record, a
`SlotState`, or a typed refusal. Validate its exact byte length and the
all-ones invariant for a clear program marker before classifying. A
clear program marker with all `0xff` bytes reports `Erased`. A set marker
with final byte `0xff` reports `Spent`. Both return a zero record. A set
marker with final byte zero validates the exact codec and reports
`Committed` with the decoded record. For any other terminal byte,
return `ErrCommitMarker` with zero results. Reuse the lower invalid
page state error for malformed length or clear-marker contents.

| Program cut | Reopened slot | Caller acknowledgement |
|---|---|---|
| Before acceptance | `Erased` | Absent |
| Strict prefix of length 0 through 52 | `Spent` | Absent |
| After media completion, before response | `Committed` | Absent |
| Complete | `Committed` | Present |

A reopened committed slot can be observed repeatedly. Replaying its
sequence exactly once belongs to DB05e3. A spent slot retains its
program marker and requires a later erase before reprogramming.

## Verification

Exhaust all 56 valid cut outcomes per example and verify bytes,
acknowledgements, inspection classifications, typed errors, input
ownership, and reprogram refusals for both spent and committed slots.
Check the two codec kinds, malformed complete pages, incorrect terminal
bytes, CRC errors behind a committed marker, byte-identical record
prefixes and caller mutations. Exercise arbitrary page input and
page/cut histories with fixed fuzz campaigns and independently computed
outcomes. Confirm that premature marker writes, premature visibility,
and acknowledging after media completion without a reply each fail a
named test. Run both command lists, race, vet and both architecture
checks.

Publish sequence 406 with zero addresses, erase count and prior
publication has terminal CRC byte `0xff`.

```text
46544c4d0101000096010000000000000000000000000000000000000000000000000000000000000000000000000000155062ff
```

A 51-byte physical prefix therefore already contains this entire valid
52-byte frame after the erased byte is read. Its metadata slot still
reports `Spent` because the terminal zero has yet to reach the page.

This contract assumes an isolated erased page and the admitted prefix
program model. DB05e2b will qualify device geometry, protected metadata
placement, block erase progress and unreadable media before these
observations enter recovery.

## Lower-layer preflight

The exact program-cut runtime at SHA-256
`6b50bea50d6c28f40452d5316c419f2fa1e2886c15e56780aa49e1f4a8221a4d`
matched all 168 transitions across the two reference codec records and
the prefix witness. The direct check compared detached bytes, program
markers, caller acknowledgement, and reprogram refusals. The terminal
byte stayed erased on every strict prefix.

## Go verification

The independent cross-package client checked all 56 cuts for each of
2,265 records, for 126,840 exact transitions. It compared the complete
bytes, input ownership, marker, acknowledgement, reopened record, and
reprogram refusal. The independent records include both codec kinds,
edge values, seeded examples and the CRC-valid strict prefix witness.
The runtime SHA-256 is
`6efd2438549c52402495eb1f2454a37e94fe1fb0d51f3f01b0d88dba2177cd7e`.

Native tests ran 8,192 seeded commands with 662 successful operations.
Both command lists passed on Linux with 100% statement coverage, race
and vet. Raw page and command history campaigns passed 100,000 inputs
each. All three clean-controlled mutation assertions failed only on
their modified versions. Linux/386 tests passed in QEMU and the
Windows/amd64 test binary compiled. Native Windows execution remains
pending.

The emitted Linux recipe passed from a clean path with spaces. The
5,966-package graph and its 5,965 recipes add the one new package
with exactly the two admitted codec and NAND program dependencies.
