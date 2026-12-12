# Java HWEB00 assurance receipt

`BUILD` and `BUILD_windows` run public API tests on Java 21 and enforce at least
95% JaCoCo line coverage for this production project. The Java test-bootstrap
engine is included through Gradle composite substitution as a test-only
dependency. The suite does not use the Python reference for its conformance
oracle.

## Bounded and generated evidence

- The canonical HWEB00 fixture is loaded with the repository's strict test
  bootstrap JSON reader. Tests require every vector category and compare exact
  bytes, response text, ordered HTML trees, and the complete integration
  exchange tree. Missing keys, odd/invalid hex, or missing fixture fail.
- The request parser checks all `(1 + 256 + 256²) × 2 = 131,586` octet payload
  cases of length zero through two under LF and CRLF against an independent
  oracle on the complete wire. The oracle peels terminal CRLF when present,
  otherwise terminal LF. With an LF fixture terminator, a payload-final CR and
  the LF form CRLF; with an explicit CRLF terminator, a payload-final CR stays
  inside the address.
- The response decoder checks all 256 isolated byte values, preserving every
  ASCII octet including NUL and rejecting every high-bit byte at offset zero.
- All 65,536 isolated UTF-16 code units are tested: 2,048 isolated surrogates
  reject at offset zero and all other units round trip as text. Additional
  coverage includes scalar pairs, NUL, attributes after earlier markup,
  omission scopes, raw text, malformed nested ends, immutable views, and a
  12,000-level arena.
- VER05 and VER06 use fixed seeds. The fuzz target applies the independent HTTP
  oracle to every input and reports semantic acceptance/rejection, HTML
  structure, attributes, and child presence as feedback edges.
- [`verification/README.md`](verification/README.md) describes the symbolic
  unsigned-versus-signed response comparison model: one shared octet is
  zero- or sign-extended into a 32-bit Java `int`, then compared with 127. The
  model is limited to that one-byte comparison. The separate 256-octet runtime
  sweep checks the actual decoder.
- Optional Python parity is kept out of portable `BUILD` because the Python
  reference isn't a declared Gradle input.

## Recorded run

On Temurin Java 21.0.13.1 and Gradle 8.11.1, `CI=true sh BUILD` passed all nine
JUnit tests. JaCoCo measured 97.92% line, 93.21% branch, and 100% method
coverage for the production package. The suite ran 131,586 exhaustive HTTP
cases, all 65,536 UTF-16 code units, 256 isolated response octets, 900 VER05
examples, 2,500 VER06 iterations, and the 12,000-level arena. The optional
Python 3.13.17 parity audit matched 5,014 trees at seed `0x48454211`. A
temporary assertion mutation made the exhaustive test fail (one failed test),
and raising the coverage threshold to 100% made `check` fail at the measured
97.92% line ratio. These checks ran against runtime commit
`5923c0a3fa83b5a62d9918435792708e4af2fe3d`.
