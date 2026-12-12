# DB21a — Encode an SSTable restart block

Build an independently importable Go library that encodes an ordered input
sequence of opaque byte key/value pairs into a restart block. The encoder
preserves entry order and admits empty keys and values. A caller establishes
its own key order and checks comparator-specific constraints. This package
owns the block bytes and has no engine dependency.

For each entry, emit the length of its shared key prefix, the length of its
unshared suffix, and the value length as minimal unsigned base-128 varint32
values. Then emit the unshared key suffix followed by the entire value. Use
the longest common prefix with the previous key except at each restart.
Restart entries use a zero shared prefix, including the first entry and every
entry whose zero-based index is a multiple of the selected restart interval.

After the final entry, write the zero-based byte offsets of each restart as
little-endian uint32 values, followed by the restart count as little-endian
uint32. The empty block has a single restart at offset zero and contains eight
bytes. A zero-length suffix between restarts is valid.

Admit restart intervals from 1 through 16,384, at most 16,384 entries, and
blocks up to 1,048,576 encoded bytes including the restart footer. Return a
typed refusal and a nil block on invalid interval, excessive count, or size
exhaustion. Validate interval before count and count before per-entry sizes.
Account for exact encoded size with portable arithmetic before allocation.
Returned bytes are detached from all inputs. Physical checksums, compression
trailers, block handles, and file framing are separate layers.

For the two entries `61=01` and `6162=0203` with restart interval 2, the
entry bytes are `00 01 01 61 01 01 01 02 62 02 03`. The footer is
`00 00 00 00 01 00 00 00`. Independent fixtures cover empty blocks,
restart interval 1, identical keys, changing prefix lengths, the 127/128
varint transition, exact maximum encoded size, and detached bytes. Exercise
bounded histories, a separately written linear encoding model, mutation
controls, coverage, guided fuzz, race, vet, Linux/386, Windows compile and
exact affected build graphs. The format is the uncompressed restart-block
payload used in LevelDB-style tables. Full file interchange is a separate
qualification claim.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
