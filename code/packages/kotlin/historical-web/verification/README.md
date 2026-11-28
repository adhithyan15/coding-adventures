# HWEB13 JVM unsigned-byte verification bridge

The response decoder in
[`../src/main/kotlin/com/codingadventures/historicalwebkt/HistoricalWeb.kt`](../src/main/kotlin/com/codingadventures/historicalwebkt/HistoricalWeb.kt)
converts a signed Kotlin `Byte` with `body[index].toInt() and 0xff`, then
rejects values above `0x7f`. Sign extension followed by masking to the low
eight bits is the same zero-extended octet used by Java's
`Byte.toUnsignedInt`. The shared symbolic byte model is
[`../../../java/historical-web/verification/sat_response_byte.py`](../../../java/historical-web/verification/sat_response_byte.py);
it models one byte, both JVM widenings, ASCII admission, and a signed-widening
mutant without duplicating solver code here.

Run that proof from the repository root with pinned tools:

```sh
HWEB_GO=/path/to/pinned/go/bin/go \
  /path/to/pinned/python3 \
  code/packages/java/historical-web/verification/sat_response_byte.py
```

The Kotlin public API linkage is the assurance test
`allResponseOctetsCheckUnsignedAsciiAdmission` in
[`../src/test/kotlin/com/codingadventures/historicalwebkt/HistoricalWebAssuranceTest.kt`](../src/test/kotlin/com/codingadventures/historicalwebkt/HistoricalWebAssuranceTest.kt).
It exercises every one-byte body from `0x00` through `0xff`: `0x00..0x7f`
must decode to the same ASCII character; `0x80..0xff` must throw
`INVALID_RESPONSE` at offset 0. This exhaustive runtime sweep bridges the
one-octet symbolic JVM conversion to the public Kotlin method.

Together these establish the conversion/comparison claim and the bounded
one-octet behavior. They do not prove the Kotlin compiler/runtime, longer
response loops, string conversion, or the entire HWEB00 implementation.
