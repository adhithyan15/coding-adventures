# FTL read faults

This package composes current logical-to-physical ownership with in-service
physical block read failures. It keeps ownership and media health separate:
the page map continues to identify a value even when its current physical
owner cannot be read.

`Read` first requires a configured fault profile and matching erase-block
geometry. It then looks up the logical page. An unmapped page returns
`nil, false, nil`. A mapped page in a failed block returns
`UnavailableOwner`, which records both logical and physical addresses and
unwraps to `nand-in-service-read-faults.ErrBlockUnavailable`. A healthy page
returns the detached bytes from the relocation device.

`ReportBlock` uses the relocation device's current metadata inventory to list
the logical owners of an unavailable block. It returns a zero report for a
healthy block, and an unavailable report with an empty owner slice when the
failed block currently owns no logical values. Geometry/profile checks precede
the signed block address check. Reports are detached and do not inspect page
payloads.

The adapter rechecks current ownership on every call. A failed replacement
leaves the original owner in place. Once media publication succeeds, including
when acknowledgement is lost, reads follow the new owner and no longer consult
the old failed block.

```go
data, present, err := ftlreadfaults.Read(device, faults, logical)
var owner ftlreadfaults.UnavailableOwner
if errors.As(err, &owner) {
    fmt.Printf("logical %d is at unavailable physical page %d\n", owner.Logical, owner.Physical)
}
```

Run `sh BUILD` for native coverage, race and vet checks. The tests compare
bounded and seeded command histories with an independent owner/media model,
including failure before and after replacement publication.

The bounded table checks all four fault masks for a two-block device against
five write cuts. The seeded model runs 256 histories of 48 mark, write and
read commands and checks every logical address after each command. A 20-second
coverage-guided run completed 306,881 executions. Native statement coverage
was 95%. Both the Unix and Windows command lists were exercised on Linux. The
test suite also passed under QEMU for Linux/386, and a Windows/amd64 test binary
cross-compiled. Windows-native execution was not available in this environment.

The mutation runner uses disposable copies and requires these four named tests
to fail: stale physical binding, missing unavailable-block guard, wrong error
identity, and dropped detached read bytes.

DB05d2c5 also checks each block report against the independent ownership
model, then verifies every reported pair against the public typed `Read`
failure. Tests cover all four fault masks with each write cut, empty and
healthy blocks, lost acknowledgement after publication, retained earlier
device/profile values, and signed-boundary precedence.

The seeded suite checks 256 histories of 48 mark, write and read operations,
comparing each block report after every state transition. A coverage-guided
history run completed 100,000 inputs. Native BUILD passed with
92.7% package statement coverage, race and vet. The Windows command list also
passed on Linux, Linux/386 report tests executed under QEMU, and Windows/amd64
test compilation passed. All eight clean-controlled mutation witnesses were
killed.

`PrepareLoss` captures an unavailable current owner together with its private
publication identity. `ValidateLoss` rejects stale identities before checking
whether the current block remains unavailable. These metadata-only checks
distinguish same-coordinate publications, including same-byte reuse after an
erase, while retained values keep validating when their owner is unchanged.
The bounded, seeded, and fuzzed histories exercise preparation and validation
after each modeled command. Native BUILD passes with 92.4% statement coverage,
race and vet. Four additional clean-controlled claim mutations are killed.

`ApplyLoss` first validates the exact device, fault profile, and sealed owner
claim, then invalidates that mapping in the returned device value. Refusals
preserve the input device and profile. Success leaves the media bytes,
program marker, and erase progress unchanged, marks the old page stale, and
leaves unrelated owners current. Every modeled unavailable owner is also
applied against a copy and checked against the complete reference state. Tests
cover readable and stale claims, retries, equal-coordinate replacement,
partial and media-ready write/copy cuts, active evacuation, and zero erase
budget. BUILD passed with 92.8% statement coverage, race and vet; the owner
history fuzzer completed 100,000 inputs, and all 15 clean-controlled mutation
witnesses were killed.
