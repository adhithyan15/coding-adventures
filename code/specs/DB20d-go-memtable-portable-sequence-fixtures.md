# DB20d — Preserve exact memtable sequences in portable JSON fixtures

Encode sequence values, snapshot limits, and expected sequences as decimal
strings in the shared-format memtable point and frozen-run fixtures. Their
56-bit domain exceeds the exact integer range of a JavaScript Number. Decode
the strings as unsigned integers in the Go witnesses and as exact integers
in other implementations.

Keep action order, bytes, versions and expected outputs identical. Exercise
the maximum sequence in both fixtures and preserve its exact value through a
standard JavaScript JSON parser followed by BigInt conversion. The change
affects fixture transport and test readers only.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20841
