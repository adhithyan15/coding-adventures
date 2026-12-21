# DB22 — Frame bounded temporary-run event transcripts

1. **Boundary.** `storage-lsm-run-intent-codec` encodes and decodes one
   complete, bounded transcript of typed events used by
   `storage-lsm-run-intent-replay`. It has no filesystem, Store, journal,
   append, sync, directory lease, engine, clock, or ambient dependency. It
   grants no cleanup authority and does not change the engine WAL cap. The
   envelope is a pure value format; checksum success is not proof of source,
   persistence, or physical run identity.

2. **Audited framing contracts.** Existing `storage-record-frame` DBRF v1
   uses a 12-byte header (`DBRF`, version byte 1, three zero reserved bytes,
   little-endian uint32 payload length), opaque payload, and a four-byte
   little-endian CRC-32C over header and payload. Its decoder accepts exactly
   one complete frame, rejects trailing bytes, and returns an owned payload
   only after outer size, magic, version, reserved, exact length, and checksum
   checks. The frame limit is 65,536 bytes, the envelope overhead is 16 bytes,
   and its maximum payload is 65,520 bytes. DBRF is reused as the sole outer
   integrity frame; this protocol defines no new checksum or outer framing.

   Typed DBRF consumers include `storage-wal-record`,
   `storage-wal-checkpoint-record`, `storage-wal-frontier-record`, and
   `storage-wal-commit-witness`. They put fixed fields, little-endian
   integers, and reserved zeros in the payload, then validate those semantics
   separately from the outer checksum. `storage-wal-page-slot` adds a fixed
   page envelope with a length and zero padding; `storage-wal-scan` adds
   contiguous LSN and tail rules; `storage-wal-append` reports write and
   barrier acknowledgment separately. LevelDB log fragments use their own
   32 KiB blocks and seven-byte headers; logical replay checks and assembles
   those physical fragments. None is an appendable temporary-run event
   journal. The run codec uses one whole-transcript DBRF envelope, not LevelDB
   log fragmentation or the page-slot WAL protocol.

3. **Whole-transcript limit.** The inner payload begins with a 16-byte
   header and contains zero or more fixed 32-byte event records. The DBRF
   payload ceiling therefore permits at most
   `floor((65,520 - 16) / 32) = 2,047` events. The largest legal envelope is
   `16 + 16 + 2,047 * 32 = 65,536` bytes, exactly DBRF's outer frame maximum. This
   value is a complete-transcript format limit, not an appendable journal
   chunk size. Durable append, chunking, multi-frame order, and crash-safe
   replacement remain separate contracts.

4. **Inner payload layout.** All integers are little-endian.

   | Payload offset | Width | Field | Canonical values |
   | --- | ---: | --- | --- |
   | 0 | 4 | Inner magic | ASCII `DBRI` |
   | 4 | 2 | Schema version | uint16 value 1 |
   | 6 | 2 | Reserved | zero |
   | 8 | 4 | Event count | uint32, 0 through 2,047 |
   | 12 | 4 | Reserved | zero |
   | 16 + 32n | 1 | Phase | 1 Intent, 2 Result, 3 FinalizeUnknown |
   | 17 + 32n | 1 | Operation kind | 1 Create, 2 Cleanup |
   | 18 + 32n | 1 | Outcome | 0 Unknown, 1 Created, 2 NoEffect, 3 Acknowledged, 4 Refused, 5 Uncertain |
   | 19 + 32n | 1 | Reserved | zero |
   | 20 + 32n | 8 | Namespace token | nonzero uint64 |
   | 28 + 32n | 8 | Store-local run ID | nonzero uint64 |
   | 36 + 32n | 8 | Operation ID | nonzero uint64 |
   | 44 + 32n | 4 | Reserved | zero |

   The payload length must equal exactly `16 + 32 * EventCount`; no padding or
   extra payload bytes are accepted. Intent and FinalizeUnknown records require
   outcome zero. Create Result records allow only Unknown, Created, or NoEffect.
   Cleanup Result records allow only Unknown, Acknowledged, Refused, or
   Uncertain. Unknown is an explicit conservative result classification; an
   absent record is never synthesized as NoEffect. Unknown phase, kind, or
   outcome values, nonzero reserved fields, zero identity fields, and inner
   versions other than one are refused. `DBRI` is a type discriminator for
   this payload family, not an authentication tag.

5. **API and semantic separation.** `EncodeTranscript(events, limits)` returns
   one owned DBRF frame. `DecodeTranscript(frame, limits)` returns detached
   typed event values. Both require the input slice to remain stable during
   the call. They check per-event wire shape, canonical scalar ranges, and
   limits, but do not decide contiguous operation IDs, pair intents with
   results, resolve pending tails, or produce ownership observations. The
   caller separately passes decoded events to `storage-lsm-run-intent-replay`.
   A valid CRC proves only that the frame matches its stored checksum; event
   semantics still require replay admission. Wire decoding rejects an
   inappropriate or out-of-range outcome byte as malformed canonical input;
   the typed replay API can conservatively normalize a caller-supplied
   noncanonical result value to Unknown/Uncertain. The wire codec does not
   silently rewrite invalid bytes into a different canonical event.

6. **Resource bounds and allocation order.** `Limits.MaxBytes` bounds the
   complete encoded frame length, including DBRF overhead. `MaxEvents` bounds
   inner records; `MaxOperations` bounds Intent records. Each is a strict cap,
   and zero is valid. Format limits also cap bytes at 65,536 and events at
   2,047. Encode checks count and checked total encoded size before allocating
   payload or output buffers. Decode checks the caller-supplied frame byte cap
   before calling DBRF, whose own frame cap prevents oversized payload copies.
   After outer validation, Decode checks inner version, reserved bytes,
   count, exact payload length, event cap, and the number of intents before
   allocating the returned event slice. No allocation is sized from an
   unchecked header count. Parse and validation work is linear in the admitted
   frame bytes and event count; returned event storage is O(EventCount).

7. **Refusal and exact consumption.** Encode refusal returns nil bytes; Decode
   refusal returns nil events. No valid prefix is exposed if a later event is
   malformed. Empty transcript is an eight-byte inner header inside a valid
   32-byte DBRF frame; an empty byte slice is not a transcript. A truncated
   outer header/frame, a DBRF length mismatch, bad outer magic/version/reserved
   bytes, checksum mismatch, wrong inner version, inner count/length mismatch,
   wrong inner magic, trailing bytes, cap excess, or malformed event refuses
   the whole call.
   Outer DBRF failures preserve the lower DBRF error identity; inner format
   and budget failures use stable codec errors. A full CRC-valid transcript
   ending after Intent is valid wire data and remains a pending tail for
   semantic replay. A torn/incomplete event is a codec refusal, never
   NoEffect, completed intent, or deletion permission.

8. **Validation and dependency closure.** Tests use independent fixed byte
   vectors and a standard-library Castagnoli CRC oracle, round-trip valid
   events, check every truncation prefix, reject a valid same-width DBRF payload
   from another typed consumer (such as `DBWF`), and mutate `DBRI` to a same-
   length wrong tag while recomputing the outer CRC. Tests also mutate
   version/count/reserved/identity and outcome fields, verify exact consumption
   and whole-call atomic refusal, and fuzz within bounded byte/event limits.
   Mutation controls must kill
   checksum omission, trailing-byte admission, unchecked allocation/count, and
   semantic-field acceptance errors. The package's direct runtime dependencies
   are `storage-record-frame` and `storage-lsm-run-intent-replay`; the local Go
   module closure also includes `storage-crc32c` and
   `storage-lsm-run-ownership-model`.

9. **Not qualified here.** Durable append and sync receipts, atomic journal
   replacement, crash persistence, directory binding, bounded on-disk
   inventory, host cleanup, and engine adoption remain separate work. CRC-32C
   detects accidental corruption; it is not authentication or a proof of
   provenance.
