# wasm-leb128

LEB128 (Little-Endian Base-128) variable-length integer encoding for the
WebAssembly binary format.

## What is LEB128?

LEB128 packs 7 bits of data into each byte and uses the high bit (bit 7) as a
"more bytes follow" flag. Small numbers fit in one byte; large numbers use more.
This keeps the WASM binary format compact — most integers in a WASM module are
small.

```
Byte layout:
  bit 7 (MSB): continuation flag  — 1 = more bytes follow
  bits 0–6   : 7 bits of payload data
```

### Encoding example: 624485 (unsigned)

```
624485 = 0b10011000011101100101
Split into 7-bit groups (LSB first):
  group 0: 1100101 = 0x65  → with flag: 0xE5
  group 1: 0001110 = 0x0E  → with flag: 0x8E
  group 2: 0100110 = 0x26  → last byte: 0x26
Result: [0xE5, 0x8E, 0x26]
```

## Where Does This Fit?

This crate is part of the `wasm-*` family in the coding-adventures monorepo:

```
wasm-leb128         ← this package (integer encoding primitives)
wasm-types          ← WASM type system (i32, i64, f32, f64, funcref …)
wasm-opcodes        ← opcode definitions
wasm-module-parser  ← full binary module parser (uses all of the above)
wasm-simulator      ← execution engine
```

## API

```rust
use wasm_leb128::{decode_unsigned, decode_signed, encode_unsigned, encode_signed, Leb128Error};

// Decode unsigned: returns (value, bytes_consumed)
let (value, n) = decode_unsigned(&[0xE5, 0x8E, 0x26], 0)?;
assert_eq!(value, 624485);
assert_eq!(n, 3);

// Decode signed: sign-extends the final byte
let (neg, n) = decode_signed(&[0x7E], 0)?;
assert_eq!(neg, -2);
assert_eq!(n, 1);

// Encode unsigned
assert_eq!(encode_unsigned(624485), vec![0xE5, 0x8E, 0x26]);

// Encode signed
assert_eq!(encode_signed(-2), vec![0x7E]);

// Non-zero offset
let buf = [0x00, 0x00, 0xE5, 0x8E, 0x26];
let (value, n) = decode_unsigned(&buf, 2)?;
assert_eq!(value, 624485);
```

### Bounded decoding (`decode_unsigned_bounded` / `decode_signed_bounded`)

`decode_unsigned`/`decode_signed` decode into a full 64-bit value — right
for a genuinely 64-bit WASM field, but the overwhelming majority of the
binary format's integers are `u32` (every section size, vector count,
index, and string length). Narrowing the result yourself (`value as u32`)
would silently accept a value too big to fit instead of rejecting it — use
the `_bounded` variants instead, which take a `max_bits` width and enforce
the WASM spec's own two malformed-encoding rules for that width:

```rust
use wasm_leb128::{decode_unsigned_bounded, decode_signed_bounded};

// Non-minimal but in-budget (5 bytes is the max for a 32-bit field): fine.
let (value, n) = decode_unsigned_bounded(&[0x82, 0x80, 0x80, 0x80, 0x00], 0, 32)?;
assert_eq!((value, n), (2, 5));

// Overlong: one byte past the 32-bit budget -- "integer representation too long".
assert!(decode_unsigned_bounded(&[0x82, 0x80, 0x80, 0x80, 0x80, 0x00], 0, 32).is_err());

// Out of range: in-budget byte count, but the value (2^32) doesn't fit in 32
// bits -- "integer too large".
assert!(decode_unsigned_bounded(&[0x80, 0x80, 0x80, 0x80, 0x10], 0, 32).is_err());

// Signed: padding bits above `max_bits` must repeat the sign bit, not just be zero.
let (neg, n) = decode_signed_bounded(&[0xFF, 0x7F], 0, 32)?; // i32.const -1
assert_eq!((neg, n), (-1, 2));
```

`decode_unsigned` and `decode_signed` are themselves just
`decode_{unsigned,signed}_bounded(.., 64)` — a `u64`/`i64` is a 64-bit-wide
`uN`/`sN`, so they get the exact same overlong/out-of-range protection at
the native width, not a separate code path.

## Error Handling

```rust
let result = decode_unsigned(&[0x80, 0x80], 0); // unterminated
assert!(result.is_err());
println!("{}", result.unwrap_err()); // "LEB128 error at offset 0: unexpected end of data …"
```

`max_bits` must be at most 64 (every WebAssembly width is 1..=64). A wider
width is rejected with an `Err` before any byte is read, because the decoder
accumulates into a `u64`:

```rust
assert!(wasm_leb128::decode_unsigned_bounded(&[0x01], 0, 65).is_err());
```

## Verification

The six public operations are specified by
[`code/specs/wasm-leb128.warrant`](../../../specs/wasm-leb128.warrant), a
Warrant v1 document, with the prose contract in
[LEB01](../../../specs/LEB01-wasm-leb128.md). `tests/generated/warrant_evidence.rs`
is *generated* from it and `evidence.bindings` (never edit it; `BUILD` fails if
it drifts) and runs against the real exports:

- **examples:** the 624485 vector, the `u32`/`u64`/`i32`/`i64` extremes, a
  padded zero, `2^64`/`2^32`/`2^31` too large, an eleven-byte overlong input,
  truncation, empty input, offset out of range, width 0;
- **exhaustive suites:** every input of length 0 to 3 for each 64-bit decoder
  (16,843,009 inputs each), every one- and two-byte input at every width
  0..=64 for each bounded decoder, the ten-byte boundary, round trips over the
  `U64`/`I64` edge sets (also after every prefix and with every suffix of the
  `Bytes` domain), and the encoders against independent canonical models;
- **property and fuzz suites** for every claim, and **sabotage controls** that
  inject wrong consumed counts, dropped counts, success reported as an error,
  a missing error, a flipped result bit and a dropped last byte, and must fail.

`evidence/test-manifest.json` is written by that run; `assurance_report.json`
is derived from it (verdict `report-only`). What is *not* claimed: the
step-bound proofs are **not live** (the WIR front end cannot parse
`src/lib.rs`; `evidence/proof-manifest.json` records the blocker), the error
kind and offset are not observed (`Leb128Error` has no kind, so every error is
one Warrant case), and CWE-208 is recorded as not applicable because every
operand is public.

## Runtime capability conformance

The library is pure (`required_capabilities.json` declares no capabilities).
On Linux, the runtime test exercises the six free functions and the error
trait paths listed below under the
manifest-derived seccomp filter while an independent `strace` observer checks
attempted syscalls against the versioned runtime baseline (VER08b). Landlock
adds filesystem scoping where supported; this pure package receives no file
syscalls. The gate also runs 18 three-way negative controls, an environment
leak control, and a read-only, unprivileged Docker run with its own control.

`BUILD_linux` requires the observer and Docker ring to be live:

```bash
RCG_STRICT=1 RCG_REQUIRE_DOCKER=1 cargo test -p wasm-leb128 --test runtime_capability
```

Missing Docker/daemon or observer support fails that Linux lane. The plain
`BUILD` retains an optional platform smoke test; NOT-LIVE there does not qualify
a release. Runtime evidence covers exercised paths only. The known vDSO time
gap and static-analysis limits remain explicit; this gate alone does not
certify the package for publication (see VER35).

### Error traits and supplied formatter authority

`Leb128Error` also exposes caller-constructible `message: String` and
`offset: usize` fields, explicit `Display::fmt`, derived `Debug::fmt` and
`PartialEq::{eq, ne}`, and an `std::error::Error` implementation. These are
part of its callable surface alongside the six free functions; the type does
not implement `Clone`. The current effect certificate lists only the free
functions and does not establish complete trait, macro or callback analysis.

Formatting uses the sink the caller supplies through `fmt::Formatter`. That
sink may carry caller authority; the codec does not acquire an ambient file
grant or choose a native backend. Conditional callback effects must be modeled
by the independent analyzer and qualified consumer. The empty capability
declaration is preserved, without pretending every possible sink is pure.

The runtime exercise constructs memory-only recording/refusing sinks before
arming, then checks exact Display/Debug/pretty Debug output and escaping,
immediate refusal, refusal after seven bytes, `fmt::Error` propagation and no
callback after refusal. Inside the armed phase it also checks both equality
fields, decode-produced errors, `ToString`, Error source/defaults and standard
shared/mutable/owning downcasts. These std adapters/defaults belong to the
runtime closure; they are not generated package interfaces. This inventory is
not an exhaustive inventory of std blanket/auto traits or compiler/runtime
entry points. See [VER35k](../../../specs/VER35k-codec-trait-runtime-surface.md).

These are finite post-arm checks of the source-built validation target, not
installed-archive or native-startup coverage. Independent source-bound static
analysis, generated-interface policy, installed first-instruction confinement
and full closure/evidence binding remain blockers under #21184/#21161/#21189.
They add no Warrant proof, tier promotion or F13 pass.

## Development

The production library uses `no_std` with `alloc` and forbids unsafe code.
It retains the same Vec/String and Error/fmt types reexported by std; callers
still provide allocation and formatting sinks. Rust/Cargo 1.85 is the minimum
tested version; the qualification compiler remains pinned to 1.100.0. The
canonical empty-manifest capabilities module is compiled privately and is
included in the export. Its witness creates no host backend or authority.
These construction constraints and the existing lexical certificate do not
establish complete import, dependency, callback or effect analysis. See
[VER35an](../../../specs/VER35an-no-std-codec-boundary.md) and
[VER35ap](../../../specs/VER35ap-core-alloc-source-profile.md).

The crate export contains the pure library, its inline unit/doc tests and
selected assurance data. Runtime/Warrant host validation applications and
BUILD files stay in this monorepo. Cargo's normalized installed manifest must
have one library target and no external validation targets or dependencies;
see [VER35b](../../../specs/VER35b-wasm-leb128-export.md). Local archive creation
alone does not qualify a release. The exported `ASSURANCE.md` records the
report-only verdict, six tested behavior claims, twelve report-level assumptions
and an unapproved step-proof exemption. Every BUILD profile checks deterministic
regeneration. Independent artifact/source checks, complete public trait/callback
coverage, capability qualification and owner authorization are still required;
the trusted release gate's F13 remains unavailable.

Regenerate only through the renderer after reproducing the evidence/report:

```bash
python3 ../../../scripts/release_gate.py --repo-root ../../../.. assurance --package code/packages/rust/wasm-leb128
```

```bash
# Run tests (unit and doc tests; the generated evidence target is separate)
cargo test -p wasm-leb128 --lib
cargo test -p wasm-leb128 --doc

# Regenerate the Warrant evidence harness after editing the .warrant document
cargo run -p coding_adventures_warrant_grammar --example gen_evidence -- wasm-leb128

# Lint
cargo clippy -p wasm-leb128

# Everything CI runs, including the evidence, sabotage and report checks
bash BUILD
```

## Warrant corpus v2

`code/specs/fixtures/wasm-leb128-warrant-v2/` is the committed `warrant-corpus-v2` corpus of
`code/specs/wasm-leb128.warrant` (44 claims, 20 negative controls, one per bound fault), generated by
`rust/warrant-corpus-gen` and re-derived independently by `python/warrant-oracle`; its README says how
to regenerate it. The two encoder bound claims are split in two since VER04r D28 so that the
generator can emit all 44.

## Design Notes

- Uses `u64`/`i64` internally, which handles both 32-bit and 64-bit WASM values.
- Decoding works at an arbitrary byte offset — no need to slice the input first.
- All code is written in Knuth-style literate programming: algorithm walkthroughs,
  visual traces, and examples live inline with the source.
