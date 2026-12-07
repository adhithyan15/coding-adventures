# DB22v — Format and parse a bounded LevelDB CURRENT pointer

Add Go `storage-leveldb-current-pointer` above the qualified
LevelDB basename codec. `Encode(number uint64) ([]byte, error)`
returns the canonical descriptor basename followed by exactly one
ASCII newline. The descriptor number must be positive. Return
detached bytes. No path lookup or file I/O occurs in this package.

`Decode(input []byte) (Pointer, error)` returns an owned basename
and its exact uint64 descriptor number. Pointer contains
`Name string` and `Number uint64`. Export MaxPointerBytes as 64 and admit at most that many bytes
including the newline. Check the byte cap before validating
the final newline, then require the entire preceding content
to parse as one descriptor basename with a positive number.
Preserve the exact accepted spelling, including leading zero
digits, because it identifies the existing file. Reject extra
newlines, separators, NULs, directory components, whitespace,
non-descriptor types and numeric overflow. Return a zero
Pointer on any refusal with ErrTooLarge for a cap refusal,
ErrMalformed for invalid pointer syntax and
ErrInvalidDescriptorNumber for zero. Encode also uses
ErrInvalidDescriptorNumber for zero.

The pinned LevelDB writer produces the same canonical bytes.
The checked reader qualifies a bounded descriptor basename
before opening a file. The existing basename parser qualifies
numeric and variant vocabulary. File read sizing, opening the
named manifest and atomically replacing CURRENT follow in
separate slices.

Compare against actual LevelDB writer output across decimal
and uint64 boundaries. Verify exact spelling preservation,
maximal admitted 64-byte input, one-byte-over precedence, absent
and additional newlines, detached string ownership and typed
invalid-target cases. Use both recipes, race, vet, guided
inputs, named controls, actual i386, Windows compilation and
the exact dependency plan.

[LevelDB CURRENT writer](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/db/filename.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
