# Board VM protocol v1 vectors

`frames.tsv` is the canonical first slice of the language-neutral BVM01
conformance corpus. See
[`BVM07`](../../../../specs/BVM07-board-vm-protocol-conformance-corpus.md)
for the stable TSV schema, exact error categories, scope, and follow-up slices.

`reference.py` independently computes CRC-16/CCITT-FALSE, ULEB128, COBS, and
framed bytes with Python's standard library. Run `python3 reference.py --check`
to verify the committed vectors. The script does not import or execute any
Board VM implementation.
