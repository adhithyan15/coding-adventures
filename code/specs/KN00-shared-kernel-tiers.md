# KN00 — Shared kernel tiers (safe base, SIMD opt-in)

**Status:** draft. Nothing in this document is implemented. The owner-side
decisions are recorded in §12. SafeX has reviewed the SafeX-facing traits and
accepted them; its required changes and answers are in §2, §3, §6 and §10.
**Parents:** `BR11` §4A (not yet merged; PR #23616, which says "the kernel
design follows in its own specification"); `BR10` §3.5 and §3.9
(not yet merged; PR #23615); `SAFEX21` "The scan
behind the skip" (not yet merged; branch `feat/safex-v1`); `HFI00` §13.1; B06; VER07; `CLAUDE.md` rules 16–20.
**Consumers:** Venture packages; SafeX through its own adapter crate.

**Placement: a new spec, not a BR11 section.** SafeX must not depend on Venture
documents, BR11 already defers to a separate spec, and BR11 should keep only the
performance thresholds.

## 0. What existed when this was written (2026-12-26)

- No SIMD intrinsics in any package on `origin/main`. The only `core::arch`
  use is `memory_size` in `code/packages/wasm/microbenchmark`.
- No `safex-simd-optin` crate on any branch. It is a SafeX phase-2 backlog item.
- What exists is the seam: `trait StartScan` with safe `SafeScan`
  (`safex-vm/src/skip_scan.rs`), `conformance::check_start_scan`, broken-scanner
  negative controls, and two injection routes (checked, trusted). `safex-vm`,
  `-lang`, `-std`, `-regex` are `#![forbid(unsafe_code)]`.
- No Miri job, sanitizer run or unsafe ratchet for any SIMD code (there is
  none). Miri blocks PRs only for `lang-runtime-core` and `dynval-runtime`
  (`.github/workflows/lang-runtime-safety.yml`).
- No CPU detection is injected anywhere. `ca-capability-analyzer` treats
  `is_x86_feature_detected!` as a plain macro and `__cpuid` as informational
  (VER08a §3.3), and the capability taxonomy (spec 13) has no CPU category.

The design follows the owner's direction: a base package that forbids unsafe
code, a separate opt-in package that may use SIMD, and extra Miri checks on the
opt-in package. SafeX has built the seam; the opt-in package and its checks are
still to be built.

## 1. Rules

1. A base kernel crate is `#![forbid(unsafe_code)]`, has no dependencies, is
   complete, and meets the full BR10 bar.
2. An opt-in crate implements the same traits with `std::arch`. No third-party
   code. No cargo feature on the base turns it on.
3. No library selects an implementation. The application links the opt-in crate
   and injects it (rules 16, 17). No global, no lazy static, no registry.
4. A SIMD kernel returns bit-identical results to the portable one for every
   input the contract admits.
5. **Admission bar.** A SIMD kernel is admitted only if, against the best
   portable version, it is at least 1.5x faster on the kernel **and** at least
   10% faster end to end on a named benchmark of the consuming package (BR11
   for Venture, `safex-bench` for SafeX). Both must hold. Otherwise there is no
   `unsafe` to own.

## 2. Crates

Two kernel families (bytes and pixels), plus the CPU pair.

| crate (`code/packages/rust/`) | tier | unsafe | content |
|---|---|---|---|
| `kernel-bytes` | base | forbid | `ByteSet`; find in / not in a set; count UTF-8 scalars; validate classes; newline transform; Latin-1 to UTF-8; Adler-32 (later CRC-32, base64); conformance suite |
| `kernel-bytes-simd` | opt-in | SIMD only | same trait |
| `kernel-pixels` | base | forbid | IDCT/FDCT, chroma upsample, YCbCr/RGB, palette expand, PNG unfilter, source-over, later resize; conformance suite |
| `kernel-pixels-simd` | opt-in | SIMD only | same trait |
| `kernel-cpu` | opt-in | tokens | `CpuReport`, `CpuProbe`, feature tokens, pure tier selection |
| `kernel-cpu-host` | host | `cpuid`, `xgetbv` | the only production `CpuProbe` |
| `safex-simd-optin` (SafeX's) | adapter | forbid | `StartScan` over any `K: ByteKernels` |

DCT and filters start as modules of `kernel-pixels`. Each extra crate pair costs
a BUILD, a Miri job and a review lane; split only when a consumer needs one
without the other or a crate outgrows review.

Dependency direction:

```text
image-codec-jpeg, http1, css-lexer ...  ->  kernel-bytes / kernel-pixels
kernel-*-simd    ->  kernel-* (base), kernel-cpu
kernel-cpu-host  ->  kernel-cpu
application      ->  consumers + kernel-*-simd + kernel-cpu-host
safex-simd-optin ->  safex-vm, kernel-bytes (dev: kernel-bytes-simd)
safex-vm         ->  nothing
Venture          ->  never a safex-* crate
```

The adapter is a library, so it is generic over `K: ByteKernels` and links no
SIMD code (rule 3). Its tests use `kernel-bytes-simd`; the application links
that crate and passes the kernel in.

## 3. Trait shape

```rust
// kernel-bytes, forbid(unsafe_code)

/// 256-bit set with the two nibble tables a shuffle-based scan needs.
/// `bits` is the set. The tables only propose candidates unless `exact`.
pub struct ByteSet { bits: [u64; 4], lo: [u8; 16], hi: [u8; 16], exact: bool }

impl ByteSet {
    /// Any 256 bits, continuation bytes included. `const fn`, so fixed
    /// classes (tchar, field-value) cost nothing at run time.
    pub const fn from_bits(bits: [u64; 4]) -> Self;
}

pub trait ByteKernels: core::fmt::Debug + Sync {
    /// First index whose byte is in `set`. Exact, not merely "no later than".
    fn find_in(&self, hay: &[u8], set: &ByteSet) -> Option<usize> {
        portable::find_in(hay, set)
    }
    /// First index holding one of 1 to 3 bytes. Compares only, no tables.
    fn find_any_of(&self, hay: &[u8], needles: &[u8]) -> Option<usize> { /* portable */ }
    fn find_not_in(&self, hay: &[u8], set: &ByteSet) -> Option<usize> { /* portable */ }
    fn count_scalars(&self, hay: &[u8]) -> usize { /* non-continuation bytes */ }
    fn append_normalised(&self, src: &[u8], out: &mut Vec<u8>) { /* CRLF, CR -> LF */ }
    fn append_latin1_as_utf8(&self, src: &[u8], out: &mut Vec<u8>) { /* portable */ }
    fn adler32(&self, state: u32, data: &[u8]) -> u32 { /* portable */ }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Portable;
impl ByteKernels for Portable {}
```

```rust
// kernel-pixels: every call does a row or a batch, never one pixel
pub trait PixelKernels: core::fmt::Debug + Sync {
    fn idct_islow(&self, coefficients: &[[i16; 64]], quant: &[u16; 64],
                  out: &mut [u8], stride: usize) -> Result<(), ShapeError>;
    fn upsample_h2v2(&self, near: &[u8], far: &[u8], out: &mut [u8]) -> Result<(), ShapeError>;
    fn ycbcr_to_rgba(&self, y: &[u8], cb: &[u8], cr: &[u8], out: &mut [[u8; 4]]) -> Result<(), ShapeError>;
    fn expand_palette(&self, indices: &[u8], palette: &[[u8; 4]; 256], out: &mut [[u8; 4]]) -> Result<(), ShapeError>;
    fn unfilter_row(&self, filter: PngFilter, bpp: Bpp, prior: &[u8], row: &mut [u8]) -> Result<(), ShapeError>;
    // every method has a portable default body
}
```

**A nibble-table hit is a candidate, not a member.** A shuffle classification
with 8-bit bucket masks represents a 256-bit set exactly only when the set has
at most 8 distinct row patterns (a row is the 16 membership bits of one high
nibble). SafeX lead sets span up to 12 high nibbles. A SIMD `find_in` must
therefore either confirm each flagged lane against `bits` before returning it,
or fall back to the portable code when `from_bits` found the set not exactly
representable. The tables must never miss a member.

**Cost of building a set.** `from_bits` is a `const fn` with a measured cost
bound written in this spec. No implementation exists, so there is no figure
yet: the change that adds `kernel-bytes` measures it and records the bound here,
and does not merge without it.

Why a trait with default bodies, not a struct of `fn` pointers: an accelerated
type overrides only what it speeds up, and fn items with `#[target_feature]` do
not coerce cleanly into plain `fn` pointers without wrappers.

**Cost of dispatch.** Consumers write
`fn parse<K: ByteKernels + ?Sized>(input: &[u8], kernels: &K)`. One signature
serves both forms:

- default: `&Portable`, monomorphised and inlined, zero cost;
- accelerated: `&'static dyn ByteKernels` (or a concrete type) from the
  application.

A `#[target_feature]` function cannot inline into a caller without the feature,
so for detected tiers generics buy nothing: the indirect call is paid per chunk
either way. It is negligible for row and block batches. For short tokens (3 to
20 bytes) the SIMD implementation must test the length first and run portable
code inline; the `tiny` fixture of BR11 §2 watches this. Byte-at-a-time and
pixel-at-a-time methods are forbidden by this spec.

`parse(input)` may remain as `parse_with(input, &Portable)`: `Portable` is pure
computation, not a host backend.

**Who is trusted.** A wrong index cannot break memory safety in a consumer
(consumers are safe code and use `get`, BR10 S-NP), but a late delimiter can
change meaning (CWE-436, header smuggling). An injected kernel is therefore in
the consumer's trusted base, and the evidence is §5. Consumers bounds-check
every returned index and treat an impossible one as an internal error.

## 4. CPU features as a capability

What actually needs detection is small:

| target | baseline, no detection | detected |
|---|---|---|
| x86_64 (Linux, BSD, macOS, Windows) | SSE2 | SSSE3, SSE4.1, AVX2 |
| aarch64 with `neon` (the std targets) | NEON | nothing |
| wasm32 | portable (no wasm SIMD yet, §12) | nothing |
| anything else | portable | nothing |

```rust
// kernel-cpu
pub struct CpuReport { pub ssse3: bool, pub sse41: bool, pub avx2: bool }

/// # Safety
/// An implementation never reports a feature this machine cannot execute,
/// including operating-system support for its register state.
pub unsafe trait CpuProbe { fn report(&self) -> CpuReport; }

/// Proof that AVX2 may be executed. The field is private.
#[derive(Clone, Copy)] pub struct Avx2(());
impl Avx2 {
    pub fn at_compile_time() -> Option<Self>;          // cfg!(target_feature)
    pub fn from_probe(p: &dyn CpuProbe) -> Option<Self>;
}

/// Pure and safe: which tier would a report select?
pub fn plan(report: &CpuReport) -> Tier;   // Portable | Sse2 | Ssse3 | Avx2
```

- **Why `unsafe trait`.** A lie here executes an illegal instruction. The
  promise has to be visible in the source and to review.
- **The real probe** (`kernel-cpu-host`) reads `cpuid` and, for AVX2, checks
  OSXSAVE and XCR0 itself. It does not use `is_x86_feature_detected!`, which
  reads ambient state through a process-global cache (SafeX
  asked to avoid memchr-style global detection).
- **Capability.** Querying the CPU is a host service (rule 17), so it is a
  capability: **`cpu:read`**. `kernel-cpu-host` declares it; no other crate in
  this design does, and libraries receive a `CpuProbe` or a token instead.
  Neither spec 13 nor `ca-capability-analyzer` has this category today, so the
  analyzer cannot see CPU detection:
  [issue #23603](https://github.com/adhithyan15/coding-adventures/issues/23603).
  `kernel-cpu-host` does not land before the taxonomy and analyzer do.
- **Tests.** `plan` is tested on all eight reports, including inconsistent ones
  (AVX2 without SSSE3 selects a lower tier). Selection with a fake probe is
  tested without executing a kernel. All-false must give `Portable` or the
  compile-time baseline.
- **Fault "claimed but absent".** A negative-control test builds a token from a
  lying fake on a build without AVX2 and calls a kernel under Miri, which
  reports `calling a function that requires unavailable target features: avx2`
  (verified, appendix). The job requires that failure.

## 5. Unsafe code: keep it to two places

On current Rust (`#[target_feature]` safe fns, and value intrinsics safe inside
them), only two operations need `unsafe`:

1. **memory**, in one `mem` module per architecture, taking array references:

```rust
#[inline]
#[target_feature(enable = "sse2")]
pub(super) fn load16(src: &[u8; 16]) -> __m128i {
    // SAFETY: `src` is 16 readable bytes and `loadu` needs no alignment.
    unsafe { _mm_loadu_si128(src.as_ptr().cast()) }
}
```

2. **entry**, one call per kernel per detected tier, justified by the token held
   in the receiver.

Everything else is safe code over `as_chunks::<16>()` / `<32>()`, with the
remainder handled by the portable function or a zero-padded stack block. Bounds
are then enforced by the type of the load, on every target, including those Miri
cannot check.

Banned: `asm!`; `get_unchecked`; pointer arithmetic; `from_raw_parts`; aligned
load/store intrinsics; gather, scatter and masked loads; reading past a slice,
including the "it cannot cross a page" trick.

Required: S-UNSAFE host tier (`undocumented_unsafe_blocks`,
`multiple_unsafe_ops_per_block`, `unsafe_op_in_unsafe_fn`);
`banned_construct_exceptions: unsafe_code` with a justification; a ratchet that
allows `unsafe` only in `mem*` and `entry*` files and only shrinks in count.

**CWE declaration** (opt-in crates): 119, 125, 787 (out of bounds: array-typed
loads, Miri, ASan, lengths 0/1/lane edges); 758 and 676 (target features,
intrinsic misuse); 682 (overflow and saturation differences: differential
tests); 436 (kernels disagree: conformance suite); 416 and 476 excluded with
reason (no raw pointer outlives a call).

## 6. Equivalence: the safety argument

The base crate exports `conformance::check(&dyn ByteKernels)` (and the pixel
twin), following `check_start_scan`. Every implementation, portable included,
runs it at every tier the runner has. A `plain` one-element-at-a-time reference
inside the suite is the oracle, so portable chunked code is checked too.

| domain | method |
|---|---|
| Latin-1 byte, CR/LF cases, class membership of each byte at each lane position | exhaustive |
| YCbCr triple (2^24), Paeth `(a,b,c)` (2^24) | exhaustive, through the row API |
| lengths | 0, 1, lane-1, lane, lane+1, 2·lane±1, 3·lane+1, for lane 16 and 32 |
| alignment | every sub-slice start 0..32 of an exact-size allocation |
| page edges | exact-size heap buffers under Miri and ASan, where one byte over is an error |
| sets, text, IDCT blocks, filters | seeded random, repo-style `tests/fuzz_targets.rs` (no cargo-fuzz) |
| sets the nibble tables cannot represent exactly | a seeded family with 9 to 16 distinct row patterns, with near misses in the text |
| scan start | non-zero `from`, in every adapter suite |
| IDCT extremes | every coefficient at `i16::MIN/MAX`, quant `u16::MAX`, all-zero AC |

**Negative controls** (SafeX's "liar" pattern): test-only kernels that find one
byte late, skip the tail, miscount continuation bytes, saturate where the
reference wraps, swap two lanes, or return a table candidate without confirming
it (the analogue of SafeX's `Fault::ChunkStart`). The suite must reject each.

**Miri** (blocking on the opt-in crates), in this order:

| run | covers |
|---|---|
| x86_64 default | SSE2 |
| x86_64 with `RUSTFLAGS=-Ctarget-feature=+avx2,+ssse3,+sse4.1` | SSSE3, SSE4.1, AVX2 (without the flags Miri reports them absent and the tests silently skip: assert the tier that ran) |
| `--target aarch64-unknown-linux-gnu` | NEON loads, compares, table lookups, widening multiply, `vld3`/`vst4` |

Gaps found by probe (nightly 2026-12-25; the repo pins 2026-11-10, which must be
re-probed): NEON `vqrdmulh`, `vqmovun`, `vqmovn_u16`, `vrhadd`, `vabd`,
`vrshrn`; **all wasm simd128 intrinsics tried**; `cpuid`. Handling:

- prefer a supported intrinsic sequence where it costs nothing;
- otherwise a `cfg(miri)` lane-by-lane shim in the `ops` module. Miri then
  checks memory use and control flow, and only the native tests check the
  intrinsic itself. Each shim is listed;
- wasm (when wasm SIMD is added): no Miri. Array-typed loads carry the bounds
  argument (an out-of-bounds read inside linear memory does not trap), and the
  native differential tests run in a wasm engine;
- never report a skipped test as a pass: each job prints and asserts its tier.

Also: nightly AddressSanitizer run of the conformance and fuzz tests; native
test lanes on x86_64 (baseline and AVX2) in CI, and aarch64 on the owner's Mac
(§6.2); `/security-review` on any change to a SIMD crate.

### 6.1 Coverage gaps (CLAUDE.md rule 19)

These are gaps. No report, job summary or assurance record may show any of them
as a pass.

| gap | what stands in | what stays unchecked | condition |
|---|---|---|---|
| NEON intrinsics Miri does not support | `cfg(miri)` lane-by-lane stand-ins, each listed in the crate README | Miri never executes the real intrinsic | native differential tests run on aarch64 |
| wasm simd128 under Miri | nothing under Miri; array-typed loads | all Miri checking of wasm SIMD code | native differential tests run on wasm; applies once wasm SIMD exists |
| `cpuid` under Miri | native tests of `kernel-cpu-host` | Miri checking of the probe | — |
| no aarch64 CI lane | verification runs on the owner's Mac (§6.2) | automatic checking of NEON code on each change | a NEON kernel is **not admitted** without a passing Mac report for its exact code |
| CPU detection invisible to the analyzer | review | `cpu:read` enforcement | [#23603](https://github.com/adhithyan15/coding-adventures/issues/23603) |

### 6.2 ARM verification on the owner's Mac

The aarch64 NEON verification machine is the owner's Mac mini (Apple Silicon,
macOS). It can be attached to a session through Remote Control, or the owner can
run the documented commands. It is not needed until a NEON kernel exists. It is
also a macOS data point for portability.

**What to run**, from a clean checkout of the commit under test, for every
`*-simd` crate. The crates do not exist yet; the pull request that adds the
first NEON kernel adds the exact script.

1. Native differential and conformance suites, in release and with overflow
   checks on, at every NEON tier (today one: baseline NEON), against the
   portable code: `cargo test -p <crate> --release`.
2. Miri with the NEON stand-ins: `cargo +<pinned nightly> miri test -p <crate>`.
3. Benchmarks (§8): portable, NEON and reference. The admission bar of §1
   applies to the figures from this machine for a NEON kernel.

**Evidence.** The run writes one report per crate, committed under
`code/specs/data/kernel-neon-verification/`, one file each so that concurrent
changes do not collide. It records:

- the tested commit, that the tree was clean, and the git tree hashes of the
  kernel crates tested (base and SIMD) and of the lockfile;
- machine model, CPU, OS version, `rustc` and Miri nightly versions, date;
- per suite: tests run, passed, failed and skipped, and the tier that ran;
- each Miri stand-in used;
- benchmark results.

It records no serial number, host name, user name or local path.

**Gate.** A NEON kernel may not be admitted until a passing Mac report exists
for its exact commit. Because the report is committed after the tested commit,
and merging may rewrite commit IDs, a checker accepts it only if the recorded
tree hashes equal those of the code being merged. Any change to a tested crate
or the lockfile needs a new run. A skipped suite is not a pass.

**Open question.** A self-hosted runner on the same machine could make this a CI
lane. Whether to do that, and how to isolate it from untrusted pull requests, is
not decided.

## 7. Determinism

- Kernel traits carry integers only. No float kernel.
- Fixed-point colour conversion and IDCT, with rounding and wrap/saturate stated
  in each method's doc. The reference is libjpeg's `islow` IDCT and its
  16-bit colour constants, so the same oracle serves BR11 and correctness.
- SIMD intermediate widths must not change results. Where 16-bit lanes would
  overflow on hostile coefficients, use 32-bit lanes or a range test that falls
  back to portable.
- The JPEG codec moves to integer arithmetic, libjpeg `islow`-compatible, in
  its base code, so both tiers are bit-identical. It is a separate
  `image-codec-jpeg` change after #23315 merges:
  [#23604](https://github.com/adhithyan15/coding-adventures/issues/23604).
  Output pixels change by rounding against the float path, so it carries its
  own reference tests. No JPEG SIMD kernel is admitted before it.

## 8. Benchmarks (BR11 §2)

`tests/microbenchmarks.rs` in each kernel crate, `harness = false`; tiny,
typical and large fixtures; three columns: portable, each SIMD tier, reference.
References are test-only, in `venture-parity-refs`: `memchr` and `httparse` for
scans, libjpeg-turbo (SIMD on and `JSIMD_FORCENONE=1`) for pixel rows, libpng,
zlib. Instructions are not time for SIMD (BR11 §5), so acceptance is paired wall
clock. Each row names the tier that actually ran. SIMD tiers are judged at 1.5x
of SIMD C. Admission is by the bar in §1 rule 5.

## 9. Recurring loops

"Now" is what the loop is today. "Base first" means a safe change gets most of
the win.

| kernel | where (branch) | now | verdict |
|---|---|---|---|
| YCbCr to RGBA | `image-codec-jpeg` `decoder.rs::to_rgba`, `color.rs::ycbcr_to_rgb`/`clamp_u8` (jpeg-hardening) | float, `round()` per sample: to_rgba 19% + roundf 23% | base first, then SIMD |
| chroma upsample | `image-codec-jpeg` `upsample.rs::Plane::expand_row` | a checked lookup per pixel: 24% | base first, then SIMD |
| IDCT / FDCT | `idct.rs::Idct::transform` (8%); `encoder.rs::encode_block`, `quantize.rs::quantize` | float | integer base, then SIMD |
| entropy bits | `entropy.rs::BitReader::read_bits`/`next_byte`, `decode_huffman_symbol` | bit at a time (~13%) | base only (bit buffer, table); find-0xFF could use `find_in` |
| delimiter find | `http1-client` `lib.rs::head` (`position == b'\n'`), `http1` `split_head_lines` (hardening/no-half-close) | byte loop | `find_in` |
| token / value bytes | `http1-client` `is_token_byte` (`contains` over a list), `visible` checks near lines 619–670; `url-parser` `is_unreserved`, `percent_encode`/`decode` | per byte | `ByteSet`, `find_not_in` |
| start-of-match scan + scalar count | `safex-vm` `skip_scan.rs::find`, `count` (feat/safex-v1) | safe chunk loop | adapter, §10 |
| CSS tokenising | `lexer` `grammar_lexer.rs::try_skip`, `try_match_token_in_group`; `css-lexer` (css-lexer-fallible) | regex per position, 25x to 32x `cssparser` | **not a SIMD problem.** Rewrite the matcher first; then whitespace, comment, name scans can use `ByteSet` |
| HTML tokenising | `html-lexer`, `state-machine` | per-character machine | same: only the text-run skip, later |
| UTF-8 validation / lossy | `venture-browser-core` `from_utf8_lossy`; `http1` `from_utf8` | std | **keep std** |
| CR/LF normalise, Latin-1 to UTF-8 | no hot site found in the Venture closure | — | add when encoding support lands |
| integer parsing | `http1` `.parse`, `url-parser` `parse_port` | tiny inputs | no kernel |
| PNG filters | `png/src/lib.rs` `paeth_predictor`, unfilter `match` ~line 508 | per byte, indexed | base first; SIMD later (encode side: `venture-browser-cairo` depends on `png`) |
| Adler-32, CRC-32 | `deflate::adler32`, `png::crc32` | scalar | later; CRC needs PCLMUL, a separate decision |
| inflate | `deflate` `read_bits`, `decode_symbol`, `copy_back_ref` (byte `push`) | per byte | base only (`extend_from_within`, bit buffer) |
| LZW | `lzw/src/lib.rs` (gif-lzw-width) | serial | no SIMD; GIF already at parity |
| palette expand | `image-codec-gif` `decoder.rs::parse_image` | per pixel | kernel candidate, low payoff |
| nearest palette colour | `image-codec-gif` `encoder.rs::nearest_palette_index` | linear search | algorithm first |
| compositing | `paint-palette-blend` `blend_rgba_scanline`, `blend_solid_span`; Venture composites in Cairo | per pixel | not in Venture's hot path today |
| resize | `image-geometric-transforms` `sample_bilinear`, `scale` | float per pixel | no Venture consumer seen |
| base64 | `base64` `encode_into`, `decode` | scalar | no Venture consumer seen |

Line references are from reading the source; percentages are the 2026-12-26
baseline (JPEG branch, 4:2:0 photograph; 490M instructions against libjpeg-turbo
44.5M). No kernel here has been benchmarked in isolation.

## 10. SafeX-facing traits

Reviewed by SafeX: the traits are accepted.

```rust
// safex-simd-optin: owned by SafeX, forbid(unsafe_code), links no SIMD code
#[derive(Debug)]
pub struct KernelScan<K: ByteKernels + 'static>(&'static K);

const HEAD: usize = 9; // matches SafeX's built-in scan

impl<K: ByteKernels + RefUnwindSafe> StartScan for KernelScan<K> {
    fn scan(&self, hay: &[u8], from: usize, max_bytes: usize, set: &LeadSet) -> Scanned {
        // end    = min(from + max_bytes (saturating), hay.len()); window = hay[from..end]
        // the first HEAD bytes of the window: one at a time, against `set`
        // then, for the rest of the window:
        //   set.few() is 1 to 3 bytes -> K.find_any_of(rest, few)   // no tables
        //   otherwise                 -> K.find_in(rest, &ByteSet::from_bits(set.bits()))
        // no hit: if end < hay.len(), back up to a scalar boundary; else land at end
        // scalars = K.count_scalars(&hay[from..landing])
    }
}
```

What SafeX needs from the kernels:

| need | method | contract |
|---|---|---|
| first byte of a set of 1 to 3 | `find_any_of` | exact first hit; builds no tables |
| first byte in a larger set (ranges, or 256 bits) | `find_in` | exact first hit (stronger than "never late") |
| scalar count | `count_scalars` | exact |
| later: first byte outside an ASCII set | `find_not_in` | exact |

`safex-vm` keeps its own contract (early stop allowed, late stop not, count
exact) and its own `conformance::check_start_scan`. The adapter's tests run it,
and the §6 suite, at every tier of `kernel-bytes-simd`. `safex-vm` gains no
dependency.

Settled in review:

1. **Set preparation.** The adapter branches on `set.few()`: 1 to 3 bytes use
   the compare kernel and build no tables. It scans the first 9 bytes one at a
   time before using any kernel (§3, short inputs). `ByteSet::from_bits` is a
   `const fn` with a measured cost bound (§3). If table building still
   dominates, the fix is a future SafeX-side prepare-once hook in `StartScan`,
   which is out of KN00's scope.
2. **The count.** The safe recount stays on both routes: `scalars` is SafeX's
   budget meter, and `Usage` must be bit-identical with the skip on or off. A
   trusted scanner waives only the "never late" re-read. The adapter must still
   return an exact `scalars`, through `K::count_scalars`. If the recount is the
   bottleneck, the fix is a faster safe count inside `safex-vm`.
3. **Lifetimes.** `&'static` stays, matching the current API
   (`with_start_scan(&'static dyn StartScan)` and `with_trusted_start_scan`).
   For a kernel selected at run time, the application calls `Box::leak` once at
   its boundary. The kernel types hold only zero-sized tokens, so this
   allocates nothing.
4. **Set input.** `ByteSet::from_bits` takes `LeadSet::bits()` directly. It is
   generic, so it does not assume continuation-byte bits are clear; SafeX
   rejects such landings itself. With no hit, the adapter backs up to a scalar
   boundary only when the window ends inside `hay`. The window starts at
   `from`, which may be non-zero.
5. **Name.** The adapter crate is `safex-simd-optin`.

## 11. Migration, ordered by measured payoff

| # | step | expected |
|---|---|---|
| 1 | JPEG base fixes: integer colour and IDCT (#23604), row-wise upsample, bit buffer (no new crate) | the largest part of the 8x to 11x gap; no unsafe |
| 2 | move those rows behind `PixelKernels`; `kernel-cpu(-host)`; `kernel-pixels-simd` for colour, upsample, IDCT | the reason to own unsafe at all |
| 3 | `kernel-bytes` + `-simd`, with SafeX's adapter as first consumer (the seam and suite already exist) and http1-client second | SafeX scan throughput; small for HTTP, whose 5x to 7x is mostly owned strings |
| 4 | PNG unfilter, Adler-32, GIF palette expand | when a benchmark shows it |
| 5 | CSS and HTML class scans | only after the lexer rewrite |

Step 3 can run beside step 1 if SafeX is waiting; it is also the cheaper trial
of the whole pipeline. Each step records base and SIMD ratios first.

## 12. Decisions

| # | question | decision |
|---|---|---|
| 1 | admission bar | at least 1.5x on the kernel **and** at least 10% end to end on a named benchmark of the consuming package (BR11 for Venture, `safex-bench` for SafeX) |
| 2 | JPEG arithmetic | integer, libjpeg `islow`-compatible; separate change after #23315 (#23604) |
| 3 | CPU detection | a `cpu:read` capability category, not an exception (#23603) |
| 4 | crate split | two kernel families now: bytes and pixels |
| 5 | Miri coverage | stand-ins for unsupported NEON intrinsics and no Miri for wasm are accepted, provided native differential tests run on those targets; both recorded as gaps (§6.1) |
| 6 | aarch64 verification | the owner's Mac mini, by Remote Control or documented commands (§6.2); a self-hosted runner as a CI lane is **open** |
| 7 | wasm SIMD | not now: wasm uses the portable code; wasm SIMD later |

## Appendix: what Miri interpreted

Probed one intrinsic group per process with `cargo miri run`, nightly 1.103.0
(2026-12-25). The repository pins 2026-11-10, which must be probed again before
a job relies on this list.

- x86_64 default: SSE2 groups pass; SSSE3, SSE4.1, AVX2, PCLMUL, SHA and SSE4.2
  are reported as not detected. With `-Ctarget-feature` those groups pass.
- A 16-byte load from a 15-byte array is reported as undefined behaviour.
- Calling an AVX2 function without the feature is reported.
- aarch64 cross-interpretation: compares, `vmaxvq`, `vshrn`, `vqtbl1q`,
  `vmull`/`vmlal`, `vld3q`/`vst4q`, `vcntq`, `vqaddq_u8` and `vpaddq` pass; the
  gaps are listed in §6.
- wasm32-wasip1 with `+simd128`: `bitmask`, `swizzle` and `q15mulr` are
  unsupported.
- `__cpuid`: unsupported (inline assembly).
