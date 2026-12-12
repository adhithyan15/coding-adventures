# DB05e3a — Admit one durable mapping record in sequence

Define the first pure replay rule for a durable mapping stream. A new
stream starts at sequence one. Each subsequent admitted record advances
the cursor by one. The cursor permits the exact last record to be
observed again after an interrupted recovery or lost acknowledgement.
[Durable frame codec](DB05e1-ftl-mapping-record-codec.md) · [Metadata slot reader](DB05e2b1-ftl-metadata-slot-reader.md)

Use an immutable Go cursor holding one accepted scalar record and an
observation of whether the stream is empty. First validate the incoming
record with the admitted codec. Then compare its sequence against the
cursor. Accept the next sequence exactly once. The exact last record
returns a duplicate outcome with the same cursor. Any different record
at that last sequence returns a typed conflict. Older records and
forward gaps have distinct typed refusals. All refusals return the
original cursor and a zero outcome.

Preserve the distinction between accepting a durable record and
applying its contents to a map. Later composition will validate each
publication or loss against the current owner and advance only after
the contents can be applied. Data-page validity, erase generation,
metadata slot order and checkpoint restoration have separate admission
contracts.

Verify exhaustive short histories with zero, next, duplicate,
conflicting, older and skipped ranks. Include equal bytes at different
sequences, different kinds at the same sequence, maximum ranks,
retained predecessor cursors and replay interruption. Use a small
independent sequence model, exact typed outcomes, fixed fuzz budgets,
clean mutation controls, both build commands and architecture checks.

## Go verification

The independent replay matched 501,613 decisions including 36,483
accepted records, 16,121 exact retries, and 449,009 typed refusals.
It checked retained cursors across nine bounded sequence steps and
1,000 seeded histories. The native suite checked the maximum `uint64`
sequence and its retry and older-record behavior. Runtime SHA-256 is
`1ba98ba55ee683c7747d7c166b1d18fbd629630f846e5fb53114fa180d47baf6`.

Both command lists passed on Linux with 100% statement coverage, race,
and vet. The history fuzzer completed 100,000 inputs. All four mutations
failed at their designated assertions after the clean control passed.
Linux/386 ran in QEMU and a Windows/amd64 test binary compiled. Native
Windows execution remains pending.

The emitted recipe passed in a clean path with spaces. The sole graph
addition depends on the admitted mapping-record codec on all three
operating systems. All 5,974 prior packages and 5,973 Linux recipes
matched the earlier export.
