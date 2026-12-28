# safex-vm: the SafeX pattern VM

SafeX is a pattern language designed to be safe by construction. This crate is
its engine, separate from any syntax: a front end builds a tree (the pattern
IR), and the crate validates it, lowers it to a small program and runs it on a
Pike VM that never backtracks, under explicit budgets.

The specification is [SAFEX21](../../../specs/SAFEX21-pattern-vm.md).

## Status

**Milestones M1 (VM core), M2 (ambiguity check), M3 and M3b (input generation).** Every safety claim is `not-live` until its
evidence passes (SAFEX21 §12). The crate has tests, not proofs. The cost
formula is **modelled**. Do not describe it as verified.

| Built | Not built (rejected with `SFX-M1-001`) |
|---|---|
| Literals, sets, sequence, choice, greedy repetition, `text up to` literal stops, `after` / `before` windows, `the same text as`, one-character `nested` | Anchored stops, same choice, same count, same run, `Intersect`, `Except`, `Param`, `Empty` |
| Named captures outside repetition | Captures in repetition, value modifiers |
| Text and line positions (CR LF, LF, CR), ASCII word boundaries | Declared word sets, other line families |
| Exact case | Case folding |
| Leftmost-longest (default), leftmost-first | Lazy repetition |

There is no serialized IR and no parser yet.

## Execution selection and fault injection

[SAFEX26](../../../specs/SAFEX26-execution-plans-and-simd-compilation.md) starts
with an explicit selection interface. Compilation selects the reference
interpreter. `Reference` requires it; after preparing an eligible K1 plan,
explicit `BulkRequired` or `Auto` selects portable bulk execution. Bulk without
a plan and all `NativeRequired` requests return typed configuration errors.

```rust
use safex_vm::{CheckedPattern, ExecutionBackend, ExecutionMode, Extent, Ir, Limits};

let mut ir = Ir::new();
let root = ir.literal("hello");
let mut pattern = CheckedPattern::compile(
    &ir.finish(root, Extent::WholeText), Limits::default()
).unwrap();
pattern.set_execution_mode(ExecutionMode::Reference).unwrap();
assert_eq!(pattern.execution_info().backend(), ExecutionBackend::Reference);
let error = pattern.set_execution_mode(ExecutionMode::NativeRequired).unwrap_err();
assert_eq!(error.code(), "SFX-EXEC-001");
assert_eq!(pattern.execution_info().requested(), ExecutionMode::Reference);
assert!(pattern.is_match("hello").unwrap());
```

Implement `BackendSelector` and call `set_execution_mode_with` to inject a
selection policy or a deliberately faulty proposal. The engine independently
checks implemented support and the requested mode before updating configuration.
A refusal leaves the previous selection intact. The callback receives no source
or input, is not retained, and does not run in the matching loop. Its own work
and panics are the caller's responsibility, outside match budgets.

`ExecutionInfo` reports configuration, not kernel entry or inspected machine
instructions. Reference execution includes the existing qualified helpers;
their compiler-generated vector instructions do not make this a per-pattern
native backend. The K1 bulk executor is described below; native compilation
remains future work. Results, captures, logical `Usage`, and budget failures
retain their reference behavior.

## Bounded instruction inspection

`inspect_instructions` visits the actual validated VM instructions in PC order.
Pass an `InstructionVisitor` to collect records or inject a refusal. Each record
contains its PC, opcode name, modelled program weight and reference thread charge;
it contains no literal, class contents, input or capture text.

```rust
use safex_vm::{CheckedPattern, Extent, InspectionLimits, InspectionRefusal,
    InstructionVisitor, Ir, Limits, VmInstruction};

struct Counter(usize);
impl InstructionVisitor for Counter {
    fn visit(&mut self, instruction: VmInstruction) -> Result<(), InspectionRefusal> {
        assert_eq!(instruction.pc(), self.0);
        self.0 += 1;
        Ok(())
    }
}
let mut ir = Ir::new();
let root = ir.literal("hello");
let pattern = CheckedPattern::compile(
    &ir.finish(root, Extent::WholeText), Limits::default()
).unwrap();
let mut counter = Counter(0);
let summary = pattern.inspect_instructions(InspectionLimits::default(), &mut counter).unwrap();
assert_eq!(summary.delivered(), counter.0);
assert_eq!(summary.instruction_count(), counter.0);
```

The default cap is 65,536 records. The next record is checked against the cap
before calling the visitor (`SFX-INSPECT-001`). Visitor refusal stops delivery
with `SFX-INSPECT-002`; its delivered count includes the refused record.
Inspection allocates nothing in the core and changes no matching state. The
visitor is not retained or called while matching; its own allocations, work,
I/O and panics remain the caller's responsibility outside match budgets.

These are VM instructions and logical charges, not machine-code disassembly,
hardware instruction counts, an execution trace or evidence of SIMD execution.
Native artifact inspection and runtime kernel-entry evidence remain future work.

## Checked literal-plan preparation

`prepare_bulk_plan` recognizes a nonempty ASCII literal under `WholeText`,
without captures or other instructions. It prepares owned literal data and
immutable metadata from the validated VM program. Different frontend trees
that lower to the same reference shape receive the same eligibility. The plan
has no CPU vector width or GPU instructions and does not enable execution.

Admission also requires the reviewed VM ISA 1 header: no auxiliary class,
switch, scan or look tables, and no history/obligation flags. Dead constructs
can leave header state even when their instructions disappear; those patterns
remain valid reference computations and are refused by this initial profile.

```rust
use safex_vm::{CheckedPattern, Extent, Ir, Limits, PlanLimits};
let mut ir = Ir::new();
let root = ir.literal("hello");
let mut pattern = CheckedPattern::compile(
    &ir.finish(root, Extent::WholeText), Limits::default()
).unwrap();
let info = pattern.prepare_bulk_plan(PlanLimits::default()).unwrap();
assert_eq!(info.literal_bytes(), 5);
assert_eq!(pattern.bulk_plan_info(), Some(info));
assert!(pattern.is_match("hello").unwrap());
```

Use `prepare_bulk_plan_with` to inject a `PlanBuilder` and `PlanStorage`.
The builder receives counts and VM version, and storage receives a byte count;
neither receives source/input/capture payloads. The core checks proposals and
buffer length/capacity before filling private storage. Every refusal preserves
the previous plan and selection. No provider is retained or used while matching.
Default preparation caps inspection and retained literal capacity at 65,536
each. Host provider work, allocations and panics remain outside match budgets;
the capacity bound excludes allocator metadata and arbitrary provider peak memory.
Preparation adds no matching speedup or native execution claim.

## Scalar bulk execution and actual-entry reports

The first K1 executor uses a portable scalar routine. Compilation and plan
preparation leave reference execution selected; opt in explicitly:

```rust
use safex_vm::{CheckedPattern, ExecutionBackend, ExecutionMode, Extent, Ir, Limits, PlanLimits};
let mut ir = Ir::new();
let root = ir.literal("hello");
let mut pattern = CheckedPattern::compile(
    &ir.finish(root, Extent::WholeText), Limits::default()
).unwrap();
pattern.prepare_bulk_plan(PlanLimits::default()).unwrap();
pattern.set_execution_mode(ExecutionMode::BulkRequired).unwrap();
let run = pattern.find_reported("hello");
assert_eq!(run.execution.backend(), Some(ExecutionBackend::Bulk));
assert_eq!(run.execution.bulk_scalar_tests(), 5);
assert_eq!(run.result.unwrap().unwrap().span, 0..5);
```

`find_reported` and `is_match_reported` include logical usage after failure and
actual executor entry. Admission refusal reports no entered backend. The bulk
scalar-test count is separate from VM logical usage and hardware instructions;
it does not count reference interpreter work. `visited` explicitly runs the
reference instruction diagnostic regardless of selected matching backend.

K1 retains input/result limits, the reference workspace model, live-thread
admission and ordered decode/work failures. Actual thread allocations are
avoided; this does not promise identical allocator/OOM outcomes. Execution
reports are ordinary per-call diagnostic data, not native code certificates.
This scalar slice makes no SIMD or measured speedup claim.

For the checked ASCII profile, a scalar comparison needs only one input byte.
After an equal ASCII prefix, a non-ASCII leading byte cannot equal the literal;
the routine charges the same decode/work events and returns without advancing
into that scalar. EOF is checked first, and both fuel charges precede the byte
load. Full Unicode decoding is unnecessary for this admitted comparison.
Logical usage and output conversion remain unchanged.
The [ASCII scalar qualification note](ASCII-SCALAR-QUALIFICATION.md) records
finite/native checks, raw comparison data and the measurement limits.

## Outcome-only query observations

`find` and `is_match` use the same strategy as the additive `find_observed` and
`is_match_observed` APIs. An `ExecutionObservation<T>` returns the typed result
and actual entry/comparison/shortcut report, without a fabricated Usage value.
Use this interface to inspect the ordinary strategy. `*_with_usage` and
`*_reported` preserve their existing detailed logical resource contract; they
may walk a prefix that an outcome-only query can safely reject by length.
Neither report describes a different call.

A prepared, selected Bulk K1 literal can reject a differing input byte length
only after operation/input admission and a checked proof that N+3 work, N
decodes, reference workspace and one live thread all fit. Missing proof uses
the metered path with the same first typed failure. Equal-length inputs and
positive result-byte conversion use the existing matcher. Reference selection,
preparation alone and all other profiles retain their behavior.

Receipt projections are selected statically. Ordinary queries return no copied
receipt; usage queries retain their exact event schedule. The existing bulk
dispatch reuses workspace, start and live admission before checking the complete
remaining bound, avoiding duplicate backend/plan checks on normal inputs.

A taken predicate sets `bulk_length_rejected()` with Bulk entry, zero scalar
comparisons/block calls and no kernel ID. This is evidence of a negative
predicate, not SIMD entry. CPU block options and the default backend are unchanged.


## Opt-in CPU block execution

`CpuBulkOptions` configures the CPU backend separately from the pattern IR and
checked plan. Blocks are disabled by default. With a prepared K1 plan and bulk
selection, explicitly permit them:

```rust
use safex_vm::{CheckedPattern, CpuBulkOptions, ExecutionMode, Extent, Ir, Limits, PlanLimits};
let text = "a".repeat(32);
let mut ir = Ir::new();
let root = ir.literal(&text);
let mut pattern = CheckedPattern::compile(
    &ir.finish(root, Extent::WholeText), Limits::default()
).unwrap();
pattern.prepare_bulk_plan(PlanLimits::default()).unwrap();
pattern.set_execution_mode(ExecutionMode::BulkRequired).unwrap();
pattern.set_cpu_bulk_options(CpuBulkOptions { allow_blocks: true });
let run = pattern.is_match_reported(&text);
assert!(run.result.unwrap());
assert_eq!(run.execution.cpu_block_calls(), 2);
assert_eq!(run.execution.cpu_block_kernel_id(), Some("portable-mismatch-mask16-v1"));
assert_eq!(run.execution.bulk_scalar_tests(), 0);
```

The portable kernel returns differing-byte bits for a bounded 16-byte block.
The engine enters only when the full block's work/decode upper bound fits,
then charges exactly the equal block or first mismatch prefix. Short inputs
and tight budgets use the ordered scalar tail. UTF-8 mismatches preserve one
logical decode per scalar; no slice into a multibyte scalar is constructed.

Reports count completed kernel invocations and scalar tests separately. Enabling
blocks or seeing their function in a binary does not establish SIMD execution.
Bind actual calls to the exact binary's inspected instructions and compiler/
target identity. The safe Rust kernel may vectorize differently across targets.
It is a precompiled CPU strategy, separate from future per-pattern native AOT
and GPU lowering. No speedup or global instruction-optimality claim follows
from selection or static instruction counts alone.

The [CPU qualification note](CPU-BLOCK-QUALIFICATION.md) binds the corrected
source, actual x86-64 observations and exploratory per-case timing evidence.
It records short-path gaps and does not establish broad engine speed or
instruction optimality.

## `text up to`

`ir.scan_up_to(&["-->"], include)` consumes up to the first position where a
stop begins, and with `include` the stop too. If no stop begins, the step does
not match. No stop may be a prefix of or occur inside another
(`SFX-PRIM-004`). It reads the input once per stop set however many searches
run.

## The start skip

In an unanchored search, when no thread is alive, the VM passes over the
positions where no match can begin and charges its meters as if it had walked
them. Answers, `Usage` and budget errors are the same with and without it
(SAFEX21 §5.2); only the time differs.

It applies to a `search` pattern that cannot match empty and starts with a
character, a set or a list of words. It does not apply where a pattern starts
with a position test, a window or `text up to`. `has_start_skip()` says which case a compiled pattern is in:

```rust
use safex_vm::{CheckedPattern, Extent, Ir, Limits};

let mut ir = Ir::new();
let root = ir.literal("needle");
let needle = CheckedPattern::compile(&ir.finish(root, Extent::Search), Limits::default()).unwrap();
assert!(needle.has_start_skip());
let (found, usage) = needle.find_with_usage("hay hay needle").unwrap();
assert_eq!(found.unwrap().span, 8..14);
// Positions that were passed over are charged like the others.
assert_eq!(usage.decode_steps, 14);
```

It looks for the first character only, not a whole literal prefix: past a
position where a thread goes on, the cost is no longer a constant.

The scan itself is safe code, and can be replaced: implement `StartScan`, run
it through the conformance suite, and hand it to a pattern.

```rust
use safex_vm::{conformance::check_start_scan, SafeScan};

check_start_scan(&SafeScan).unwrap();
```

`with_start_scan` checks everything the scanner answers, so it cannot change a
result, and is for testing. `with_trusted_start_scan` is for speed: the VM
still keeps the budgets and counts for itself, but relies on the scanner never
to land past a possible match. SAFEX21 §5.2 has the contract.

## Windows and word boundaries

`ir.context(behind, negated, child)` tests the text beside the position without
consuming it; the child may match at most `max_context_chars` characters.
`PositionKind::WordBoundary` uses the ASCII word set `0-9 A-Z _ a-z` only.

## `the same text as`

```rust
use safex_vm::{CheckedPattern, Extent, Ir, Limits};

let mut ir = Ir::new();
let letter = ir.set(&[('a', 'z')]);
let name = ir.repeat(letter, 1, Some(8));
let name = ir.capture("x", name);
let open = ir.literal("<");
let middle = ir.literal("></");
let same = ir.same_text("x");
let close = ir.literal(">");
let root = ir.seq(&[open, name, middle, same, close]);
let tag = CheckedPattern::compile(&ir.finish(root, Extent::WholeText), Limits::default()).unwrap();
assert!(tag.is_match("<em></em>").unwrap());
assert!(!tag.is_match("<em></b>").unwrap());
```

Equality is restricted (SAFEX20 §7.3). The capture comes earlier
(`SFX-IR-005`), is on every path (`SFX-PRIM-008`), has a length bound of at
most `max_same_text_length` (`SFX-PRIM-005`), and everything up to it reads
one way (`SFX-PRIM-006`). Scope is `whole text`, `at start` or `each line`
(`SFX-PRIM-003`), only `matches` and `find` may be called, and
`leftmost-first` is refused. The ambiguity check reads each comparison as
"any text the capture allows", so it refuses some patterns that are in fact
unambiguous (`SFX-LIM-007`); it never accepts an ambiguous one in our tests.

## `nested`

`ir.nested('(', ')', depth, content)` matches balanced delimiters at most
`depth` deep (limit `max_nesting_depth_match`, default 64). Delimiters are one
character each, the content is one character or set, and a delimiter is never
content. The program grows linearly with the depth and nothing recurses.

## Match policy

The default is leftmost-longest, and a pattern is accepted only if it is
unambiguous. Token tables and the regex front end may instead set
`match_policy: LeftmostFirst` with `ambiguity: Report`: the earlier branch
wins, as in the `regex` crate. No ambiguity check runs for such a pattern.

## Generating inputs

`safex_vm::generate` works out texts from a checked pattern (SAFEX21 §4.4):

```rust
use safex_vm::generate::{compare, GenerationLimits};
use safex_vm::{CheckedPattern, Extent, Ir, Limits};

// Eight "hex" digits, one version written too widely.
let digits = |last| {
    let mut ir = Ir::new();
    let digit = ir.set(&[('0', '9'), ('a', last)]);
    let all = ir.repeat(digit, 8, Some(8));
    CheckedPattern::compile(&ir.finish(all, Extent::WholeText), Limits::default())
};
let found = compare(&digits('z')?, &digits('f')?, &GenerationLimits::default())?;
assert_eq!(found.only_first.as_deref(), Some("aaaaaaag"));
assert_eq!(found.only_second, None);
# Ok::<(), Box<dyn std::error::Error>>(())
```

| Call | Gives |
|---|---|
| `Generator::examples` | accepted texts that take each branch, loop count, set edge, stop and depth |
| `Generator::near_misses` | refused texts one edit from an example |
| `compare` | shortest texts two patterns disagree on, or how far none was found |
| `Generator::worst_case` | the costliest text found, with its metered steps and the modelled bound |

Every call has finite budgets (`GenerationLimits`) and fails with a typed
error (`near_misses` and `compare` hand back what they already found, marked
as partial). `compare` confirms its witnesses under a second allowance, so it
can spend up to twice its work and step budgets. `Complete` is about the two
pattern languages, not runtime limits such as `max_input_bytes`. No randomness
lives in the crate: a caller passes a `Rng`. These
describe what a pattern does; they cannot show that the engine is right,
because each text is judged by the program it runs. `UpToLength(n)` is never
"equivalent".

## The ambiguity check

`CheckedPattern::compile` rejects, under the default `ambiguity: reject`, a
pattern that gives some text two results (SAFEX20 §7). A result is the
captures, plus which branch of a choice matched a piece of text.

| Refused with | When | Smallest example |
|---|---|---|
| `SFX-AMBIG-001` | neighbouring steps divide text two ways that captures can see | `(x: "a"?) (y: "a"?)` on `a` |
| `SFX-AMBIG-002` | two branches of a choice match the same text | `"a" \| "a"` on `a` |
| `SFX-AMBIG-003` | an optional or repeated step matches its own text two ways | `(x: nothing)?` on the empty text |
| `SFX-LIM-007` | the check ran out of `max_ambiguity_check_steps` or `max_ambiguity_check_bytes` | `a{0,2000} a{0,2000}` |

The error carries the shortest witness, the two readings' captures and the two
IR nodes. Both readings are replayed on the witness before it is reported.
Splits that no result can show (`a*a*` without captures) are accepted. Under
`ambiguity: report` (allowed only without captures) the pattern compiles and
`ambiguity_analysis()` returns `Unambiguous`, `Ambiguous` or `NotAnalysed`.

Known limits:

- **No warnings.** SAFEX20's `-W` warnings and `SFX-AMBIG-004` are not
  produced.
- **Large lists of non-literal branches can be refused.** A `one of` list of
  literals shares its prefixes in the check, so 5,000 keywords compile under
  the default budgets; other branches are tried only against branches that can
  start with the same character. A list of a few hundred branches that are not
  plain literals (a keyword followed by a set, say) can still run out.
- **Keyword lists share their prefixes when matching.** A choice's literal
  branches are lowered as a trie: a search for 5,000 keywords of 3 to 12
  letters costs about 16 steps per character (it was about 10,000), measured
  over 1 MB of lower-case text. Only literal branches are shared; a branch
  that is a keyword followed by something else still costs its own steps.
- **Work** is `O(P²)` states but up to `O(P⁴)` steps in the worst case (long
  runs of optional steps). The budget is what is enforced.

## Usage

```rust
use safex_vm::{CheckedPattern, Extent, Ir, Limits, TemplatePart};

// anywhere in the text: capture key: letters, "=", capture value: digits
let mut ir = Ir::new();
let letter = ir.set(&[('a', 'z')]);
let key = ir.repeat(letter, 1, None);
let key = ir.capture("key", key);
let equals = ir.literal("=");
let digit = ir.set(&[('0', '9')]);
let value = ir.repeat(digit, 1, None);
let value = ir.capture("value", value);
let root = ir.seq(&[key, equals, value]);
let pattern = ir.finish(root, Extent::Search);

let checked = CheckedPattern::compile(&pattern, Limits::default())?;
let found = checked.find("x: a=1")?.expect("a match");
assert_eq!(found.span, 3..6);
assert_eq!(found.captures, [Some(3..4), Some(5..6)]);

let flipped = checked.replace(
    "a=1 b=2",
    &[
        TemplatePart::Capture(vec!["value".into()]),
        TemplatePart::Literal("=".into()),
        TemplatePart::Capture(vec!["key".into()]),
    ],
)?;
assert_eq!(flipped, "1=a 2=b");
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Behaviour worth knowing

- **Extents.** `whole text` and `at start` permit `is_match` and `find`.
  `search` and `each line` also permit `find_all`, `split` and `replace`;
  other calls fail with `SFX-OP-001`.
- **Empty matches** advance by one scalar. An empty match touching the end of
  the previous match is skipped.
- **Each line.** Text ending in a break has a final empty line. `is_match`
  means some line matches.
- **Budgets** are in `Limits`, shared by the whole call, and never reset per
  start position or line. Running out is a typed error, never "no match".

| `Limits` field | Bounds | Default |
|---|---|---|
| `max_ast_nodes`, `max_nesting_depth`, `max_class_ranges`, `max_name_bytes` | IR size | 16,384; 256; 65,536; 8,192 |
| `max_repeat`, `max_capture_slots` | wide counts | 100,000; 512 |
| `max_compile_steps`, `max_instructions`, `max_program_bytes` | expansion | 262,144; 65,536; 4 MiB |
| `max_ambiguity_check_steps`, `max_ambiguity_check_bytes` | the ambiguity check | 2,000,000; 64 MiB |
| `max_input_bytes`, `max_decode_steps` | input | 1 MiB; 8,388,608 |
| `max_match_steps`, `max_live_threads`, `max_vm_workspace_bytes` | one search | 100,000,000; 100,000; 64 MiB |
| `max_iteration_steps`, `max_matches` | `find_all`, `split`, `replace` | 200,000,000; 100,000 |
| `max_output_bytes` | `split` pieces and `replace` text | 4 MiB |
| `max_result_bytes` | the returned list: matches and their capture slots | 64 MiB |
| `max_template_parts` | parts in a `replace` template | 4,096 |

  A pattern whose VM workspace cannot fit `max_vm_workspace_bytes` is refused
  when it is compiled (`SFX-LIM-006`).

  A `replace` also pays one iteration step per template part to read the
  template, and again for every match, even for parts that write nothing.
- **Raising a size limit** can turn a typed error into an abort: much of the
  memory is allocated infallibly. Keep the limits for untrusted patterns at or
  near the defaults. Lowering peaked at about 750 to 1000 bytes per
  instruction, depending on the pattern (on the patterns measured with every
  limit at `u64::MAX`, not a bound). The ambiguity check can use far more,
  because it grows with about `p × q` pairs of states:
  `choice(seq(repeat("a"*2000, 0, ∞), "b"), seq(repeat("a"*1999, 0, ∞), "c"))`
  allocates about 1.18 GiB of heap at its peak, about 300 KB per instruction,
  with every limit at its maximum. Only `max_ambiguity_check_bytes` bounds that memory, so size it
  explicitly when raising limits. See SAFEX21 §12.2.
- **Cost.** One search is modelled as at most `P × (N + 1)` steps. `find_all`,
  `split` and `replace` remember the states that led nowhere (Reps, TOPLAS
  1998), so `a|a*b` over `aaaa…` is linear: modelled at `3 × P × (N + 1)`
  steps while the marks fit in what one search leaves of
  `max_vm_workspace_bytes`. Without room they are quadratic again and
  `max_iteration_steps` bounds them; the results never change. Scalars decoded
  are modelled at `(P + 2) × (N + 1)`: usually about `2N`, but a pattern that
  repeats a word of `w` letters can need `w × N` before its marks cover the
  text.
- **Offsets** are UTF-8 byte ranges.

## How it fits

```text
 front end (not yet written)      this crate
 source --parse--> IR  ------>    validate -> lower -> check program
                                  -> check ambiguity -> run
```

## Testing

```sh
cargo test --release -p safex-vm --features trace
```

A plain debug `cargo test -p safex-vm` is **very slow** (the suite runs tens of
thousands of generated cases). Use `--release` as above, or the profile flags
in `BUILD`, which optimise while keeping `debug-assertions` and
`overflow-checks` on; `--release` alone turns those two off. `BUILD` also runs
the unit tests and the fuzz targets without the `trace` feature.

- `tests/support/oracle.rs`: an exhaustive matcher written separately from the
  VM.
- `src/ambiguity/tests.rs`: 20,000 seeded patterns judged by the ambiguity
  check and by brute force over every string up to six or seven characters,
  20,000 more about `one of` lists, and five deliberately broken checkers that
  the comparison must catch.
- `tests/keywords.rs`: 400, 1,000, 5,000 and 5,200 keywords compile under the
  default budgets, are refused when one keyword appears twice, and 5,000 are
  searched for over 1 MB.
- `src/trie_tests.rs`: the shared keyword trie against the unshared program
  and the oracle, with a broken trie that must be caught.
- `src/memo_tests.rs`: iteration with and without the memo of dead states,
  with broken memos that must be caught.
- `tests/properties.rs`: 30,000 seeded random cases, half their inputs random
  and half derived from the tree, and a negative control showing the
  comparison catches a wrong match rule.
- `tests/support/structured.rs`: inputs derived from the tree by code that
  shares nothing with the VM or `generate`.
- `src/generate/tests.rs`: examples and near misses on 20,000 patterns, and
  `compare` on 20,000 pairs, against the oracle and brute force, with broken
  generators that must be caught.
- `tests/generation.rs`: `compare` on hand-written formats against strict
  ones, and examples and near misses against the `regex` crate.
- `tests/pcre2_generation.rs` (ignored; needs `pcre2test`): the same against
  PCRE2.
- `tests/regex_crosscheck.rs`: yes/no agreement with the `regex` crate.
- `tests/meters.rs`, `tests/rejections.rs`: every budget and diagnostic.
- `tests/support/smith.rs`, "SafeX-smith": a seeded generator of valid
  patterns with swarm testing and tree mutation.
- `tests/metamorphic.rs`: changes that must not change an answer (a branch
  that never matches, re-association, renaming, each line against line by
  line, split and replace round trips), each with a broken twin that must be
  caught; and smith output against the oracle.
- `tests/hostile.rs`: deep, wide and overflowing trees, checker worst cases,
  large and quadratic inputs, huge templates, budgets at 0, 1 and maximum.
  Every case runs on a 64 KiB stack with this binary's counting allocator
  watching its peak memory.
  The matching calls made through its helpers are also paced: wall time
  against metered units (eight times as long in an unoptimised build). Not
  paced: `compile`, the sweep over every budget at zero, one and the maximum,
  the all-maximum `replace`, and `forgetful()`'s sizing calls.
- `examples/hostile_heavy.rs`: sizes too large for every run (10^8 bytes,
  10^7-deep trees). Run by hand:
  `cargo run -p safex-vm --release --example hostile_heavy`.
- `tests/fuzz_targets.rs`: five targets on the repository's own
  coverage-guided engine (`coding_adventures_test_bootstrap::fuzz`, VER06), on
  a stable toolchain. `ir_bytes` decodes arbitrary bytes into a (mostly
  broken) IR arena; `smith_ops` drives SafeX-smith and every operation;
  `differential` compares the VM and the ambiguity check with the oracle;
  `generate` drives input generation and checks it against the oracle;
  `budgets` sets one budget below what a run used and requires that budget's
  typed error; a compile budget is bisected to the smallest limit that
  compiles, an ambiguous pattern must be refused at any ambiguity budget, and
  a subtree under `{0,0}` checks that every node is priced. The
  coverage signal is the targets' own: IR node kinds, diagnostics, and what
  each instruction of the program did (the `trace` feature, which only the
  tests turn on). Without the feature the targets and their assertions are the
  same, but the last kind of signal is missing, so the search is steered less
  well and reaches less of the VM. Bounded campaigns run with the other tests,
  with the feature or without; negative
  controls check that a planted fault is found and that the feedback steers.
  Seeds are in `tests/fuzz_seeds`. Long campaigns:

  ```sh
  SAFEX_FUZZ_ITERATIONS=1000000 cargo test --release -p safex-vm --features trace \
      --config profile.release.overflow-checks=true \
      --config profile.release.debug-assertions=true \
      --test fuzz_targets -- --ignored --nocapture --test-threads=1 long_
  ```

  Keep the two `--config` flags: without them a release build wraps on
  overflow and has no `debug_assert!`s. Keep `--features trace` too, for the
  full coverage signal.

  Not caught: a hang, running out of memory, and memory errors (the crate
  forbids `unsafe`).
- `tests/z3_crosscheck.rs` (ignored; needs `z3`): the ambiguity check against
  an SMT formulation on small patterns, with a weakened formulation that must
  disagree.
- `cargo kani -p safex-vm`: bounded proof harnesses (`src/*proofs.rs`).

A search whose every successful path requires the start of the text is executed
only at offset zero. It remains a search for API purposes: `find_all`, `split`
and `replace` retain their behavior. Mixed alternatives and line-start tests
still search later positions. The anchored-search regression checks metered
work on a short miss and a 1 MiB miss; the full M8 H1 target needs a separate
benchmark run and is not implied by this optimization.

Run `cargo run --release -p safex-vm --example anchored_search` for a small,
repeatable work-count demonstration. It compares 1 byte, 1 KiB and 1 MiB misses
and prints the charged steps and decoded characters, while retaining the Search
operation permissions. It measures this optimization, not the H1 corpus target.

The interpreter keeps straight closure continuations locally and uses its
pending-branch stack for alternatives. Closure dispatch and ordinary state
checks can be inlined, while equality's progress-map accounting stays separate.
These execution changes preserve the order and amount of charges, thread
priority and typed budget errors. H1 throughput evidence is measured separately
in the benchmark harness; the functional tests contain no timing gate.

See [the closure-dispatch profile](performance/closure-dispatch-20261227.md) for
the same-corpus diagnostic, accounting checks and remaining slow paths.

Iteration defers a small prefix of provisional dead-state marks. When a greedy
candidate extends promptly, that prefix is discarded without constructing hash
tables. One buffer is reserved lazily and charged by its full retained capacity;
tight budgets use direct recording. Overflow and search completion flush marks
in visit order. Only committed dead states can prune subsequent searches.

The [memo bookkeeping profile](performance/memo-staging-20261227.md) records
focused repeated measurements, broader diagnostics and accounting comparisons.
