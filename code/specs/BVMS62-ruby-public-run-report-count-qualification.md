# BVMS-62 — Qualify Ruby's public `RUN_REPORT` count guard

**Status:** Implemented and validated locally; exact-head root/Astra review remains pending.
**Tracking issue:** [#20895](https://github.com/adhithyan15/coding-adventures/issues/20895)
**Source candidate:** shared language-core decoder PR tree `a777c916b7e35c53c48115712e3ef29d115e8ec9`
**Protocol contract:** [BVM01](BVM01-board-vm-protocol.md), `RunReport`.
**Core contract:** [BVMS49](BVMS49-language-core-run-report-count.md).

## Goal and scope

BVMS49 bounds the Rust language-core `RUN_REPORT.return_count` decoder and
qualifies its Python consumer, while leaving Ruby explicitly out of scope until
a separate review. This proposal defines that separate Ruby consumer check.
It qualifies only the existing public Ruby native-session wire decoder through
a real Ruby extension built from the reviewed source candidate. It does not
change decoder behavior or add an FFI entry point.

The Ruby extension's `CodingAdventures::BoardVM::Native::Session#decode_response`
method calls `decode_wire_response`; the error boundary raises `RuntimeError`
with the `LanguageCoreError` debug variant in the message. The high-level
`Connection#dispatch_protocol_frame` also delegates to this method, but this
bounded slice uses the direct exported method to keep transport behavior out of
the decoder assertion. The Ruby extension exports no raw-frame semantic
decoder, so there is no Ruby raw-input test or raw-path claim.

This proposal does not broaden BVMS49's historical scope statement. It adds a
new, separately reviewable Ruby consumer qualification.

## Fixed independent wire vectors

Tests embed the fixed wire bytes below. They must not call the Rust/shared
`encode_frame` or `encode_wire_frame` implementation to create their own input.
The vectors were independently derived from BVM01's little-endian frame
fields, CRC-16/CCITT-FALSE (initial value `0xffff`, polynomial `0x1021`, no
reflection, xor-out `0`), COBS encoding, and the single zero delimiter.

A CRC-corrupted copy of the bounded `COUNT_EIGHT_NO_VALUES` vector is the
outer-frame negative control and must fail with `Protocol(BadCrc)`. Its
intact counterpart must reach the semantic count check after CRC validation.
Do not send a maximum `return_count` through this allocating public decoder:
BVMS49's allocation rule forbids that regression shape even against the
correct implementation.

| Case | Report content | Raw frame hex (including CRC) | COBS wire hex (including delimiter) | Expected semantic result |
| --- | --- | --- | --- | --- |
| `VALID_ZERO` | response flag; `RUN_REPORT`; request 11; program 7; halted; 1 instruction; 2 ms; zero stack/handles; count 0; no value bytes | `0102090b000e0700000100000002000000000000fee1` | `050102090b030e0701020101010202010101010103fee100` | decoded `kind=run_report`, `return_count=0`, `returns=[]` |
| `VALID_ONE_UNIT` | same header; count 1; one `Value::Unit` tag byte (`00`) | `0102090b000f0700000100000002000000000001001a88` | `050102090b030f0701020101010202010101010201031a8800` | decoded `kind=run_report`, `return_count=1`, `returns=[{kind: unit, value: nil}]` |
| `COUNT_TWO_ONE_UNIT` | same header; count 2; one `Value::Unit` tag byte (`00`) | `0102090b000f07000001000000020000000000020049dd` | `050102090b030f07010201010102020101010102020349dd00` | `RuntimeError` message includes `RunReturnCountExceedsPayload` |
| `COUNT_ONE_TRUNCATED_BOOL` | same header; count 1; one bool tag (`01`) but no bool byte | `0102090b000f0700000100000002000000000001013b98` | `050102090b030f0701020101010202010101010501013b9800` | `RuntimeError` message includes `Protocol(InputTooShort)` after count admission |
| `COUNT_EIGHT_NO_VALUES` | same header; count 8; no value bytes | `0102090b000e0700000100000002000000000008f660` | `050102090b030e0701020101010202010101010408f66000` | `RuntimeError` message includes `RunReturnCountExceedsPayload` |

`COUNT_TWO_ONE_UNIT` has a valid outer frame and only one remaining value tag
for a declared count of two. A decoder that skips count admission and instead
begins reading values reaches the named `InputTooShort` protocol error. This
provides a safe semantic discriminator for the guard-removal control without a
count-sized allocation.

## Public Ruby assertions

Add focused Minitest coverage to the existing `board_vm` package test suite:

1. Load the package's real `CodingAdventures::BoardVM::Native::Session` and call
   its public `decode_response` method with each binary string vector.
2. Assert `VALID_ZERO` and `VALID_ONE_UNIT` decode to `kind=run_report` and the
   exact return counts/value list shown above. These known-good cases prove the
   call reaches the real decoder and verify its small-count result shape.
3. For `COUNT_TWO_ONE_UNIT` and `COUNT_EIGHT_NO_VALUES`, assert the exception
   class is `RuntimeError` and the message contains the exact
   `RunReturnCountExceedsPayload` variant. A generic error, `InputTooShort`, a
   process exit, or a successful result does not pass.
4. For `COUNT_ONE_TRUNCATED_BOOL`, assert `RuntimeError` and the
   `Protocol(InputTooShort)` message. Its count fits the one remaining value
   tag, so this confirms ordinary value decoding still refuses a truncated
   value after count admission.
5. Flip one CRC byte in a copy of `COUNT_EIGHT_NO_VALUES` and assert the error
   contains `Protocol(BadCrc)`, not the count error. Keep this control
   separate from the semantic count cases.
6. Keep all public decoder vectors small and bounded. Never test a maximum
   count against an allocating public decoder or run a maximum-count
   reserve-before-check mutant; the reservation may occur before truncated
   value bytes are examined.

The Ruby surface accepts wire bytes only. These assertions do not stand in for
Rust raw-frame tests, generic malformed-value coverage, value ownership, session
correlation, or transport lifecycle behavior.

## Bounded guard-removal control

Run one isolated source mutation after the primary test passes. In a separate
source/build copy, remove or bypass the `checked_run_return_count` admission
before `reserve_run_returns`. Use only the small `COUNT_TWO_ONE_UNIT` vector;
its declared count is two and the wire contains one unit tag, so even the
mutated reservation is bounded. The unmodified Ruby assertion names
`RunReturnCountExceedsPayload`; the mutated decoder must instead report
`Protocol(InputTooShort)`, causing that exact assertion to fail. A mutant passes
only if this named semantic mismatch is observed. Compile baseline and mutant
from distinct source copies, each using its own default
`ext/board_vm_native/target` directory. Do not set a shared `CARGO_TARGET_DIR`.
Compare source hashes and prove the candidate worktree remains unchanged. Do
not use a maximum count in any mutant.

Before compiling or invoking either source copy, record its full argv and cwd,
the candidate and mutant source/test hashes, the unique Cargo target/output
paths, and the exact Ruby/Cargo/Rust versions. Retain raw stdout, stderr, and
exit status for the baseline and mutant processes. Hash both generated native
extension binaries and bind each one to its source copy and target path; do not
infer mutant activation from a nonzero status alone.

## Exact extension and source binding

The package `BUILD` is the required recipe:

```sh
bundle config set path vendor/bundle
bundle install --quiet
bundle exec rake test
```

`Rakefile`'s `test` task depends on `compile`. `compile` runs `cargo build
--release` in `ext/board_vm_native`, then copies that build's platform product
(`libboard_vm_native.so` on Linux, `libboard_vm_native.dylib` on macOS, or
`board_vm_native.dll` on Windows) into the package's `lib/` directory under
the Ruby loader filename `board_vm_native.{DLEXT}` before Minitest loads
`coding_adventures_board_vm` and `board_vm_native`. Qualifying
results must bind to this locally built extension, not a globally installed gem
or a Python extension with a similar filename.

For the exact run, record Ruby, Bundler, Gem, Cargo, and Rust compiler versions;
the candidate commit; and SHA-256 of the Ruby extension source, its Cargo
manifest/lockfile, language-core source, protocol source, Ruby bridge source,
Ruby wrapper/test files, and BUILD/Rakefile/gemspec. In the test process verify
that `$LOADED_FEATURES` resolves `board_vm_native` to the package-local
`lib/board_vm_native.{DLEXT}`. Record and compare the SHA-256 of that loaded
file with the extension copied from the same `ext/board_vm_native/target/release`
build. Hash the source closure before and after the run. No stale installed
extension qualifies.

Use the package's project-managed Ruby (Ruby 3.4 or newer) and package-provided
Bundler dependencies. Do not use a system Ruby that violates `mise.toml` or
substitute any other language binding for the Ruby extension.

## Acceptance and limits

Acceptance requires all of the following on the reviewed exact source head:

- valid zero/small reports, both count-mismatch cases, post-admission value
  truncation, and the bad-CRC control pass through the actual loaded Ruby native
  extension with the named outcomes above;
- the named small-count guard-removal mutant fails at the expected semantic
  assertion in an isolated source/build copy;
- the package's complete `BUILD` succeeds, including native extension compile
  and Minitest suite;
- loaded extension path/hash and source closure are recorded; and
- the source tree remains unchanged by the mutation run.

Retain the actual package `BUILD` argv/cwd/status/stdout/stderr, source and test
hashes recorded before the run, loaded extension path/hash, and the bounded
control's separate source/target/binary hashes and raw logs as the durable
receipt.

This does not establish Ruby raw decoding, every Ruby SDK call path, all
allocation behavior, memory-exhaustion resistance, all FFI safety, platform ABI
coverage, or fuzz coverage. It is not a release-readiness claim. The Ruby runtime
and extension were unavailable in the current environment during proposal
preparation, so this specification records a future qualification contract, not
passing evidence.
