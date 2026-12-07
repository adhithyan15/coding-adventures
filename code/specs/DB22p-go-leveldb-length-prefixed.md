# DB22p — Read bounded LevelDB length-prefixed fields

Add Go `storage-leveldb-length-prefixed` above the checked
LevelDB manifest varint package. `Read(input []byte, maxBytes
uint32) (field []byte, consumed int, err error)` reads one
varint32 length and the exact following bytes. Return the sum
of the prefix and field lengths as consumed. Leave trailing
input for the caller. The shared compatible varint decoder
retains LevelDB 1.23's handling of non-minimal encodings and
terminal bits above the 32-bit result width.

Check the declared length against maxBytes and the remaining
input before converting it to int or slicing. Accept equality
at the limit. A zero limit admits empty fields. Report
`ErrFieldTooLarge` before testing availability when the
declared length exceeds the limit. Report `ErrShortPayload`
when the length is permitted but its payload is incomplete.
Propagate the original varint truncation or width error.
Every refusal returns a nil field and zero consumed bytes.

Return an allocation-free, exact-capacity read-only borrow from
input on success. The caller keeps the underlying input stable
while using the field and clones it at an ownership boundary.
The reader never writes to the input and retains no reference
after returning. Keep VersionEdit tags, key validation, and
encoding separate.

Compare unbounded admission, consumed lengths and exact field
bytes with pinned native LevelDB 1.23 on small payloads, zero
fields, non-minimal lengths, terminal overflow and truncation.
Independently check resource limits, precedence, max-width
lengths on actual i386, aliasing and cap isolation, trailing
bytes, allocation-free reads and unchanged caller bytes.
Run both recipes, race, vet, guided fuzz, named controls,
Windows compilation and the exact dependency plan.

[LevelDB 1.23 length-prefixed slice](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/util/coding.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
