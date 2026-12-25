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
npm test                 # the tests plus the coverage thresholds
```

### Coverage thresholds

`npm test` (the same as `npm run test:coverage`) requires at least **95% of
lines and 95% of branches** of `src/`, measured by Node's built-in coverage.

The script passes two `--test-coverage-include` patterns on purpose. Node applies
the filter to the compiled file and again to its source-mapped path, so
`src/**/*.ts` alone gives an **empty report that passes at 100%**. If you change
the patterns, check that the coverage table still lists `src/lz77.ts`.

The expected test names are declared in the `tests` list of the `unit` action in
the package's Kiln declaration shard (`CHANGELOG.d/kiln-*.json`). The Kiln npm
plugin's Judge compares the TAP results with that list. To add or rename a test,
append a new declaration shard; do not edit a text file.

**Temporary gap.** The per-file gate, test-name matching and the source rules
belong to that Judge (KILN22 slice 1d). Until the shadow job is required (KILN22
slice 2), lz77 has only Node's total 95/95 thresholds. So a source file that no
test loads, a test that calls `process.exit(0)`, a skipped test or a
`node:coverage` comment would currently pass, and nothing yet reads the
declared `unit` test list.
