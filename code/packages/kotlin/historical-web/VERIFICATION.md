# Kotlin/JVM HWEB00 assurance receipt

`BUILD` and `BUILD_windows` run public API tests for JVM 21 and enforce at least
95% JaCoCo line coverage on the production package. The test bootstrap is a
Gradle composite test dependency; it binds Kotlin tests to the Kotlin and Java
VER05/VER06 engines without adding a production dependency.

## Bounded and generated evidence

- The canonical HWEB00 fixture is parsed by the test bootstrap's strict JSON
  reader. Every HTTP vector, response, HTML case, and integration exchange is
  replayed. Missing keys, malformed hex, or an empty required category fails.
- The request parser checks every payload of lengths zero through two with LF
  and CRLF: `(1 + 256 + 256²) × 2 = 131,586` cases. An independent oracle sees
  the full wire. It consumes terminal CRLF if present, otherwise LF. A payload
  ending in CR followed by an LF terminator forms CRLF and that CR is framing;
  when an explicit CRLF follows the payload, a payload-final CR stays in the
  address before the terminal CRLF.
- The response decoder is tested over all 256 one-octet inputs. ASCII including
  NUL is preserved; every high-bit octet rejects with `INVALID_RESPONSE` at
  byte offset zero. [`verification/README.md`](verification/README.md) links the
  shared symbolic JVM response model: a Kotlin signed `Byte` is sign-extended,
  masked to eight bits, and compared as the same zero-extended octet modeled in
  Java. That model covers one byte and a signed-widening mutant; the separate
  256-octet sweep exercises the runtime decoder.
- All 65,536 single UTF-16 code units are tested: the 2,048 isolated surrogates
  reject at offset zero and every other unit is preserved as text. Further
  cases cover paired supplementary scalars, attributes after earlier markup,
  empty and valueless attributes, raw text modes, omission scopes, malformed
  ends, immutable list casts, and a 12,000-level flat arena.
- VER05 and VER06 use fixed seeds. The fuzz target runs the independent HTTP
  oracle on every mutated wire and reports HTTP acceptance/rejection and HTML
  arena characteristics as coverage edges.
- `tests/parity_audit.py` optionally compares all shared HTML sources plus
  5,000 deterministic generated documents with the Python reference. It is
  excluded from portable BUILD because Python is not a declared Gradle input.

## Recorded run

On Temurin JDK 21.0.13.1 and Gradle 8.11.1, `CI=true sh BUILD` passed all nine
tests. JaCoCo measured 99.52% line, 93.63% branch, and 100% method coverage for
the production package. The run covered 131,586 HTTP framing cases, all 65,536
UTF-16 code units, 256 response octets, 900 VER05 examples, 2,500 VER06
iterations, and the 12,000-level arena. Optional Python 3.13.17 parity matched
5,014 trees at seed `0x48454211`. A one-count assertion mutation and a
temporary 100% coverage threshold each make their respective Gradle gates fail.
Runtime implementation commit: `5d2fb8f856d4e79874d3db46e6d91c979c44d5e8`; namespace/GAV identity follow-up: `ae3fc5ae81f38bbda3f651c91a2f6466be360f1f`.
