# DB12d6b — Publish evidence for a damaged acknowledged commit

A torn commit page and modeled corruption of an acknowledged commit can leave the same WAL bytes. Recovery needs durable evidence outside the affected page.

[WAL records](DB12a-go-wal-record.md) · [WAL page slots](DB12b1-go-wal-page-slot.md) · [WAL append](DB12b3-go-wal-append.md) · [checkpoint publication](DB12d2e-go-wal-checkpoint-publication.md) · [checkpointed reopen](DB12d5-go-wal-reopen.md) · [512-sector split integration](DB06b2d4-go-bplus-sparse-hdd-integration.md) · [ambiguity audit](DB12d6a-go-wal-tail-ambiguity-audit.md)

## Two distinct recovery decisions

A **commit witness** can prove that a particular commit append was acknowledged before an adjacent record was written. It can support reconstruction of one damaged commit page when the witness survives. Safe truncation independently requires a durable publication frontier.

A **durable frontier** records the highest acknowledged commit rank in an explicit checkpoint epoch. It can distinguish the acknowledged prefix from later persisted but unpublished bytes. Safe truncation depends on this frontier and on a writer rule that data application never starts before the frontier advance is durable.

D6b specifies the optional append-only commit witness and preserves valid Commit replay semantics. DB12d6c qualifies a mirrored epoch frontier for safe suffix truncation.

## D6b: optional append-only commit witness

### Record contract

The opt-in witness codec owns payload kind 4, `CommitPublication`. It
uses a 28-byte WAL payload inside a 44-byte DBRF version-1 frame. Its
Go value holds the witness rank, transaction ID and the adjacent
commit rank. The legacy record and slot APIs keep their current kind
set, framing, public types and exact refusals.
The fields are:

- `Kind` identifies a `CommitPublication`.
- `LSN` stores the witness record's own contiguous WAL rank.
- `TxID` identifies the transaction being published.
- `CommitLSN` stores the immediately preceding rank, `LSN - 1`.
- The payload ends with the commit rank and carries no page image.

Preserve all current record encodings and decoded values for Begin, Redo and Commit. Keep the portable identifier ceiling. Encode and decode follow the field order in [the witness codec contract](DB12d6b1-go-wal-commit-witness-codec.md). They preserve the exact DBRF error and check the rank bounds, transaction ID and adjacent commit rank.

### Writer order and capacity

For a transaction, order effects as follows:

1. Append and acknowledge Begin and redo pages under the current rules.
2. Append `CommitTransaction` and wait for its successful flush acknowledgement.
3. Append the matching `CommitPublication` in the next WAL page and wait for its flush acknowledgement.
4. Only then start data-page writes. Preserve the existing data order and first lower error.

Before the first Begin effect, reserve the entire known sequence: Begin, all planned redo pages, Commit, and its adjacent publication record. If the contiguous vacant suffix cannot hold every record, return the existing capacity refusal with no write or flush. A failed or lost-ack publication write does not authorize a data effect.

A fully valid Commit remains sufficient for replay of its transaction. A damaged suffix still triggers a refusal. A surviving witness is evidence for the narrow malformed page case below.

### Narrow recovery case

Add an opt-in recovery entry point; keep the current `Reopen` result and damaged-tail refusal unchanged. The new path may synthesize an in-memory Commit only when all of these conditions hold:

- exactly one WAL slot at rank `c` is nonzero and fails the existing slot/frame decoder as damaged;
- the complete valid prefix before `c` contains exactly one active transaction with transaction ID `t`;
- slot `c+1` contains a valid `CommitPublication` with `LSN = c+1`, `CommitLSN = c`, and `TxID = t`;
- every later occupied page is a valid contiguous record, and there is no second damaged page;
- the opt-in grammar admits the complete physical sequence, then preflights all effects with the synthesized `Commit{LSN:c, TxID:t}` before any data write.

The publication record is written only after the Commit append returned acknowledged. Under the admitted single-fault model, its valid CRC-framed bytes are therefore independent evidence for that missing commit page. Synthesize the commit in memory and preserve the original WAL bytes. Capture reads the complete reservation. Physical ranks include witness slots. Prove the handoff from the admitted physical stream to redo planning, preserving original ranks in receipts and leaving witness records out of data effects.

A publication marker following an **all-zero** page is not proof of a torn Commit. The slot decoder classifies all-zero as vacancy, so a vacant rank followed by an occupied marker remains the existing occupied-after-vacancy refusal. Retain that typed refusal with zero writes/flushes; do not synthesize. Likewise, do not replace a CRC-valid page from a marker. A CRC-valid wrong Commit, Begin, Redo, or other record at rank `c` is not a damaged page and must not be overwritten by a synthesized Commit. If its kind or TxID conflicts with the publication, return a typed marker/grammar refusal.

If the publication marker is absent, erased, all-zero, malformed, CRC-damaged, non-adjacent, or names a different TxID/rank, preserve the existing damaged-tail or lower typed refusal and perform no writes or flushes. A damaged non-commit page is never reconstructed. These rules explicitly exclude marker loss or corruption from the admitted recovery fault domain.

### D6b consistency table

| Observation | Decision | Writes/flushes |
| --- | --- | --- |
| Valid legacy WAL ending in an ordinary Commit | Existing recovery; marker optional | Existing behavior |
| One damaged nonzero Commit slot followed by matching valid publication and otherwise valid sequence | Synthesize Commit in memory, then ordinary redo preflight | Redo only after full preflight |
| All-zero slot followed by publication | Vacancy/occupied-after-vacancy refusal | None |
| CRC-valid replacement at Commit rank | Do not synthesize or replace it; require exact grammar/matching publication | None on mismatch |
| Damaged Commit with absent, erased, malformed, CRC-bad, or mismatched publication | Existing damaged-tail or exact lower refusal | None |
| Damaged Begin/Redo, two damaged slots, malformed suffix, or invalid transaction prefix | Typed refusal | None |
| Valid Commit plus damaged publication suffix | Preserve existing damaged-suffix refusal; no truncation in D6b | None |

### D6b implementation stages

1. **Pure witness codec.** Add the independent fixed-frame codec and finite field and byte oracle. Verify exact legacy decoder behavior. [Codec spec](DB12d6b1-go-wal-commit-witness-codec.md)
2. **Opt-in writer capacity/order.** Add a separately named writer entry point that preflights the complete transaction record count, appends Commit then Publication with exact receipts, and gates data writes on publication acknowledgement. Existing writer APIs and their byte behavior remain unchanged until explicitly opted in. Test page-capacity boundaries, every commit/publication write prefix, each flush refusal, physically complete lost acknowledgements, and zero data effects before acknowledged publication.
3. **Opt-in recovery grammar and real cuts.** First qualify a pure persisted slot classifier and witness admission. Then run the whole-reservation scanner through a separate recovery entry point. Exercise the synthesis case, table refusals and physical cuts. Preserve the current legacy reopen contract.

### Independent D6b oracle

Use the detached 512 × 8-byte HDD model, 16 WAL slots beginning at block 11, 14 sectors per slot, existing data layout and Ready checkpoint. Keep CRC, page-prefix, record grammar, and the oracle's acknowledgement state separate from production encoders/scanners.

Start with the fixture's seven legacy WAL slots and opt in for the final split. In the torn history, cut the sixth WAL barrier at sector index 2 after exactly three bytes of the next sector; do not write a publication. In the acknowledged history, acknowledge Commit at barrier six, acknowledge its publication at barrier seven, and stop before the first data write. Replace only Commit slot 12 in a detached copy with the torn history's bytes. At slot 13, the torn history has a vacant slot and the acknowledged history retains the publication. The legacy reopen must still refuse both ambiguous images without effects. The opt-in reopen refuses the torn image and reconstructs/replays only the acknowledged image. The uncorrupted acknowledged image remains a positive control.

Cross all prefixes of Commit and Publication page writes, plus barrier-before, barrier-after, and lost acknowledgement. For every refusal compare all 512 sectors before/after and require zero writes/flushes. For recovery success compare every sector to the independent redo image and reopen twice. Include an all-zero Commit page with a valid following marker, a CRC-valid replacement Commit, an erased/corrupt/mismatched marker, and a valid Commit followed by a damaged marker.

Clean mutation controls must fail the named witness when (a) the opt-in recovery begins data redo before full record preflight or (b) the recovery synthesizes a Commit without requiring the exact adjacent valid marker. Preserve every existing D4 cut, mutation and legacy reopen test.

## Separate prioritized design: DB12d6c safe suffix truncation

A later item must add an **explicit, versioned, epoch-qualified mirrored frontier** before recovery may discard or overwrite unpublished bytes. The frontier record should contain format version, checkpoint epoch, monotone frontier generation, and `LastAcknowledgedCommitLSN`, with a checksum and a publication guard. Maintain two disjoint banks with two copies each. Selection requires an exact matching bank. Refuse equal-generation conflicts, wrong epochs, missing banks and inconsistent checkpoint boundaries before touching the WAL. The banked design preserves an acknowledged rank under the specified one-copy fault model and retains an intact bank through an ordinary torn publication.

The frontier means that all committed transactions through its LSN were published before data writes began. Recovery may consider only a suffix strictly greater than the frontier unpublished. If a slot at or below the frontier is damaged, vacant, or inconsistent with the declared prefix, recovery must refuse without effects. If one malformed/torn suffix begins at `frontier+1`, all earlier records validate, the matching epoch is Ready, and no other fault exists, recovery may discard only that suffix after full preflight by zeroing pages in physical order and flushing. A crash during zeroing is retried from the same durable frontier; it must not erase an acknowledged page. Checkpoint reset must first durably publish Resetting, clear the WAL, write a baseline frontier for the new epoch, and only then publish Ready. A restart with Resetting repeats that order. No WAL slot is reused before the new Ready record and baseline frontier are both durable.

The opt-in writer appends and acknowledges the full transaction including Commit. It durably publishes one complete frontier bank before starting the second. Both banks must agree before it acknowledges or begins data writes. Recoveries validate the selected bank against the WAL and durably reconcile both banks before replay or clearing. Preserve every acknowledged frontier rank across retries, reset epochs and slot reuse. The bank selection contract records the cut that ruled out the three-copy writer.

A guard value alone cannot prove that a newer frame was staged. Consider an
old frontier and a new frontier whose final guard has changed to the staged
value. The resulting bytes can equal a legitimate cut before publishing that
guard. The mirror protocol must supply independent authority in its admitted
corruption model, or refuse that ambiguous state before discarding any WAL
page. Model both histories with identical inputs to the selector before choosing
the mirror implementation. The frontier frame
only establishes format validity.

The DB12d6c independent oracle must cross each WAL write prefix, each frontier copy and durability barrier, lost acknowledgements, data-page cuts, checkpoint Resetting/clear/baseline/Ready cuts, and repeated reopen. Include the D6a indistinguishable pair, CRC-valid replacements, all-zero pages, one-sided frontier corruption/erasure, wrong epoch, stale generation, equal-generation conflict, and corruption at/below versus above the frontier. Its negative controls must detect (1) truncation at or below an acknowledged frontier and (2) data application before new frontier publication. The oracle must assert unchanged whole-device bytes on every refusal and exact prior frontier selection on every interrupted update.
