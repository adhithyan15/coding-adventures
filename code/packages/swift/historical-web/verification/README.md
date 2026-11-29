# HWEB19 Swift verification evidence

These opt-in checks were run against runtime source commit
`8ef05c3b2e248d2e30713d5216ccf4812bb0e46a`. They are verification-only; no
build manifest or package dependency is added.

Run from `code/packages/swift/historical-web`:

```sh
HWEB_GO=/workspace/.coding-adventures-tools/go/bin/go \
  /workspace/.coding-adventures-tools/venv/bin/python verification/sat_printable_address.py
/workspace/.coding-adventures-tools/venv/bin/python verification/parity_audit.py
```

The SAT checker authenticates the encoder's `[UInt8]` address classifier
(`0x21...0x7e`) and compares its unsigned 8-bit interval with an independent
exact-value set. It expects SAT for a legal octet, UNSAT for any classification
mismatch, and SAT controls for the nearest excluded byte on each side.
It also authenticates the scanner's indexed `has` span guard, bounds index,
source count, and pattern length to 0...127, then checks that
`pattern.count <= source.count - i` under `0 <= i <= source.count` is equivalent
to the independent `i + pattern.count <= source.count` bound. Expected results
are SAT for a legal span, UNSAT for a mismatch, and SAT when the pattern-length
guard is removed. These bounded proofs cover only per-octet address
classification and indexed scanner span containment; they do not prove request
framing, parser behavior, memory ownership, or the package as a whole.

The optional parity audit compiles a temporary streaming Swift CLI using pinned
Swift 6.3.3. It compares all nodes, indexes, and attributes from the 14 shared
HWEB00 documents and 5,000 deterministic generated inputs against the
independent Python reference parser. The deterministic seed is `0x48454218`;
the expected receipt is `matched=5014`. The generated cases include Unicode
and NUL values, including composed and decomposed accents. Inputs cross the
worker boundary as Unicode scalar values, and the audit compares JSON string
sequences rather than Swift `String` equality.
