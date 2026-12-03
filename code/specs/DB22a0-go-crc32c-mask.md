# DB22a0 — Reuse the LevelDB CRC-32C storage mask

Add `Mask` and `Unmask` of a uint32 checksum to Go
`storage-crc32c`. The transform is the storage representation in
LevelDB 1.23. Mask rotates left by 17 bits then adds hexadecimal
A282EAD8 modulo 2^32. Unmask subtracts the same constant modulo
2^32 then rotates right by 17 bits. These are value transforms
that compose with Checksum and its continuation API.

Qualify both round trips and independently calculated constants
across arithmetic wrap, single bits, fixed patterns and seeded
32-bit inputs. Compare checksum continuations with the standard
Castagnoli implementation. Reuse the bounded native, race,
guided, mutation, i386, Windows compile and exact graph checks.
A separate integration slice will make the SST trailer call the
shared transform, and the manifest log fragment codec will use it.

[LevelDB 1.23 CRC storage transform](https://github.com/google/leveldb/blob/1.23/util/crc32c.h)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
