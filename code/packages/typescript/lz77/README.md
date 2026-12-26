# lz77 — LZ77 Lossless Compression Algorithm (TypeScript)

LZ77 sliding-window compression algorithm (Lempel & Ziv, 1977). Part of the CMP compression series in the coding-adventures monorepo.

## In the Series

| Spec  | Algorithm      | Year | Key Concept                              |
|-------|----------------|------|------------------------------------------|
| CMP00 | **LZ77**       | 1977 | Sliding-window backreferences ← you are here |
| CMP01 | LZ78           | 1978 | Explicit dictionary (trie), no window    |
| CMP02 | LZSS           | 1982 | LZ77 + flag bits, no wasted literals     |
| CMP03 | LZW            | 1984 | Pre-initialized dictionary; powers GIF  |
| CMP04 | Huffman Coding | 1952 | Entropy coding; prerequisite for DEFLATE |
| CMP05 | DEFLATE        | 1996 | LZ77 + Huffman; ZIP/gzip/PNG/zlib        |

## Usage

```ts
import { compress, decompress, encode, decode } from "@coding-adventures/lz77";

// One-shot compression / decompression (Uint8Array API)
const data = new TextEncoder().encode("hello hello hello world");
const compressed = compress(data);
const original = decompress(compressed);

// Token-level API
const tokens = encode(data);
const decoded = decode(tokens);

// Custom parameters
const tokens2 = encode(data, 2048, 128, 3);
```

## API

| Function | Signature | Description |
|----------|-----------|-------------|
| `encode` | `(data, windowSize?, maxMatch?, minMatch?, maxInputBytes?) → Token[]` | Encode to token stream |
| `decode` | `(tokens, initialBuffer?, maxOutputBytes?) → Uint8Array` | Decode token stream |
| `compress` | `(data, windowSize?, maxMatch?, minMatch?, maxInputBytes?) → Uint8Array` | Encode + serialise |
| `decompress` | `(data, maxOutputBytes?, maxTokens?) → Uint8Array` | Deserialise + decode |
| `serialiseTokens` | `(tokens, maxTokens?) → Uint8Array` | Serialise token list (framing only) |
| `deserialiseTokens` | `(data, maxTokens?) → Token[]` | Deserialise token list (framing only) |
| `token` | `(offset, length, nextChar) → Token` | Token constructor; validates nothing |
| `Lz77Error` | `class extends Error { code }` | The error every operation throws |

### Token

```ts
interface Token {
  readonly offset: number;   // Distance back (1..windowSize), or 0
  readonly length: number;   // Match length (0 = literal)
  readonly nextChar: number; // Literal byte after match (0..255)
}
```

### Parameters and budgets

| Parameter      | Default   | Allowed | Meaning |
|----------------|-----------|---------|---------|
| windowSize     | 4096      | 1..4096 | Maximum lookback distance. |
| maxMatch       | 255       | 0..255  | Maximum match length. |
| minMatch       | 3         | 1..255  | Minimum match length for backreference. |
| maxInputBytes  | 4 MiB     | integer ≥ 0 | Longest data `encode` and `compress` accept. |
| maxOutputBytes | 64 MiB    | integer ≥ 0 | Largest output, seed included, of `decode` and `decompress`. |
| maxTokens      | 4,194,304 | integer ≥ 0 | Largest declared token count, or list to serialise. A list over 4294967295 is refused at any budget. |

## Untrusted input

Decoding is strict (CMP00 "Errors" and "Hostile input"). A call returns the whole
result or throws an `Lz77Error`; there is no partial result and no lenient mode.
Each code has one fixed message that holds nothing from the input.

```ts
import { decompress, Lz77Error } from "@coding-adventures/lz77";

try {
  decompress(untrusted, 1_000_000); // choose a budget that fits your use
} catch (error) {
  if (error instanceof Lz77Error) console.log(error.code); // e.g. TRUNCATED_INPUT
  else throw error;
}
```

| Code | When |
|------|------|
| `MALFORMED_HEADER` | fewer than 4 bytes |
| `TRUNCATED_INPUT` | fewer tokens present than declared |
| `TRAILING_BYTES` | bytes after the last declared token |
| `OFFSET_OUT_OF_RANGE` | a copy with offset 0 or before the first byte, a literal with a non-zero offset, any offset above 4096 |
| `INVALID_TOKEN` | a token field that is not an integer in range |
| `INVALID_PARAMETER` | an argument of the wrong type or range |
| `OUTPUT_LIMIT_EXCEEDED`, `TOKEN_LIMIT_EXCEEDED`, `INPUT_LIMIT_EXCEEDED` | a budget |

**Warning: do not compress secrets together with attacker-chosen data
(CWE-208).** The compressed length, and the time `encode` takes, depend on the
content. If a secret and text an attacker controls go into one `compress` call,
and the attacker can see the size, they can guess the secret piece by piece (the
CRIME and BREACH attacks). This library treats all data as public.

Do not take `windowSize` or `minMatch` from an untrusted caller either: encoding
can cost `windowSize × length × minMatch` comparisons. (When `maxMatch` is below
`minMatch` no match could be used, so nothing is searched.)

Byte arguments must be real `Uint8Array`s (a `Buffer` is one); look-alikes,
detached buffers and views left out of bounds by shrinking a resizable
`ArrayBuffer` are `INVALID_PARAMETER`. A token list and its tokens are read
once, so a getter cannot show one value to the check and another to the copy.
`decode` also copies the seed before it reads the first token, so a getter
cannot take the seed away or change it half way. If a getter, iterator or
`Proxy` of yours throws, you get your own error back, not an `Lz77Error`. A
message starting `lz77 internal error` is a bug in this library: report it.

These limits are tested, not proved. CWE-190, CWE-400, CWE-409 and CWE-704 stay
open until TypeScript proof tooling exists (issue #22588).

## Capabilities

None: [`required_capabilities.json`](required_capabilities.json) is empty. The
library reads only its arguments.

## Development

Tests run on our own
[`@coding-adventures/test-bootstrap`](../test-bootstrap/), so build that sibling
first (the `BUILD` file does exactly this):

```bash
npm ci --prefix ../test-bootstrap
npm run build --prefix ../test-bootstrap
npm ci --prefix ../pbt && npm run build --prefix ../pbt
npm ci --prefix ../fuzz && npm run build --prefix ../fuzz
npm ci
npm test                 # the tests plus the coverage thresholds
```

### Evidence

Under Kiln the tests are four actions, each with its own `tsconfig.<action>.json`
and its own coverage gate: `unit`, `property` (`typescript/pbt`), `fuzz`
(`typescript/fuzz`) and `bounds` (counted work and allocations). `BUILD` runs
all of them in one `npm test`; the fuzz campaigns take most of its minute.
[WEAKNESSES.md](WEAKNESSES.md) says which weakness class each gives evidence
for. Each property and fuzz target prints a `kiln-evidence` record of what it
did, which Kiln's judge holds to floors of its own (KILN22 slice 4b), and the
codes the fuzz targets must reach are read from the Warrant file. A new fuzz
target's name starts `fuzz target `. The tests named `warrant example ...` and `warrant claim ...` follow
[`lz77.warrant`](../../../specs/contracts/lz77/lz77.warrant) by hand; they are
not generated from it.

### Coverage thresholds

`npm test` (the same as `npm run test:coverage`) requires at least **95% of
lines and 95% of branches** of `src/`, measured by Node's built-in coverage.

The script passes two `--test-coverage-include` patterns on purpose. Node applies
the filter to the compiled file and again to its source-mapped path, so
`src/**/*.ts` alone gives an **empty report that passes at 100%**. If you change
the patterns, check that the coverage table still lists `src/lz77.ts`.

The expected test names are declared in the `tests` list of each test action in
the package's Kiln declaration shard (`CHANGELOG.d/kiln-*.json`). The Kiln npm
plugin's Judge compares the TAP results with that list. To add or rename a test,
append a new declaration shard; do not edit a text file.

**Temporary gap.** The per-file gate, test-name matching and the source rules
belong to that Judge (KILN22 slice 1d). Until the shadow job is required (KILN22
slice 2), lz77 has only Node's total 95/95 thresholds. So a source file that no
test loads, a test that calls `process.exit(0)`, a skipped test or a
`node:coverage` comment would currently pass, and nothing yet reads the
declared `unit` test list.
