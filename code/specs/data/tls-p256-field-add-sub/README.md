# TLS-F04b P-256 add/subtract evidence

`cases.json` pins the P-256 field parameter, canonical 32-byte hexadecimal
encoding, the `E` and `L` boundary families, deterministic sample stream, and
twelve codec witnesses. The independent checker derives arithmetic expected
values and reports compact ordered input/output count and SHA-256 receipts;
the 338 total boundary memberships across add and subtract (169 per
operation), and the 4,096 sampled pairs per operation, are not stored as a
large generated dump. The 153 distinct ordered boundary pairs per operation
produce 306 operation-specific arithmetic output rows across both operations.

Receipts hash UTF-8/ASCII rows in iteration order, each followed by LF. Boundary
input rows are `a_hex,b_hex`; boundary output rows are
`a_hex,b_hex,result_hex,family_labels,coverage_tags`. Sample rows add the
decimal sample index as the first field. Family labels and tags are joined by
`|` in their pinned order. Codec input rows are
`id,kind,input_hex,value`; codec output rows are `id,ok,value_hex` or
`id,error,error_category`. An empty field stays empty. The fixture separately
pins 169 family memberships per operation (338 total), 153 distinct ordered
pairs per operation (306 operation-specific arithmetic outputs total), 4,096
samples per operation, and 12 codec rows.

The provenance is the mathematical contract and NIST SP 800-186 §3.2.1.3.
There are no published add/subtract known-answer vectors claimed here; generated
fixture values are not presented as standardized vectors.

Run from the repository root:

```sh
python3 code/specs/data/tls-p256-field-add-sub/oracle.py --check
```

This checks the independent Python arbitrary-precision oracle against a
separately expressed raw 256-bit carry/borrow reconstruction and conditional
correction checker. Named mutant paths compute wrong-endian encoding, leading
octet truncation, weakened decoder guards, dropped add carry, strict correction
comparison, and omitted/inverted subtraction correction from the pinned
witnesses, then compare them with the same pinned-output comparator. The run
also checks that codec witness relabeling, non-boolean provenance flags, and an
`accepted` decode rejection are rejected. Fixture input is capped at 16 KiB
before UTF-8 decoding or JSON parsing, and the exact `E`/`L` family manifest is
checked before any exponent text is converted to an integer. Two additional
input-guard controls check both rejection paths. It validates oracle controls only.
It does not replay a candidate, prove all 256-bit inputs, or establish timing,
point validity, ECDH, or TLS conformance.
