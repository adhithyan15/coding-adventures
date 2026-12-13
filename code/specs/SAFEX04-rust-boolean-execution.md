# SAFEX04: Rust bounded boolean execution

## Scope

This specification adds bounded boolean execution below the compile-only
`regex_engine::checked::CheckedPattern` boundary defined in SAFEX03. It covers
exactly two operations: `FullMatch` (the whole input must be accepted) and
`Search` (accept at any start position) over SAFEX00's narrowed v0 grammar:
case-sensitive scalar literals, empty expressions, concatenation, ordered
alternation, structural groups, explicit scalar-range classes and negation,
dot with LF excluded, greedy repetition, and `^`/`$`. It does not qualify
captures, finding extents, iteration, replacement, byte-mode matching,
callbacks, or legacy
`Regex` / `RegexBuilder` execution. The legacy API remains unmetered and is not
SafeX-qualified.

The result type is `Result<bool, MatchError>`: `Ok(true)` means matched,
`Ok(false)` is a completed no-match, and `Err(...)` means the operation did not
complete under its configured resource limits. A limit error must never become
`false`, an empty match, or a fallback to a host regex engine.

## Limits and defaults

`MatchLimits` has independent finite fields:

- `max_input_bytes`: checked from the UTF-8 byte length before any scalar
  decoding or VM workspace allocation;
- `max_decode_steps`: scalar decodes from borrowed UTF-8 input, checked before
  advancing the scalar iterator; this counter is independent from VM work;
- `max_decoded_bytes`: maximum owned decoded input bytes. The borrowed `&str`
  boolean operation materializes no decoded input vector, so this category is
  explicitly unused and its default is zero;
- `max_match_steps`: cumulative work units for epsilon-closure visits,
  active-thread instruction inspections, and explicit class-range comparisons
  across the complete operation;
- `max_live_threads`: maximum number of deduplicated live PCs in either active
  list, checked before appending each state;
- `max_working_memory_bytes`: conservative logical upper bound for per-call
  VM workspace capacities, checked with overflow-safe arithmetic before those
  allocations. The borrowed input has no engine-owned decoded storage.

The initial implementation defaults are 1,048,576 input bytes, 1,048,576
decode steps, zero decoded storage bytes, 20,000,000 match steps, 100,000 live
threads, and 67,108,864 working-memory bytes. These are implementation-profile
defaults, not universal SafeX values. Callers may
choose smaller finite limits. The compile-time `max_program_bytes` cap remains
independent; peak logical memory is bounded by the sum of that compiled-program
cap and the runtime `max_working_memory_bytes` cap. Allocator metadata, process
stack, code and immutable generated Unicode tables are outside the logical byte
count and must not be described as included.

All limit arithmetic uses checked integer operations. Counter overflow is a
limit error. Input-size, step, live-thread, workspace-memory, and allocation
failures have distinct typed error variants. Fallible reserves are used for
workspace vectors; allocation failure returns an error rather than panicking.
These bounds describe requested vector capacities, not allocator bookkeeping or
unrelated process memory.

## Work accounting

The operation creates two independent meters, one for input decoding and one
for VM work, and never resets either meter at a later start position. A decode
unit is charged before each scalar is read from the borrowed `&str` iterator.
The matcher does not build a second `String`, `Vec<char>`, or offset vector.
One VM work unit is charged before each epsilon-closure stack pop (including a
stale PC reached through a duplicate edge), each active-list thread inspection,
and every comparison in an explicit scalar-range membership binary search. A
charge that would exceed its own configured limit returns
`DecodeLimitExceeded` or `MatchLimitExceeded` before that unit executes. VM
work includes failed start positions and epsilon work at end-of-input. Empty
input performs no scalar decoding but still executes its initial VM closure.

`Search` uses the existing Pike-VM single scan: it seeds starts at successive
input positions into shared, deduplicated thread lists and retains the first
successful existence result. It must not run a fresh anchored VM for every
candidate offset. `FullMatch` seeds only at scalar position zero and accepts
`Match` only at the input's byte end. Both meters remain cumulative across the
whole operation and are independent from one another.

A live thread is one distinct program counter in a position's active list; the
VM's existing per-position `seen` table deduplicates PCs. The limit is checked
before pushing each consuming or Match instruction into a list. The epsilon
work stack is separate scratch, bounded from the finite compiled instruction
count; its capacity is included in workspace memory accounting.

The VM step counter measures VM loop iterations, while the independent decode
counter measures scalar-iterator advances; neither measures wall-clock time.
Character comparison and fixed assertion evaluation happen
inside an active-thread inspection. The checked v0 compiler rejects Unicode
properties, shorthand classes, word-boundary predicates, flags, and casefolding,
so the checked runtime does not call the legacy generated Unicode lookup or
casefold tables. Explicit scalar-range class membership uses binary search over
ranges owned by the checked program, and every comparison is separately charged.
The number of comparisons per active instruction is bounded by the checked
program's finite range storage. For complexity reasoning, define weighted size
`P_w` as instruction count plus the total number of explicit class-range entries.
The deduplicated VM then has work bounded by `O(P_w × (N + 1))` for `N`
visited input scalars; the configured actual-work counter remains the enforced
limit. The implementation and report must not call `max_match_steps` a
wall-clock or hardware-instruction guarantee.

## Workspace accounting and allocation order

Before any decode, the API checks `text.len() <= max_input_bytes`. The input
remains borrowed; it does not reserve scalar or offset vectors. It computes
scratch capacity from compiled instruction count `P`: two
`seen` arrays of `P` generation values, two dense active lists of at most
`min(P, max_live_threads)` entries, and one epsilon stack with capacity at most
`2P + 1` entries. The bound follows because each PC is expanded at most once in
one closure and a Split expands to at most two edges. The scratch byte total is checked against `max_working_memory_bytes` before
reserve/fill. Actual thread counts may be smaller than their reserved upper
bounds. `max_decoded_bytes` is unused because no decoded input storage is owned.

No decoded input vector, captures, per-thread slot vectors, offsets-to-match
output, iterator state, or replacement output are allocated by these boolean
methods. Runtime matching
must not allocate per candidate start or per transition after the bounded
workspace has been prepared. If the implementation retains an allocation in an
inner loop, that allocation and maximum capacity must be included in this
account or removed before claiming this contract.

## Error behavior

`MatchError` distinguishes at least input too large, decode-step exhaustion,
match-step exhaustion, live-thread exhaustion, working-memory limit exhaustion,
and allocation failure. An execution limit error carries the exhausted resource and configured
limit where practical. It is not a compile error, parse error, or no-match
result. Errors propagate through `CheckedPattern`; callers must handle them
without retrying in the legacy engine.

## Deterministic evidence

Tests must pin:

- `FullMatch` versus `Search`, including empty input, anchored patterns, and
  non-ASCII scalar boundaries;
- nested repetition and failed search paths use the Pike VM and terminate;
- exact and one-under/one-over input-byte admission, decode-step, VM work-step,
  live-thread, and logical workspace boundaries;
- decode exhaustion before scalar iteration and VM work exhaustion during
  epsilon closure and active-list inspection; exhaustion is an error and never
  `Ok(false)`;
- counter overflow and fallible allocation error mapping where it can be
  tested deterministically;
- finite defaults and no capture, iteration, replacement, or native-engine
  fallback on this API.

Boundary tests are deterministic and use small patterns/inputs. Do not assert
wall-clock durations or launch dangerous stress inputs. These tests establish
the selected boolean operation's metering behavior, not exhaustive language
coverage, cross-language compatibility, all caller adoption, or a universal
regex safety claim. SAFEX05 is reserved for the independent source-oracle and
coverage-validation pipeline.
