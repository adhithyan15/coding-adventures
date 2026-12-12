# `HkdfLabel` encoding corpus

`cases.json` is the versioned finite corpus for the public Rust framing API.
Each case records RFC 9846 §7.1 provenance. The corpus includes output lengths
0, `0x1234`, and 65535, opaque non-ASCII label bytes, caller-label lengths 1,
248, 249, and 250, context lengths 0, 1, 254, 255, and 256, and competing
invalid inputs that pin constructor error precedence. The maximum valid
encoding is 514 bytes.

`hkdf_label_oracle.py` is the independent candidate derivation and canonical
byte checker. It uses only Python's standard library and never calls the Rust
subject. Run the routine check with:

```bash
python3 tests/fixtures/hkdf_label_oracle.py --check
```

After reviewing an intentional corpus-source change, regenerate and check with:

```bash
python3 tests/fixtures/hkdf_label_oracle.py --write
python3 tests/fixtures/hkdf_label_oracle.py --check
```

The Rust integration test reads these same pinned JSON cases and calls the
existing public constructor, accessors, length query, and encoder. Sentinel
checks cover short-buffer failure atomicity and untouched success tails. The
output mutation control corrupts each observed encoded field, swaps the two
length bytes for `0x1234`, truncates and extends the encoder result, then checks
the comparison failure against unchanged expected bytes at the exact offset or
length boundary. This demonstrates sensitivity of the finite fixture
comparison path. It is not a
proof, exhaustive input enumeration, Warrant result, or TLS conformance claim.
