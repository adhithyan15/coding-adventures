# DB21b — Validate and read an uncompressed SSTable restart block

Add a reader to the existing restart-block package. Open the bounded raw
payload and admit a block only after validating its footer and every entry.
A block owns its exact validated bytes and supports independent sequential
cursors. Each cursor returns entries in stored order with detached key and
value bytes. A zero block is empty. Each cursor has one caller at a time.
Separate cursors can read one opened block concurrently.

Check the encoded-size bounds before allocating. Decode the little-endian
restart count and offsets with subtraction-based bounds, including on
32-bit platforms. Require the first restart to be zero and subsequent
restarts to increase and land at actual entry starts. At a listed restart,
shared-prefix length must be zero. The empty data portion has exactly one
restart at zero. The restart interval is not stored in the payload.

Read three minimal unsigned varint32 lengths per entry. Reject a truncated
header, overflow, a prefix longer than the previously decoded key, suffix or
value past the entry region, or entry count above the existing maximum.
A zero shared prefix between listed restarts is valid. Preserve opaque byte
order as supplied. Keep exact typed refusals for block size, restart table,
entry header, prefix and entry extent, and define precedence in the tests.

Validate using one reconstructed prior key and the admitted payload bound.
Avoid eager materialization of all reconstructed keys: repeated long key
prefixes can make the full decoded key list much larger than the wire block.
A cursor reconstructs the next key using its own scratch storage and copies
the returned key and value. Each cursor can start from any admitted block,
and opening a block detaches those bytes from the caller's input. Prefix
search and seek by comparator are separate contracts.

Validate against the sealed encoder, independent exact wire fixtures, and
physical-region mutations. Include varint width boundaries, offsets into
headers, prefixes, values and the footer, empty blocks, overflow and maximum
sizes, detached input/output, independent readers and repeated EOF. Run both
recipes, tidy/vet, bounded histories, fuzzing, race, named negative controls,
Linux/386, Windows compilation and affected graph checks.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
