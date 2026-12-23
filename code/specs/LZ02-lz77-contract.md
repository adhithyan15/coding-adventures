# LZ02 -- the LZ77 contract (`lz77.warrant`)

`lz77.warrant` is the language-neutral Warrant document for [CMP00](CMP00-lz77.md). Every
implementation, in any language, is checked against it. The reference implementation today is
[`typescript/lz77`](../packages/typescript/lz77/). The other ports, and later Lisp, Twig and
in-house-language implementations, are each checked in their own exercise.

It lives in `code/specs/` and not in `code/specs/contracts/lz77/` because the tooling reads it
there: `code/scripts/release_gate.py` accepts only `code/specs/<name>.warrant`, and the
`warrant-grammar` tests that check every spec do not look in subdirectories.

## CMP00 must be amended

The owner decided on 2026-12-23 that **a truncated input stream is a typed error everywhere**.
The Warrant says so; CMP00 does not yet and must be amended to match. A stream with fewer than 4
bytes is `MALFORMED_HEADER` (LZ77-001). A header declaring more tokens than are present is
`TRUNCATED_INPUT` (LZ77-002). `typescript/lz77` returns partial (or empty) output in both cases,
and `tests/hostile_headers.test.ts` asserts that behaviour, so both have to change.

## How an implementation binds

A lane provides an adapter that maps its API to the operations in the document:

| Warrant operation | TypeScript export | Note |
|---|---|---|
| `encode` | `encode(data)` | |
| `decode` | `decode(tokens, initialBuffer)` | value wrapped in `Ok` |
| `serialise`, `deserialise` | `serialiseTokens`, `deserialiseTokens` | a lane may keep these private |
| `compress`, `decompress` | `compress`, `decompress` | |
| `encode_with`, `decode_strict`, `decompress_strict` | **none** | must be added |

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
conversion), are **open, tested, exempted until TypeScript E5 proof tooling lands**. They must
never be reported as passed. "Tested" describes the intended evidence; until a binding runs the
vectors, only the package's own tests exist. The full CWE map is at the top of the `.warrant`.

## Known gaps in the reference implementation

Found by reading `typescript/lz77/src/lz77.ts`:

1. Truncated streams return partial output (see above).
2. `decode` stops at a bad offset and returns the prefix.
3. No output limit: `decompress` has no `max_output`. The format bounds expansion below 64 times
   the input, which is a ratio and not an absolute cap.
4. `serialiseTokens` wraps a length above 255 or an offset above 65535 (`setUint8`,
   `setUint16`), so `compress` with a large `maxMatch` or `windowSize` can corrupt data.

## Open questions (CMP00 is silent; the Warrant decides for now)

1. Bytes after the last declared token: `decompress` ignores them, `decompress_strict` returns
   `MALFORMED_HEADER`. Should every decoder refuse them?
2. A bad offset in `decode`/`decompress`: the document allows the valid prefix or
   `OFFSET_OUT_OF_RANGE`. Returning a prefix is the same kind of partial data the truncation
   decision removed. Should it be an error too?
3. A short header (under 4 bytes) reports `MALFORMED_HEADER` rather than `TRUNCATED_INPUT`. Is
   that the wanted code?
4. Encoder parameters the wire format cannot hold are `INVALID_PARAMETER` in `encode_with`.
   Zero values are left unconstrained.
5. Decoders do not reject offsets above the 4096 window; only offsets before the start.
6. The hardened operations are new API that CMP00 does not list. Should CMP00 adopt them?
7. Should the error enum gain explicit numbers? Today the `LZ77-00n` numbers are comments, in
   declaration order.

## Defects found in CMP00

- **Test vector 5 is wrong.** With `min_match=2` its six listed tokens do not decode to
  `AABCBBABC`. The pseudocode (and `typescript/lz77`, by the same algorithm) gives seven:
  `(0,0,A) (0,0,A) (0,0,B) (0,0,C) (0,0,B) (0,0,B) (5,2,C)`.
- "Each token is 6 bytes" is followed by a correction to 4.
- Invariant 3 says every offset is at least 1, but literal tokens use 0.

## Checking the file

The checker is `coding_adventures_warrant_grammar` (parse with `parse_document`, then
`check_warrant`). These two tests cover every top-level spec:

```
cargo test -p coding_adventures_warrant_grammar --test wxd_checker --test profile_hardware
```
