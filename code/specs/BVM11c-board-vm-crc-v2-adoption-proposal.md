# BVM11c — Board VM CRC v2 corpus

**Status:** accepted neutral corpus contract; the derived fixture and
independent CRC qualification are committed. No language lane binding is
included.

**Scope:** define the first Board VM CRC contract in the `warrant-corpus-v2`
profile. This is a shared corpus proposal, separate from any native Warrant
`vectors` table and separate from language-specific source-bound evidence.

## Contract

[`board-vm-crc.warrant`](board-vm-crc.warrant) is a Warrant document version 1
that is to be lowered into the v2 corpus profile. These are independent version
numbers as specified by [VER04r §1](VER04r-warrant-corpus-v2.md#1-profile-identity-and-compatibility).
The public operation has the protocol contract `crc16(data: Bytes) -> U16`:
CRC-16/CCITT-FALSE, polynomial `0x1021`, initial value `0xffff`, no reflected
input/output, and no final xor, as specified by [BVM01](BVM01-board-vm-protocol.md).

The single Warrant claim specifies `crc16` against a pure Warrant model for `Bytes<1>`.
That descriptor denotes exactly all 256 one-byte strings, `00` through `ff`.
Its honest scope is the one-byte domain only; it does not cover arbitrary byte
slices, frames, sessions, or other BVM09 operations. The separate
`singleton_zero` example pins the known answer `CRC16(00) = 0xe1f0` (`57840`).

The model applies the initial value and byte to the high CRC byte, then performs
eight MSB-first steps. Each step shifts left by one in U16 and xors `0x1021`
when the previous high bit was set. The model is an independent definition;
it must not call the subject operation or import its implementation.

## Committed v2 corpus

The committed fixture is under
`code/specs/fixtures/board-vm-crc-warrant-v2/`. Its profile declares one
operation fault, `crc16 xor-lsb`; its one reference suite enumerates exactly
256 cases, declares `expected_calls = 256`, and is represented by one chunk.
The expected values and chunk commitment were generated from this Warrant
source by the pinned `warrant-corpus-gen` and independently checked. The
fixture commits `README.md`, `corpus.json`, `corpus.profile`, `cases.tfv`, and
the single chunk. Its generator version is pinned to `warrant-corpus-gen@0.6.0`.

The independent expected-value check computes every singleton result with
Python's standard-library `binascii.crc_hqx(bytes([value]), 0xffff)` and compares
it to the Warrant model's expected value for that same `value`. Matching hashes
alone do not establish that the CRC model matches the protocol definition.
`verify-v2` independently verifies the Warrant source, model-derived corpus,
case records, chunk digest, counts and labels. The full-domain corpus label
is tied to the `Bytes<1>` descriptor and exactly 256 corpus cases. It is not an
observed lane-call count; a later lane run must derive its observed 256 calls
by invoking the bound public export.
The CRC-specific Python gate can use existing oracle APIs rather than a new
Warrant evaluator: import `parse_source` from
`coding_adventures_warrant_oracle.parser`, `lower_document` from `.lower`,
`build_program` from `.corpus_v1`, and `SuitePlan` from `.suites`. Lower the
committed `.warrant`, construct its program and `crc16_singleton` plan, then
iterate the plan's admitted environments. Pin the suite id, reference kind,
`Bytes<1>` binder and subject call; for every environment compare
`plan.expected(env)` with `binascii`, check the input is a unique one-byte value,
and require the final input set to equal all 256 byte values. This checks the
actual claim wiring as well as the model.

The committed fixture is checked by the pinned generator's
`--warrant code/specs/board-vm-crc.warrant --profile
code/specs/fixtures/board-vm-crc-warrant-v2/corpus.profile --out
code/specs/fixtures/board-vm-crc-warrant-v2` invocation, the same invocation
with `--check`, and the independent Python command
`python3 -m coding_adventures_warrant_oracle verify-v2
code/specs/fixtures/board-vm-crc-warrant-v2 --warrant
code/specs/board-vm-crc.warrant --profile
code/specs/fixtures/board-vm-crc-warrant-v2/corpus.profile --expect-generator
warrant-corpus-gen@0.6.0`. The generator's `--bindings` argument is intentionally
omitted because the neutral corpus has no native `evidence.bindings` fault
inventory to compare with the profile. Where supplied, `--bindings` checks that
inventory's declared faults against the profile; it does not validate a future
language lane's source binding, session, or observed call evidence. Those checks
are separate lane requirements.

The fixture's exact inputs are routed through the existing build graph by its
`warrantAdopters` row in `code/programs/go/build-tool/repository_inputs.go` for
module `board-vm-crc`, this `.warrant`, and the fixture directory, with no
`bindings` path. The Rust generator `BUILD` and `BUILD_windows` run `--check`;
the Python oracle `BUILD` and `BUILD_windows` run `verify-v2` without
`--bindings` and pin `--expect-generator warrant-corpus-gen@0.6.0`. Both oracle
BUILD files also run the CRC-specific Python model-vs-`binascii` checker at
`code/packages/python/warrant-oracle/tests/test_board_vm_crc_reference.py`.
The checker regenerates its wrong-model corpus from a detached temporary mirror,
so it copies the canonical Rust workspace configuration
`code/packages/rust/.cargo/config.toml` to the mirror's `.cargo/config.toml`.
Cargo discovers configuration by walking upward from the child process's
working directory; an absolute `--manifest-path` does not make Cargo search the
manifest's ancestors. The copy leaves Cargo's normal environment override
precedence intact. The checker path, canonical workspace config, and shared
helper `code/scripts/warrant_negctl.py` are exact oracle selection inputs in
`repository_inputs.go`. The canonical config also enters the oracle package's
fallback hash; the checker itself is already covered by the package-tree hash,
and the helper also remains an input to the Warrant grammar package.

The CRC checker’s regenerated-wrong-model control invokes the real
`rust/warrant-corpus-gen` tool. The Python oracle package must therefore declare
`rust/warrant-corpus-gen` as a build-tool dependency in both platform BUILD
files, alongside `python/test-bootstrap`. `# needs-toolchain: rust` only makes
the Rust toolchain available; it does not add the package dependency. This
dependency edge is required so generator source and transitive dependency
changes select the Python checker consumer and enter its dependency-hash
closure. A graph/hash regression must pin both selection and invalidation.

`warrant_corpus_v2_inputs_test.go` has exact-path cases proving that an
edit to the spec or each fixture artifact (`corpus.json`, `corpus.profile`,
`cases.tfv`, README and every chunk) selects both `rust/warrant-corpus-gen` and
`python/warrant-oracle` (and their respective single-language filters), while
the CRC checker selects `python/warrant-oracle`. Include neighboring lookalike
paths that must not select unrelated packages. The adopter row must make every
file below the fixture directory select both packages by slash-delimited
prefix. The spec and profile feed generator/checker inputs; generated
`corpus.json` binds the source as `spec_sha256` and the profile as
`profile_sha256`, while each suite's `chunks_sha256` and the case/chunk counts
are verified by generator `--check` and Python `verify-v2`. The generic
Warrant grammar selector must continue to select the grammar package for the
new `.warrant` file. These registrations
ensure a source, profile, corpus, chunk, or checker change cannot leave its
independent gate stale.

The committed CRC checker runs bounded adverse controls:

1. Remove the claim, change its suite id or kind, change its binder type or
   reference expression, or exclude a byte from the input domain. The checker
   must reject each shape regression.
2. Flip a byte in a copied chunk. `verify-v2` must reject the chunk commitment.
3. Change the Warrant model's CRC polynomial or initial value without
   regenerating the corpus. The stale source binding must be rejected.
4. Regenerate a temporary corpus from that changed model. The independent
   `binascii.crc_hqx` comparison must still reject the changed expected values;
   a consistent source/corpus hash refresh must not make the incorrect model
   appear correct.
5. The regeneration subprocess must use the shared process supervisor with a
   bounded deadline, process-tree cleanup, and refusal handling. Its entrypoint
   must prove that a benign timeout is killed/reaped and a missing executable is
   reported as a launch refusal. Since Cargo runs from the temporary mirror,
   stage the exact Rust workspace config there before invoking Cargo; do not
   replace it with a CLI override or change the inherited linker environment.

When an actual language binding is added, that lane must also run its bound
public CRC export across all 256 inputs, prove the `crc16 xor-lsb` control
fails the same suite, and run a production-source mutant of its CRC algorithm.
Those are lane results and cannot be inherited from another language, the
model, or this neutral corpus.

## Evidence boundary and prerequisites

This neutral corpus records no lane binding, observed subject call, manifest,
lane negative-control execution, lane source-mutation result, or CRC export run.
The checker qualifies the Warrant reference against CRC-16/CCITT-FALSE and
checks corpus consistency; it is not evidence for any language implementation.

The v1 Go `warrant-corpus` route is explicitly out of scope. VER04r §13 freezes
the v1 compiler; the Go lane completes its `ct-compare` work on v1, then ports
to v2 before S13 and v1 deletion. This proposal does not implement that port or
mislabel the Go API as a v1 adopter. A Go source-bound run requires the
separately specified and implemented Go v2 lane reader/runner and its source
binding. Likewise, TypeScript parser/model support does not establish that
TypeScript's public CRC export has been bound or run.

Each language lane still requires its own accepted adapter and run-derived
evidence. No package report, VER15 discharge, or VER31 tier follows from the
256-value corpus.
