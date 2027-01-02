# image-oracle

IC19: the differential oracle. Part of the Toy Gallery dogfood app for Venture's image
codecs.

Compares a codec under test with a reference, and with itself:

| check | asks |
|---|---|
| pixels | do the pixels match the reference within tolerance? |
| repeat | does decoding twice give the same answer? |
| prefix | is every truncated file refused or flagged? |
| restart | does a restart-marker twin decode to the same picture? |

A supported case whose reference says "damaged" is `inconclusive`, never a
pass. Known-list rows pin a detail (numbers are ceilings), so a worse failure
behind a known one is reported.

A case with `Validity::Unknown` (a file found in the wild) is judged by what
both decoders say: damage in the reference's eyes must be refused or flagged,
and a clean accept of it is a failure (IC19 2.1).

Both the codec (`CodecUnderTest`) and the reference (`ReferenceDecoder`) are
injected. PNG references arrive as PAM at any maxval. `check_case` runs one
case at a time, and `RunLimits::max_prefixes` bounds the prefix relation on
large files. A crates.io-backed reference can be added as a separate test-only
crate implementing the same trait. Known failures are listed in a TSV that may
only shrink: a row that no longer fails makes the run fail.

## Contracts

- Warrant: [`code/specs/image-oracle.warrant`](../../../specs/image-oracle.warrant) (parsed and
  type-checked; no evidence bindings).
- CWE declaration: [`code/specs/image-oracle.hardening.json`](../../../specs/image-oracle.hardening.json);
  each discharged row has a `cwe_<id>_` test in `tests/`.
- Specification: [IC19](../../../specs/IC19-toy-gallery-dogfood.md).
