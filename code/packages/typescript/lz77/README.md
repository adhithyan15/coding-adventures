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
| `encode` | `(data: Uint8Array, windowSize?, maxMatch?, minMatch?) → Token[]` | Encode to token stream |
| `decode` | `(tokens: Token[], initialBuffer?) → Uint8Array` | Decode token stream |
| `compress` | `(data: Uint8Array, windowSize?, maxMatch?, minMatch?) → Uint8Array` | Encode + serialise |
| `decompress` | `(data: Uint8Array) → Uint8Array` | Deserialise + decode |
| `serialiseTokens` | `(tokens: Token[]) → Uint8Array` | Serialise token list |
| `deserialiseTokens` | `(data: Uint8Array) → Token[]` | Deserialise token list |
| `token` | `(offset, length, nextChar) → Token` | Token constructor |

### Token

```ts
interface Token {
  readonly offset: number;   // Distance back (1..windowSize), or 0
  readonly length: number;   // Match length (0 = literal)
  readonly nextChar: number; // Literal byte after match (0..255)
}
```

### Parameters

| Parameter  | Default | Meaning |
|------------|---------|---------|
| windowSize | 4096    | Maximum lookback distance. |
| maxMatch   | 255     | Maximum match length. |
| minMatch   | 3       | Minimum match length for backreference. |

## Development

Tests run on our own
[`@coding-adventures/test-bootstrap`](../test-bootstrap/), so build that sibling
first (the `BUILD` file does exactly this):

```bash
npm ci --prefix ../test-bootstrap
npm run build --prefix ../test-bootstrap
npm ci
npm test                 # tests plus the coverage gate
```

### Coverage gate

`npm test` (the same as `npm run test:coverage`) requires at least **95% of lines and 95% of branches**, measured
by Node's built-in coverage. `tests/coverage_gate.mjs` passes Node the two
thresholds and then also fails if any file in `src/` (other than the re-export
only `index.ts`) is missing from the report, or is below 95% by itself. Node's
flags alone would report an empty measurement as 100%.

Before the tests run, the gate also fails if:

- `src/` holds anything but directories and regular `.ts` files (symlinks are
  rejected);
- a file in `src/` contains `node:coverage`, `@ts-ignore`, `@ts-nocheck` or
  `@ts-expect-error` (the `@ts-` comments in any letter case);
- `src/index.ts` holds anything but comments and `export ... from` statements;
- the `*.test.ts` files under `tests/` differ from `EXPECTED_TESTS` in the gate.

After the tests, it fails if any test failed, was cancelled, skipped or marked
todo, or if the passing test names differ from `tests/expected-tests.txt`. This
catches a test that calls `process.exit(0)`, which Node reports as success.
When you add, rename or remove a test, edit that file too.
