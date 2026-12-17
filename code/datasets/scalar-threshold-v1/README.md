# scalar-threshold-v1

A deterministic, synthetic eight-row binary threshold fixture. Targets are
`-1` for negative integer inputs and `+1` for positive inputs. Rows, IDs,
partition membership, order, byte format, and generator are fixed in
`generate.py`; running it emits `rows.jsonl` byte-for-byte. The dataset is
released under CC0-1.0 and makes no real-world or generalization claim.
