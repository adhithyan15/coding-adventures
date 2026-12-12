# TLS-F04e P-256 multiplication evidence

`cases.json` pins the F04d modulus, canonical input families and overlap, three
algebraic anchors, five named mutant witnesses, and the SHA-256 sample stream.
The checker stores no generated vector dump. It compares Python `divmod(a*b,p)`
against a separate double-and-add modular checker, verifies the Euclidean
identity and canonical result range, then pins compact input/output receipts.
The parameter source is NIST SP 800-186 §3.2.1.3; generated values are not
claimed as standardized known-answer vectors.

Before decoding, the checker reads at most 16,385 bytes, rejects fixtures over
16 KiB, and compares the exact fixture bytes against the separately hardcoded
SHA-256 `a30c8dd2578e6e0d50ac260d3d7f650a202777efe4e1e7823894af844990a8ee`.
This pins the fixture independently of the parsed receipt fields.

Receipt rows are ordered ASCII fields separated by commas and terminated by LF.
Boundary input rows are `a_hex,b_hex`; boundary output rows are
`a_hex,b_hex,quotient_hex,result_hex,family_labels`. Sample rows prefix those
fields with the decimal sample index. Anchor rows are
`id,a_hex,b_hex,quotient_hex,result_hex`. Family labels join with `|` in `E,L`
order. The fixture reports family memberships and distinct normalized pair
counts separately.

Run from the repository root:

```sh
python3 code/specs/data/tls-p256-field-mul/oracle.py --check
```

The oracle and internal mutation witnesses do not replay a candidate or prove
all 256-bit inputs. They establish no source proof, timing property, point
validity, ECDH behavior, or TLS conformance.

The lost-257th-bit and omitted-subtraction witnesses now bind their pinned
state to the actual final step of the high-to-low scan for `(p-1)*2` and
`(p-1)^2`, respectively. The `greater-equal-to-strict-greater` witness remains
an internal valid reducer step (`r=(p-1)/2`, bit `1`), where `u=p`. It is
intentionally labeled as a step-level arithmetic control; it does not claim
that this state occurs in the prefix scan of a nonzero canonical product.
