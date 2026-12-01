# HWEB19 Swift verification evidence

These opt-in checks were run against runtime source commit
`8ef05c3b2e248d2e30713d5216ccf4812bb0e46a`. They are verification-only; no
build manifest or package dependency is added.

Run from `code/packages/swift/historical-web`:

```sh
HWEB_GO=/workspace/.coding-adventures-tools/go/bin/go \
  /workspace/.coding-adventures-tools/venv/bin/python verification/sat_printable_address.py
SWIFT_OPTIMIZATION=normal \
  /workspace/.coding-adventures-tools/venv/bin/python verification/parity_audit.py
SWIFT_OPTIMIZATION=optimized \
  /workspace/.coding-adventures-tools/venv/bin/python verification/parity_audit.py
```

The SAT checker authenticates the encoder's `[UInt8]` address classifier
(`0x21...0x7e`) and compares its unsigned 8-bit interval with an independent
exact-value set. It expects SAT for a legal octet, UNSAT for any classification
mismatch, and SAT controls for the nearest excluded byte on each side.
It also authenticates the scanner's indexed `has` span guard. The Go SAT solver
completes the signed 16-bit bounded miter, using a 17-bit independent sum, with
SAT for a legal span, UNSAT for a mismatch, and SAT controls for removing the
pattern-length and nonnegative-index guards. A 32-bit scratch miter exceeded
its per-query 45-second timeout on the UNSAT equivalence query. A scratch
64-bit miter exceeded the shared bridge's input ceiling; after increasing only
the scratch transport limit, it exceeded the 90-second query budget. The
delivered verifier uses only the shared repository Go SAT bridge. The bounded
result is supplemented by the algebraic argument for the full signed 64-bit
Swift `Int` domain: the source guard establishes `0 <= i <= source.count`, so
subtraction cannot underflow;
both `pattern.count` and the remainder are nonnegative, making
`pattern.count <= source.count - i` equivalent over integers to
`i + pattern.count <= source.count`. On every accepted span,
`i + pattern.count <= source.count <= Int.max`, so the accepted-case native
addition cannot overflow. These proofs cover only per-octet address
classification and indexed scanner span containment; they do not prove request
framing, parser behavior, memory ownership, or the package as a whole.

The optional parity audit compiles a temporary streaming Swift CLI using pinned
Swift 6.3.3. In both normal and optimized modes it compares all nodes, indexes,
and attributes from the 14 shared HWEB00 documents and 5,000 deterministic
generated inputs against the independent Python reference parser. The
deterministic seed is `0x48454218`; the expected receipt in each mode is
`matched=5014`. The generated cases include Unicode and NUL values, including
composed and decomposed accents. Inputs cross the worker boundary as Unicode
scalar values, and the audit compares JSON string sequences rather than Swift
`String` equality. Whole-package `swift build` and `swift build -c release` also
complete successfully; the package has no Swift test target.
