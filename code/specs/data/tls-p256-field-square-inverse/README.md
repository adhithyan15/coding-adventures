# TLS-F04h P-256 square/inverse evidence

`cases.json` pins the F04g field parameter, E/L boundary values and overlap,
zero inverse error, `p-2` exponent, deterministic nonzero sample stream, and
three named oracle mutations. Generated cases are derived at runtime instead
of stored as a large dump. Square outputs come from `divmod(a*a,p)`. Inverse
outputs come from `pow(a,p-2,p)` and are checked by the specified fixed-width
exponent recurrence, canonical range, and the multiplicative identity.

Before decoding, the checker reads at most 16,385 bytes, rejects fixtures over
16 KiB, and compares the exact fixture bytes against the separately hardcoded
SHA-256 `be8435f99b622554a9369522944975a9d8e0cbb0056dc4dba67eec9c9d6c3051`.
This binds the byte corpus independently of the parsed receipts.

Receipt rows are ordered ASCII fields separated by commas and terminated by LF.
Square boundary inputs are `a_hex,family_labels`; square outputs add
`quotient_hex,result_hex`. Inverse boundary inputs use the same format for the
twelve nonzero values and include the zero row with an empty family field.
Inverse outputs are `a_hex,inverse_hex,family_labels` or
`a_hex,error:zero_field_element,` with an empty family field. Sample input rows are `decimal_index,a_hex`;
sample output rows prefix each operation's output fields with that index.
Family labels join with `|` in E,L order.

Mutation receipt rows are `id,input_hex,expected,mutant`; the zero rejection row
uses `error:zero_field_element` and `value:<32-byte-hex>` markers for its
different result types.

The inverse recurrence performs 256 squarings and 128 multiplies for each
nonzero inverse. The future candidate replay will therefore make 384 calls to
F04f multiplication for each inverse, and each F04f call uses a 512-step
reducer. Measure that replay's CI feasibility before selecting the next
milestone; preserve the specified coverage until that measurement is made.

Run from the repository root:

```sh
python3 code/specs/data/tls-p256-field-square-inverse/oracle.py --check
```

This is bounded oracle evidence only. It does not replay a candidate, prove all
256-bit inputs, establish timing behavior, or make point, ECDH, TLS, or
cross-group claims.
