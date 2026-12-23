# The LZ77 contract (`lz77.warrant`)

[`lz77.warrant`](lz77.warrant) is the normative machine-readable contract for
[CMP00](../../CMP00-lz77.md), in any language. The reference implementation today is
[`typescript/lz77`](../../../packages/typescript/lz77/). The other ports, and later Lisp, Twig
and in-house-language implementations, are each checked in their own exercise.

## Owner decisions

Recorded verbatim (2026-12-23):

- **P7, truncation:** "a truncated stream becomes a typed error everywhere: in CMP00, in the
  lz77 Warrant file and in TypeScript now. An issue tracks the other 18 ports."
- **P14, where Warrant files live:** "Everything in contracts/". So this file is at
  `code/specs/contracts/lz77/lz77.warrant`, keeping VER37 D18 for algorithms too.
- **P15, bad offsets:** "a back-reference before the start of the output is the typed error
  OFFSET_OUT_OF_RANGE. It never returns partial output."
- **P16, leniency:** "strict only. Trailing bytes after the last declared token are a typed
  error, and so are offsets beyond the 4096-byte window. There is one decoder with no lenient
  mode, so callers can't come to rely on leniency (Hyrum's Law)."

## How an implementation binds

A lane provides an adapter that maps its API to the operations in the document:

| Warrant operation | TypeScript export | Note |
|---|---|---|
| `encode` | `encode(data)` | |
| `decode` | `decode(tokens, initialBuffer)` | value wrapped in `Ok` |
| `serialise`, `deserialise` | `serialiseTokens`, `deserialiseTokens` | a lane may keep these private |
| `compress`, `decompress` | `compress`, `decompress` | |
| `encode_with`, `compress_with` | `encode`, `compress` with their optional arguments | CMP00's parameters |

Rules for any adapter:

- A thrown exception maps to exactly one `Lz77Error` case. Unknown exceptions are failures, not
  errors.
- No exception text may contain input bytes or input-derived numbers (CWE-209). A claim cannot
  see this; review it.
- The adapter converts types only. It must not add validation the library lacks, or the evidence
  describes the adapter and not the library.

## What evidence the file can feed

"Can feed" is not "has passed". **No binding (`evidence.bindings`, adapter or generated suite)
exists for any language yet, so every rung is `not-live` today.**

| Rung | Source in the file | State for TypeScript |
|---|---|---|
| E1 unit | `example` blocks | `not-live`: needs an adapter or generator |
| E2 integration | none | the language has no `scenario` blocks; LZ77 uses no capabilities |
| E3 property | `claim` blocks | `not-live` |
| E4 fuzz | `input` blocks and claims | `not-live` |
| E5 proof | claims | `not-live`: no TypeScript proof tooling |
| E5 bounds | `bound` blocks | `not-live`: declarations only |

The Rust evidence generator (`gen_evidence`) has not been run on this file, so whether it can
generate domains for `List<Token>`, record and `Nat` binders is **unverified**.

## Weakness status

CWE-400 and CWE-409 (resource exhaustion), and CWE-190, CWE-704 and CWE-681 (number
conversion), are **open, tested, exempted until TypeScript E5 proof tooling lands**
([issue #22588](https://github.com/adhithyan15/coding-adventures/issues/22588)). They must
never be reported as passed. "Tested" describes the intended evidence; until a binding runs the
vectors, only the package's own tests exist. The full CWE map is at the top of the `.warrant`.

## Known gaps in the reference implementation

Found by reading `typescript/lz77/src/lz77.ts`. The pilot fixes these; this document does not.

1. Truncated streams and short headers return partial or empty output.
2. `decode` stops at a bad offset and returns the prefix.
3. Offsets above 4096 are accepted when the output is long enough.
4. Trailing bytes are ignored.
5. `serialiseTokens` wraps a length above 255 or an offset above 65535 (`setUint8`,
   `setUint16`), so `compress` with a large `maxMatch` or `windowSize` can corrupt data.
6. No encoder parameter is refused.

## Open questions

Each has a choice the Warrant makes today and a recommendation.

| # | Question | Today | Recommendation |
|---|---|---|---|
| Q3 | Is a header shorter than 4 bytes `MALFORMED_HEADER` or `TRUNCATED_INPUT`? | `MALFORMED_HEADER` | Keep: there is no declared count to fall short of. |
| Q4 | Should zero `window_size`, `max_match` or `min_match` be refused? | accepted | Keep: each still produces a stream that round-trips. |
| Q7 | Should the language give error cases explicit numbers? | `LZ77-00n` comments, in declaration order | No language change for this contract; append new cases at the end. |
| Q8 | The decoder has no caller-supplied output limit. The earlier draft had one on `decompress_strict`, which was removed with the strict/lenient pair. | output is below 64 times the input, a ratio only | Give the one decoder a `max_output` argument with an `OUTPUT_LIMIT_EXCEEDED` error. Until then a caller bounds output by bounding the input. |
| Q9 | A literal with a non-zero offset of at most 4096 is accepted (CMP00: "irrelevant"). Is that leniency? | accepted | Require 0: the encoder never emits anything else, so strictness costs nothing. |

Questions 1, 2 and 5 of the earlier draft are answered by P15 and P16; question 6 (whether
CMP00 adopts separate hardened operations) is moot, since there are none.

## Checking the file

The checker is `coding_adventures_warrant_grammar`. These tests cover every document directly
in `code/specs/` and every `code/specs/contracts/<c>/<c>.warrant`:

```
cargo test -p coding_adventures_warrant_grammar --test v0_compat --test wxd_checker --test profile_hardware
```
