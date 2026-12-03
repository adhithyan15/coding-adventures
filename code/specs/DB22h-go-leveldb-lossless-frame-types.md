# DB22h — Decode a bounded LevelDB physical frame for compatibility replay

Extend Go `storage-leveldb-log-fragment` with a checked physical frame
decoder that accepts all type bytes after checking the frame checksum.
Retain the strict `Decode` contract without changing its error order,
owned payload, extent, or existing writer behavior. Reuse the same
block-relative extent calculation, type byte and masked checksum
logic for both entry points. Add `DecodeFrame(offset int64,
available []byte) (Fragment, int, error)`. The existing `Fragment.Type`
represents the raw byte, including values outside FULL through LAST.

Check the offset and complete physical frame extent first. Then
validate the masked CRC-32C over the exact raw type byte and declared
payload. Return the detached payload and exact frame width only
after a matching checksum. On failure return a zero fragment, zero
width and the exact existing extent or checksum error. Do not scan
the observation for another header. The strict `Decode` continues
to reject unrecognized type bytes before comparing the CRC.

The LevelDB 1.23 reader checks CRC before classifying a non-reserved
record's raw type. A valid unknown type advances by its exact frame,
whereas a CRC error discards the rest of that observed block. Keep
that policy, and the special type-zero length-zero preallocation
slot, out of the raw decoder. A later block replay boundary will
qualify those actions using the exact observed offset and length.

Use independent Castagnoli wire construction across all 256 types,
varied block offsets, empty and nonempty payloads, follow-on frames,
and every checksum and near-boundary shape. Explicitly check
the old strict type-before-checksum behavior and the new raw-frame
result on identical bytes. Preserve detached payload ownership and
stable zero results on refusal. Run both recipes, race, vet, guided
checks, mutation controls, i386 execution, Windows compilation and
the exact consumer graph.

[LevelDB 1.23 reader](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/db/log_reader.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
