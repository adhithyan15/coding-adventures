# warrant-grammar

See the [Boolean source showcase](examples/source-showcase/) for one checked
Warrant definition emitted and executed in six languages.

The [Twig refinement consequence seed](examples/twig-refinement/) applies that
emitter to a finite branch-fact obligation, with exhaustive Boolean cases,
bounded integer counterexamples and a compiled generated-kernel mutant. It is
not a production Twig binding or a complete language implementation.

Canonical Warrant grammar data for [VER04 P006a](../../../specs/VER04-warrant-language.md#11-grammar-artifacts-and-syntax-corpus-staging-p006).
The grammar-tools compiler turns the repository grammar files into native Rust
structures committed in this crate. The embedded parser grammar includes the
[first v2 interface port syntax](../../../grammars/warrant/README.md#v2-interface-ports-ver37-w1).

```rust
use coding_adventures_warrant_grammar::{parser_grammar, token_grammar};
let tokens = token_grammar();
let rules = parser_grammar();
assert!(!tokens.definitions.is_empty());
assert!(!rules.rules.is_empty());
```

The additive [VER04a source stage](../../../specs/VER04a-warrant-source-admission.md)
also admits bytes, normalizes CRLF and maps normalized ranges to original UTF-8
bytes. LF input borrows its original buffer. Other input must fit the 1-MiB
source, 64-MiB owned-buffer and 3-MiB scan-work ceilings; callers may lower caps.
Malformed UTF-8, leading BOM, NUL and bare CR reject with fixed `W0001` errors.
Document Debug omits source. Range coordinates are one-based line/byte-column,
with zero-based raw byte offsets. Paths/revision binding remain a later layer.

```rust
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};
let source = SourceDocument::admit(b"warrant x\r\n", SourceLimits::default()).unwrap();
assert_eq!(source.normalized(), "warrant x\n");
let newline = source.original_span(9, 10).unwrap();
assert_eq!(&source.original()[newline.start.byte_offset..newline.end.byte_offset], "\r\n");
```

The additive [VER04b layout stage](../../../specs/VER04b-warrant-layout-capture.md)
captures significant-layout tokens (`INDENT`, `DEDENT`, `NEWLINE`) over admitted
source documents. Synthetic layout tokens possess exact zero-width origins, mapping
via `doc.original_span(at, at)` to zero-width original source intervals without
fictitious positive-width whitespace spans:

```rust
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
let tokens = capture_layout(&source, LayoutLimits::default()).unwrap();
```

The additive [VER04c parser stage](../../../specs/VER04c-guarded-warrant-parser.md)
constructs a typed, bounded Abstract Syntax Tree (AST) for admitted v0 and v1 documents.
It operates directly on the `&[LayoutToken]` stream and enforces strict quotas:
maximum call-stack recursion depth (`max_depth: 64`, ceiling `128`) preventing CWE-674,
maximum AST node budget (`max_nodes: 65,536`, ceiling `1,048,576`), and work limits.
All diagnostics return closed `W0001` codes and never leak raw token text.

```rust
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
let ast = parse_document(&tokens, &source, ParserLimits::default()).unwrap();
```

The additive [VER04d type-checking and binding stage](../../../specs/VER04d-warrant-type-system.md)
performs semantic analysis, scope resolution, cycle detection, static type checking,
and host-language binding schema verification. It enforces strict subtyping (`Nat <: Int`,
`Bytes<N> <: Bytes`), exhaustive pattern matching, operation contracts (`labels`, `bound`,
`input`, `assume`), and stable diagnostics (`W0201`..`W0602`):

```rust
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::binding::{validate_bindings, BindingManifest};

let checked = check_warrant(&ast).unwrap();
validate_bindings(&checked, &manifest).unwrap();
```

The additive [VER04e code generation stage](../../../specs/VER04e-warrant-codegen.md)
compiles checked Warrant modules into canonical portable test vectors (TFV) and
standalone Rust L0 test harnesses running on `test-bootstrap`. It features a bounded
ground model evaluator (depth <= 64, work <= 1,000,000), real export invocations,
fresh-output non-aliasing validation, panic containment/normalization via `catch_unwind`,
and adapter negative controls:

```rust
use coding_adventures_warrant_grammar::codegen::{compile_warrant_to_tfv, compile_rust_l0_harness, CodegenLimits, RustL0Options};

let tfv = compile_warrant_to_tfv(&ast, CodegenLimits::default()).unwrap();
let harness = compile_rust_l0_harness(&ast, &checked, &manifest, &options).unwrap();
```

Source admission, layout capture, grammar data, parser, type checking and codegen do not
establish solvers, property engine, proof or release authorization (VER-P009+).

## Warrant v1: fixed-width integers and bitwise operations (VER04j WX-B, WX-C)

A document headed `warrant name v1` enables eight fixed-width types (`U8 U16 U32
U64 I8 I16 I32 I64`), suffixed and hex literals (`5u16`, `-128i8`, `0x1du8`) and
a family of total built-ins. Arithmetic wraps; checking is explicit.

```text
warrant demo v1
  model xtime(x: U8) -> U8 = if x >= 128u8 then bit_xor(shl(x, 1), 0x1du8) else shl(x, 1)
  example wraps:
    max_value<U32>() + 1u32 == 0u32
  example clamp_is_explicit:
    unwrap_or(try<U8>(300), 255u8) == 255u8
```

| Group | Built-ins |
|---|---|
| conversion | `widen<T>` (range contained), `wrap<T>` (mod 2^w), `try<T>` (`Option`), `to_int`, `to_nat`, `max_value<T>()`, `min_value<T>()` |
| checked | `checked_add checked_sub checked_mul`, `div rem` (unsigned or `Int`), `div_trunc rem_trunc` (signed), `unwrap_or` |
| bitwise | `bit_and bit_or bit_xor bit_not`, `shl shr sar rotl rotr` (the count is a `Nat`; `n >= w` gives `0`/`-1`, never the host's masked shift), `popcount clz ctz bit` |
| endian | `be_bytes le_bytes` (to `Bytes<w/8>`), `from_be<T> from_le<T>` |

`fixed::FixedTy` and the functions in [`src/fixed.rs`](src/fixed.rs) are the one
definition of what these mean; the checker, the ground evaluator and the tests
share them, and the generated harness carries a separate copy that
`tests/wx_evidence.rs` holds to it. A v0 document is unaffected: the new names
exist only under the `v1` header, and `ct-compare`'s and `gf256`'s generated
evidence is byte-identical (`tests/v0_compat.rs`).

For evidence, a v1 document's binders get the domains of VER04j 2.6 (every value
of `U8 I8 U16 I16`, a biased edge set of 281-623 values for wider types, demoted
leftmost-first under the exhaustive budget) and a shift-count `Nat` gets the
count-aware domain; the scalar adapter shape accepts fixed-width parameters and
the faults `saturate-add`, `trap-as-zero-mul`, `narrow-width`, `sign-confuse`,
`off-by-one-range`, `shift-mask`, `shift-ub`, `rotate-as-shift-left`,
`sar-as-shr`, `popcount-off` and friends in an `evidence.bindings` `faults=` list.
`tests/fixtures/wx_fixed.warrant` is the test fixture; its generated harness is
checked in at `tests/generated/wx_evidence.rs` (`WARRANT_REGEN=1 cargo test -p
coding_adventures_warrant_grammar --test wx_regen` rewrites it).

## Warrant v1: tuples, records and sum types (VER04j WX-A)

The same `v1` header also enables structured values: tuples, records and
non-recursive sum types, with nested patterns and an exhaustiveness check.

```text
warrant leb v1
  error LebError = TRUNCATED | OVERLONG
  record Span(start: U8, len: U8)
  variant Shape = Circle(r: U8) | Rect(w: U8, h: U8) | Empty
  model Pair = (U8, U8)

  model dec2(b0: U8, b1: U8) -> Result<(U64, Nat), LebError> =
    if b0 < 128u8 then Ok((widen<U64>(b0), 1)) else Err(LebError.OVERLONG)
  model area(s: Shape) -> U64 =
    match s with Circle(r) -> widen<U64>(r) * widen<U64>(r)
               | Rect(w, h) -> widen<U64>(w) * widen<U64>(h)
               | Empty -> 0u64
  example gap:
    normalize(9u8, 4u8).len == 5u8
```

| Construct | Meaning |
|---|---|
| `(T1, T2, ...)`, `(e1, e2, ...)` | structural tuple, arity 2 to 8; `t.0`, `f(x).1` project |
| `record R(a: T, ...)` | nominal, one constructor named `R`, 1 to 32 fields; `r.a` projects |
| `variant V = A(x: T) \| B \| ...` | nominal sum, 2 to 256 constructors, positional `A(e)`, bare `B`; no recursion (W0203) |
| `match e with p -> e \| ...` | patterns `_`, binders, `true`/`false`, `(p, q)`, `C(p, ...)`, `Some(p)`, `Ok(p)`, `Err(E.CASE)`; non-exhaustive or redundant is W0301 |

Everything is v1-only: in a v0 document each of these is `W0101`, and a v0
document means exactly what it did (`tests/v0_compat.rs`). Composites are
invariant (`(Nat, Nat)` is not an `(Int, Int)`), unordered (`<` is W0301) and
compared structurally.

- [`src/patterns.rs`](src/patterns.rs) is the pattern-matrix usefulness algorithm
  behind exhaustiveness and redundancy; `tests/wxa_patterns.rs` holds it to
  brute-force enumeration over small types.
- The ground evaluator builds `EvalValue::Tuple` and `EvalValue::Con`, and
  `EvalValue::encode_portable` writes the cross-language corpus form (tuple and
  record `L<n> ...`, variant `L2 S<ctor name> L<k> ...`, `Option` `L0`/`L1 x`,
  `Result` as the VER04i `M1` form); nesting past TFV's 64 containers is `W0709`.
- Evidence: composite binders get the domains of VER04j 4.7 (a product,
  lexicographic; a variant's constructors in order; `Option`, `Result`, `List`),
  the leftmost-first `U16`/`I16` demotion reaches into them, generators draw
  constructors uniformly and relation-bias one leaf, and shrinkers work
  component-wise. Operations whose signature mentions a composite are bound
  with `struct`/`enum` lines and `ret=`/`errors=` in `evidence.bindings`:

```text
struct Span path=subject::Span fields=start:u8,len:u8
enum Shape path=subject::Shape ctors=Circle(r:u8),Rect(w:u8,h:u8),Empty
op decode2 export=decode2 args=u8,u8 ret=(u64,usize) errors=subject::LebErr/Overlong=OVERLONG faults=off-by-one-consumed,drop-consumed
op classify export=classify ret=Shape faults=wrong-ctor
```

  The faults are `drop-consumed`, `swap-components`, `field-zero`, `field-flip`,
  `bool-field-flip`, `wrong-ctor`, `ok-as-err` and `off-by-one-consumed` (the
  LEB128 bug class: right value, wrong bytes consumed). `bool-field-flip` is
  opt-in for a declared record result with at least one direct `Bool` field; it
  supports the record directly or behind one `Result` or `Option`, and flips the
  first direct Boolean field while preserving all other fields. Variants, nested
  wrappers and records with only nested Boolean fields are refused. The WX-FAULT2
  fixture exercises its generated harness and aimed-attack checks. A value a
  host integer cannot hold is counted as `unreachable_by_type` in the manifest,
  never narrowed. The checked-in pilot is
  `tests/fixtures/wxa.warrant` with its bindings and generated harness
  (`tests/generated/wxa_evidence.rs`, `WARRANT_REGEN=1 cargo test -p
  coding_adventures_warrant_grammar --test wxa_regen` rewrites it);
  `tests/wxa_evidence.rs` also runs the ground evaluator against the generated
  model code on every composite domain within budget.

## Warrant v1: fixed-length byte arrays (VER04j WX-N)

`Bytes<N>` was always in the language; the binding now maps it to the Rust array
`[u8; N]` with the host type `bytes<N>` (a top-level parameter is `&[u8; N]`),
and `err_any=CASE` binds a host `Result<T, E>` whose error type is opaque:

```text
op x25519 export=x25519 args=bytes<32>,bytes<32> ret=bytes<32> err_any=LOW_ORDER faults=flip-result-bit,missing-error
```

`err_any=` requires the operation's error type to have exactly one case (W0704
otherwise): `Err(_)` cannot say which case occurred, so with several a wrong
error would still satisfy `f(..) == Err(CASE)`; use `errors=` for those.

A model value of the wrong length is unreachable by type (never padded or
truncated); an export that returns the wrong length fails the harness. A
`Bytes<N>` binder with N >= 2 enumerates a *sample* of the `256^N` values and the
manifest says `sample(SIZE)`; only N <= 1 is `full`. Until backlog LP-012 lands,
suite-level "exhaustive" totals include these sampled cases; the per-claim
`domain` field is the authoritative label. Fixed arrays of integers
(`[u32; 8]`) are not supported (backlog WD-015). The pilot is
`code/specs/x25519.warrant`; the compiled fixture is `tests/fixtures/wxn.warrant`.

## Warrant v1: `inout` parameters and `ensures` postconditions (VER04k WX-G)

An operation may take a parameter by mutable reference. The document stays
functional: the parameter's name denotes the **pre-state**, the operation's
**result carries the post-state**, and an `ensures` block states a relation
between them (`result` is the return value):

```text
op zeroize_bytes(buf: inout Bytes) -> Bytes
ensures zeroize_bytes:
  len(result) == len(buf)
  result == zeros(len(buf))
```

The post-state slot is the first of S1 to S4 that matches the result type (`R = P1`;
`Result<P1, E>`; a tuple whose last `k` components are the post-states; a `Result`
of such a tuple), else **W0713**; so are an inadmissible `inout` type (an `Option`,
a tuple), more than four `inout` parameters, `inout` on a `fresh` operation and an
`ensures` row that calls an operation or quantifies. `inout` and the declaration-level
`ensures` are **W0101** in a v0 document. `checker::resolve_post_slot` is the one
slot resolver, tested against a brute-force enumerator.

The binding names the host form of each mutable parameter and the export may be a
Rust path (trait methods included):

```text
op zeroize_bytes   export=zeroize_bytes    inout=buf:slice    faults=stale-post,skip-last-write
op zeroize_array32 export=Zeroize::zeroize inout=buf:array    faults=stale-post,skip-last-write
op zeroize_u64     export=Zeroize::zeroize inout=x:int:u64    faults=stale-post,cursor-off-by-one
op write_varint    export=varint::write ret=usize inout=out:vec faults=stale-post,drop-last-push
```

Forms: `slice` (`&mut [u8]`), `vec` (`&mut Vec<u8>` or `Vec<T>`), `array`
(`&mut [u8; N]`), `int:<ht>`, `bool`, `struct:<Name>`; `returned`, `slice-of:struct:`,
`vec-of:struct:` and `codec:` parse and are refused (W0704) until the stateful-objects
slice (VER04m S1). The generated adapter **copies the pre-state** (the value the claims
and rows use is never handed to the subject), calls the export by its fully qualified
path, and **reads the post-state back from the same buffer**. Each call of an operation
with an `ensures` block is monitored (`postcondition-violated: <op> row <i>`), and
`<op>/post` suites enumerate the rows over the parameters' domains with their honest
labels (`full`, `sample`, `set`, `edge`). Five faults (VER04k 4.8) make a broken
mutation detectable; a fault that does not apply to the operation is W0701.

Not emitted yet: `range` and `to_list` in generated code (W0701); the v1 corpus (the compiler is the v0
`ct_compare` profile), for which `corpus::inout_descriptor` gives the `inout` and
`post_slot` fields. The pilot is `code/specs/zeroize.warrant`; the compiled fixture is
`tests/fixtures/wxg.warrant`.

## Warrant v1: output bounds (VER04j WX-H)

A v1 `bound` block gains a fourth metric, `output`, that bounds the *size of the
successful result* (a `Bytes` length, a list's element count, the `Ok` payload of
a `Result`); a bound expression may use parameters, `len`, `to_int`, `unwrap_or`
and the new total helpers `imin`/`imax`.

```text
op decompress(data: Bytes, max_output: U32) -> Result<Bytes, LzError> fresh
bound decompress:
  output <= to_int(max_output)
  heap   <= 2 * to_int(max_output) + 8 * len(data) + 4096
```

For every operation with an `output` or `heap` row the generator registers
`exhaustive`/`property`/`fuzz` suites named `<op>/output-bound` and runs *every*
instance of the operation under an **allocation observer**: a counting global
allocator and a per-call window. The cap (64 MiB) is enforced by containment, not
by failing the allocation (a `GlobalAlloc` may not unwind, and a null return aborts
the process on stable Rust): the over-cap request is never made, its worker thread
is parked and abandoned, and the instance fails with `bound-heap-exceeded` and the
size it asked for. A test that tripped once fails its later observed instances
without running them, and at most 64 workers holding 1 GiB are ever abandoned.
The faults `ignore-limit`, `off-by-one-limit`, `limit-after-alloc` and
`truncate-silently` attack the limit parameter the `output` row mentions.
`tests/fixtures/wxh.warrant` (a toy run-length decompressor) with a vulnerable, a
wasteful and a capped subject is the pilot (`wxh_evidence`, `wxh_vulnerable`,
`wxh_wasteful`, `wxh_caps*`); no `lz*` API is touched.

WX-H generated runners opt into healthy-worker retirement before the terminal
TAP result and manifest. On Windows the idle worker uses a stop latch and
50 ms receive waits; the supervisor verifies actual OS-thread termination and
joins within a separate five-second cleanup cap. A cleanup failure withholds
the final TAP point and manifest. Calls already abandoned for timeout or an
allocation-cap trip are never joined. This is a Windows-only shutdown guarantee;
the other platforms retain their existing exit behavior. Existing adopter
harnesses need regeneration after the final Warrant source freeze to receive
the updated runner.

When a v1 document combines `ensures` rows with `heap` or `output` observations,
the generated positive suites compose the postcondition and observer around the
same returned value. Their manifest records per-test, per-operation counters
and the applicable heap, output, and ordered post-row results. Absent feature fields mean that the feature is not declared for the operation;
declared features retain explicit zero counts. Single-feature documents keep their
existing harness path and manifest shape.

For this combined mode, build, run, and write one suite in a fresh process.
Publication is deliberately limited to one mixed suite window per process so
filtered, faulted, repeated, or overlapping runs cannot be mistaken for the
same accepted observations. These records describe what the generated host
harness observed. They do not establish hidden-state completeness, source
refinement, or proof of the subject implementation.

## Warrant v1: pinned external tables (VER04j WX-E)

```text
vectors synthetic_digests:
  source "warrant-vectors-synthetic-v1/digests.tfv"
  sha256 b"<64 lowercase hex digits: SHA-256 of the file>"
  rows 23
  column msg: Bytes
  column md: Bytes<32>
  holds digest(msg) == md
```

The data lives in a TF01 TFV fixture under `code/specs/fixtures/`; the document
pins its identity. `evidence::load_document_tables` is the tool half
(`src/vectors.rs`): it checks the path rules, refuses symlinks, caps the file at
16 MiB and the table at 100,000 rows (250,000 per document), compares the SHA-256
**before** parsing, refuses maps with more than one entry, parses with the lane's
own TFV parser and decodes every row against its column types (W0708 / W0709 /
W0710); it never touches the network. The generator copies the verified bytes into
the package (`tests/generated/tables/<name>.tfv`, embedded with `include_bytes!`),
the generated test hashes the copy again (`corpus-malformed` on a mismatch), runs
`holds` per row, and records one manifest entry per table (`kind: "table"`,
`cases`, `rows_pinned`, `table_sha256`, `failed_ids`). `gen_evidence` materialises
and drift-checks the copies. A table whose expected column is constant is W0601.
The shipped fixtures are synthetic (`warrant-vectors-synthetic-v1`, README there
records provenance); adding a NIST/RFC set is an owner decision and the loader is
the hook.

The repository-wide `tests/v0_compat.rs` regeneration sweep also loads each
bound document's declared tables before compiling its harness. It compares
table-bearing harnesses and their checked-in copies byte-for-byte with the
existing table-aware generator; copies are read through the bounded,
symlink-refusing fixture reader. This covers the CRC adopter and, when
integrated, the IR adopter without changing their generated output or the v0
goldens.

## Warrant v1: sequence built-ins, checker and evaluator (VER04k WX-D1)

```text
model last_two(b: Bytes) -> Bytes = drop(b, len(b) - 2)       -- clamps at 0
model zeros(n: Int) -> Bytes = to_bytes(replicate(0u8, n))
claim prefix: forall b: Bytes, n: Nat. to_bytes(take(to_list(b), n)) == take(b, n)
```

Seven sequence forms are v1 built-ins: `take drop slice replicate range to_list
to_bytes` (VER04k section 2.2). Counts are `Int`; a negative count means zero and
a count past the end means "all of it", so `take(xs, -1) == []` and
`range(-3) == []`. `take`/`drop`/`slice` of any `Bytes` give a dynamic `Bytes`;
an empty list literal gets its element type from its position, so `to_bytes([])`
and `replicate([], n)` type-check. The five higher-order names `fold map count
all any` are reserved too, and refused with W0202 "not yet implemented in this
version" until WX-D2. In v0 all twelve stay ordinary identifiers. A v1 list
literal has at most 4,096 elements (W0602), a v1 identifier at most 128 bytes
(W0602), and a v1 parameter or quantifier binder may not spell any reserved
built-in (W0203).

The ground evaluator meters every v1 evaluation with work, depth, a cumulative
64 MiB data counter (each constructing node pays the `dsize` of its value,
including the type, constructor and error names a value stores) and a
65,536-element cap per sequence. A form checks the cap on the exact count, then
reserves its data, then charges its work, and only then allocates, so
`replicate(0u8, 2^70)` fails with W0703 having allocated nothing
(`tests/wxd_alloc_probe.rs`). `and`, `or` and `=>` short-circuit in v1.

Generated evidence emits `take`, `drop`, `slice`, `replicate` and `to_bytes` (`range`
and `to_list` are still W0701). A document whose harness calls `replicate` or
`to_bytes` is **metered**: a `Meter` value is passed to every expression and model and
charges what the ground evaluator charges, so the harness refuses (panic payload
`ModelBudgetExhausted`) exactly the evaluations the evaluator refuses
(`tests/wxd_build_evidence.rs`). Documents without those two forms are not metered yet
(VER04k 4.13 item 9, issue #23588).

The data counter bounds each value, not the memory of a whole evaluation: a read
of a binder deep-copies its value and charges nothing, so many reads of one
large value can take far more memory than its charge. VER04k section 9.1 (note
on E4) records this as an open hazard, tracked as backlog WX-RD1.

## Model-only claims (VER04m E18/V9)

A closed Boolean `claim` with no applied operation call, or a universally
quantified claim over supported complete finite domains, is evaluated as a
model lemma and recorded in the generated test manifest's `tests[]` rows with
`kind="lemma"`; the assurance report exposes these rows in `model_lemmas[]`.
Unsupported or sampled domains are refused; a passing row requires at least
one admitted case. These rows are diagnostic contract results: they do not
contribute subject strength, negative-control coverage, or citation
entitlement. By-value state closure, initialization witnesses, and adopter
integration remain separate work. A checked `state_role=init role_inv=M` may
select either the existing direct one-argument ground initializer witness or
the D167 zero-argument form `M(init()) == true`. The latter pins an explicit
no-argument identity and never implies a configuration or compiled-setting
claim.

## Portable corpus (VER04i WD-003)

`examples/gen_corpus.rs` compiles the checked `ct-compare` Warrant v0 source into
`code/specs/fixtures/ct-compare-warrant-v1/`. The generated corpus separates
`subject_op` calls from pure `model_call` reference expressions, enumerates the
closed supported domains in canonical order, and pins independent input and
expected-result digest streams. The first profile includes examples, exhaustive
suites and their required negative-control descriptors; it rejects sharding and
Warrant constructs outside the explicitly supported profile.

The independent stdlib-only validator is `code/scripts/warrant_corpus_oracle.py`.
It derives the accepted declarations and suite shape from the Warrant source,
then independently recomputes domains, refinements, example records and digest
streams. The Python BUILD tests also mutate the artifact to ensure missing or
misbound evidence is rejected. This validates corpus generation; it does not
run a subject lane or establish a proof.

```sh
cargo run -p coding_adventures_warrant_grammar --example gen_corpus -- --check
python3 ../../../scripts/warrant_corpus_oracle.py
python3 -m unittest discover -s ../../../scripts/tests -p test_warrant_corpus_oracle.py
```
## Resolved domains and the post-slot resolver (VER04r CV2-S2)

`coding_adventures_warrant_grammar::domain` publishes what the evidence generator uses to turn a
claim's binders into finite, ordered value sets, so a corpus emitter (the v2
`warrant-corpus-gen`, slice S3) calls the same code instead of re-deriving it.
Nothing about the generator's behaviour changed; the module is a public face.

| Item | What it is |
|---|---|
| `Domain` | the resolved descriptor tree of one binder (VER04r 5.1), after budget demotion; `domain_size()` (checked: `None` = does not fit a `u64`, i.e. over budget), `domain_bytes()`, `nth(i)`, `iter()` |
| `DomainEnv::new(&file)`, `domain_of_type` | the document's aliases, records, variants and error types |
| `resolve_binders(env, binders, claim_body, budget, label, span)` | declared types, the shift-count `NatCount` refinement, the VER04j 2.6 demotion and the `W0706`/`W0707` checks; returns `ResolvedBinders { domains, demotions, product, bytes }` |
| `unrank_product`, `rank_product`, `ProductIter::new(&domains, start)` | row-major products, **last binder fastest**, started at any product ordinal (the chunk jump of VER04r 5.4) |
| `resolve_post_slot_of`, `op_post_slot` | the VER04k 4.2 post-state slot (S1 to S4) over domains; `resolve_post_slot`, `slot_shape`, `PostSlot`, `SlotShape`, `inout_descriptor` are re-exported |

```rust
use coding_adventures_warrant_grammar::domain::{Domain, ProductIter};

let binders = [Domain::Bool, Domain::Opt(Box::new(Domain::Bool))];
// Row-major: the last binder varies fastest, and a chunk can start anywhere.
let from_ordinal_4: Vec<u64> = ProductIter::new(&binders, 4).unwrap().map(|c| c.ordinal).collect();
assert_eq!(from_ordinal_4, [4, 5]);
assert_eq!(binders[1].nth(0), Some(coding_adventures_warrant_grammar::codegen::EvalValue::Option(None)));
```

A binder's refinement filters the product and is not part of its domain; the
emitter evaluates it. The module documentation records two places where the
generator and VER04r 5.1 differ (the `NatCount` set and the signed edge sets) and
the byte-string order the harness prelude and VER04i 2.6 disagree on (which
also changes the case *set* of a `List` of byte strings).
`corpus.rs` and `gen_corpus` (the v1 compiler) are unchanged and stay frozen
until S13.

## Tests and regeneration

`tests/d197_single_transition_evidence.rs` is a fixture-only check of one generated
claim's actual native transition count. It runs an unfiltered `run_main`, checks the
writer's fresh manifest, and uses bounded reader/judge subprocesses for duplicate-call
and exact fault controls. It does not change generator behavior or provide adopter
evidence. Run the focused fixture and exact regeneration check with:

```sh
cargo test -p coding_adventures_warrant_grammar --test d197_single_transition_evidence
cargo test -p coding_adventures_warrant_grammar --test d197_single_transition_regen
```

When a generated harness is asked to write `WARRANT_EVIDENCE_OUT`, a manifest I/O
failure is reported as process exit status 1 after the complete TAP output has been
flushed. The runner prints a fixed diagnostic without echoing the output path; a
successful TAP run therefore cannot hide a stale or unwritten manifest.

From the Rust workspace:

```sh
cargo test -p coding_adventures_warrant_grammar
cargo clippy -p coding_adventures_warrant_grammar --all-targets -- -D warnings
cargo run -p coding_adventures_warrant_grammar --example regenerate -- --check
```

Omit `-- --check` to regenerate the two embedded modules after editing the
canonical files in `code/grammars/warrant`. Do not format/edit generated files;
their modules are excluded from rustfmt and tests compare exact emitter bytes.

The authored [syntax corpus](../../../specs/fixtures/warrant-syntax-v1/README.md)
is projected from JSON to LF-only TFV by the standard-library Python gate.
Runtime tests embed TFV rather than parse JSON. They compare syntax verdicts,
whole subtree witnesses and runtime-loaded/compiled AST equality on 57 cases.
Three adapter controls reject forced acceptance, forgotten witnesses and a
wrong-precedence grammar. The latter still parses its source but loses the
independently authored `product=2 * 3` subtree. A separate unit test proves this
distinction and a shortened witness must fail exact membership.

```sh
cargo test -p coding_adventures_warrant_grammar --test self_corpus -- --sabotage always-pass
```

This command must exit nonzero with three failing controls. BUILD checks that
from outside the harness. Ordinary runs pass 60 L0 checks plus regeneration and
adapter unit tests. Test adapters suppress raw source/parser exception text;
they use a shared-parser rule cap on bounded embedded fixtures, which is not a
multi-shape stack-safety proof or an implementation of VER04's full budgets.

Eleven source-stage tests separately check authored raw byte/line coordinates,
all scalar-boundary ranges of small mixed sources, invalid UTF-8 and forbidden
bytes, UTF-8 query boundaries, exact lowered limits and a dense 1-MiB newline
input. None exposes an untrusted-source lexer/parser. The shared CV04a range
API still deliberately refuses indentation/layout synthesis.

Some parser positives deliberately have duplicate names, a Bool/Int mismatch
or an unreachable refinement. Those belong to later checkers; their presence
demonstrates why a parsed tree must not be labelled a checked specification.

## Evidence generation (VER04h)

`warrant_grammar::evidence::compile_rust_evidence_harness` turns a checked
document into a Rust test target containing, for every `example` and `claim`,
the L0 case, a bounded-exhaustive suite, a property suite, a fuzz suite and
sabotage controls. The oracle is the *translated claim body*. See
`examples/gen_evidence.rs` and [VER04h](../../../specs/VER04h-warrant-derived-evidence.md).

`evidence::plan_evidence_registrations` exposes the checked suite's static
registration roster for host consumers. It preserves producer order and returns
each row's exact ID, kind, claim and primary operation, plus complete
source-ordered applied-call membership and the separately filtered telemetry
operation set. The planner requires the exact admitted Warrant source and raw
binding bytes in `EvidenceSourceContext`; it reparses and checks that context,
then derives state-role identities itself. Call sets are interned and exposed
as read-only operation-name indices. The planner derives vector-table
identities from checked `VectorsDecl` nodes; it does not read TFV payloads. The
generator still performs its normal pinned-table loading and row validation.
Plans are capped at 262,144 rows, 1,048,576 call edges, 16 MiB of
operation-name/registration metadata and 4,194,304 deterministic work units.
The work count is resource accounting only. The plan describes registrations,
not test outcomes or proof strength.

Internal negative-control detection is being upgraded under VER04h §6.1. The
current D202b source slice carries typed origin from each actual evaluation
through ordinary unmonitored exhaustive, property, and fuzz subject controls,
plus ordinary examples in packages without monitors, postconditions, or WX-F
driver bindings. For claims, a false predicate is creditable only when its
selected faulted adapter returned during that same case evaluation; a
short-circuited target cannot inherit a false result from another operand,
case, or shrink/minimization probe. Scalar replacement remains a valid adapter
completion even though it does not call the native export. Property shrinking
and fuzz minimization keep the first original failure origin; later probes
cannot donate detection. A zero-case or zero-admission member cannot claim
detection, while a later member may own its own real witness. Ordinary example
negatives classify the one evaluated value: `Some(false)` means detected,
`Some(true)` means no detection, and `None` is inconclusive. Public example
results still project through `truthy()` and preserve their existing panic
behavior. Public verdicts, stats, and manifest fields stay unchanged.
Monitored examples, monitor, postcondition, table, role-bearing, driver, and
other suite profiles remain open. Focused
D202a/D202b fixtures, D171 role/driver parity, and WXH parity were checked;
other enabled grammar fixtures and external generated harnesses still need
final regeneration and compatibility checks after the shared generator freeze.
The previously counted 21 external fuzz-negctl harnesses are a known interim
inventory, not the final affected-output inventory.

### By-value state-role observations (VER04m E8a, D005b2)

`evidence.bindings` can opt an operation into a checked by-value state role:
`state_role=step role_inv=M` records a step whose state is argument 0 and whose
successor is result tuple field 1; `state_role=init role_inv=M
init_example=name` records a selected, named initializer example. The current
profile covers configured one-argument and direct zero-argument initializers,
plus state-first step operations whose tuple result has state at field 1. Roles
are source-checked against the checked Warrant operation and nominal state type before the
generated harness records observations. Positive evidence points carry a
complete role roster, including an empty roster when no role operation was
called. The report consumer rechecks raw spec, source and binding identities
and summarizes closure/init observations. These records are diagnostic
witnesses for the named finite observations; they do not establish hidden
state completeness, implementation refinement, or proof strength. See
`tests/b2_*_evidence.rs` and `tests/b2_regen.rs` for actual writer fixtures and
regeneration checks.

## `profile algorithm` and `realizes` (VER33 section 4, ADL-001a)

```text
warrant logic_gates_model v1 profile algorithm   -- header: a profile needs v1
```

`WarrantFile::profile` is `Profile::Pure` (no clause, every existing document) or
`Profile::Algorithm`.  In the algorithm profile the guarded parser refuses, in
source order and at the offending word:

| Code | Refused |
|---|---|
| `W0801` | a bad `profile` clause (unknown name, missing name, twice, or on a v0 document) |
| `W0802` | `measure` (the `rec ... measure` form is named as `measure`); ADL-001b admits it later |
| `W0803` | `rec while loop for until repeat goto` (`fold` over `range` is admitted) |
| `W0804` | `F32` `F64` |
| `W0805` | `inout fresh vectors ensures driver mut mutable state effect io` |

`check_warrant` re-checks `W0804`/`W0805` over the AST (so a hand-built AST cannot
sidestep the parser).  A pure document is never scanned.

A realization is data in `evidence.bindings` (schema and validation only; nothing
consumes it yet):

```text
op nand_gate export=nand_gate faults=always_true realizes=logic_gates_model.nand_gate embedding=int-by-value
panic nand_gate a must be 0 or 1
panic nand_gate b must be 0 or 1
```

`parse_evidence_bindings` fills `EvidenceBindingFile::realizations` and refuses an
unknown embedding (the closed set `EMBEDDINGS` is `int-by-value`,
`bytes-identity`), `realizes` without `embedding`, a `panic` line without
`realizes`, and every bad template (`W0806`/`W0807`: empty, wildcard, duplicate,
more than 16, compiler-generated).  `validate_realizations(op_module, realizations,
&[ModelModule { module, profile }])` then refuses a missing model module or
function, a model file not in `profile algorithm`, and an arity or type mismatch
between the op and the model function under the chosen embedding.  The corpus is
`code/specs/fixtures/warrant-profile-algorithm-v1/`, driven by
`tests/profile_algorithm.rs`.

## `profile hardware` and the lane gate (VER04w slice 2)

`warrant NAME v1 profile hardware` parses to `Profile::Hardware`, and `Bits<N>`
(1..=16) parses to `TypeExpr::Bits`. Only the Rust lane implements the profile, so
the default entries refuse it with `W0809` and a lane id (`rust-parse`,
`rust-check`, `rust-eval`, `rust-l0`, `rust-evidence`, `corpus-v1`, `corpus-v2`,
`realizes-binding`, `rust-domain`). Opt in with `parse_hardware_document`, `check_hardware` and
`Evaluator::new_hardware`. Other diagnostics: `W0808` (`Bits<` without the
profile), `W0810` (construct or reserved name not admitted), `W0811` (bad width).
The checker types `Bits` (slice 3, below) and refuses with
`W0810` an AST that holds an unadmitted construct or a reserved name even when it
did not come from the parser. `type_mentions`, `tuple1_field_flip_last_eligible`
and `inout_descriptor` cannot return an error, so they fail closed for a hardware
file. Fixtures:
`code/specs/fixtures/warrant-profile-hardware-v1/`, driven by
`tests/profile_hardware.rs` and `tests/hardware_lane_gate.rs`.

### `profile machine`, `machine` and `refines` (VER04y slice 2)

`warrant NAME v1 profile machine` parses to `Profile::Machine`: everything `profile
hardware` admits, plus two declarations whose heads are *contextual* words (the shared
grammar and tokens do not change; elsewhere `machine` is an ordinary name):

```text
machine AccCarry:           refines acc_two_clock:
  state  AccState             impl     AccCarry2        impl|spec|abs|inv|boundary NAME
  inputs AccIn                spec     AccCarry         steps INT
  init   acc_init             abs      acc2_abs         control path { path }   (lo.cy, 0.1)
  step   acc_step             steps    2                ext|done|obs INT NAME
  out    acc_out              control  phase lo c2 hib
```

They parse to `Declaration::Machine` and `Declaration::Refines`, rows kept in source
order, duplicates included. One row per line: a second name or a second row word on a
line is `W0815` / `W0816`, as is a row word outside the block's set, a non-literal
`steps`, a malformed leaf path and the reserved `impl netlist`. `W0814` is a `machine`
or `refines` outside `profile machine` and the two words used as names inside it.

The gate is the hardware gate, extended: `Profile::is_hardware_family()` covers both
profiles, the `_hardware` entries read `file.profile` (no parameter), and every other
entry refuses with the `W0809` sentence naming the `machine` profile.
`validate_realizations` refuses an offered machine module with `W0809` (lane
`realizes-binding`). The checker's rules (slice 3) and the evaluator's (slice 4) are
below. A model
body that spans lines is wrapped in parentheses, which is how the spec's worked
examples are written. Fixtures:
`code/specs/fixtures/warrant-profile-machine-v1/`, driven by `tests/profile_machine.rs`
and `tests/machine_lane_gate.rs`.

### `Bits<N>` in the checker (VER04w slice 3)

`check_hardware` types the hardware profile: `Type::Bits(u32)`, `1 <= N <= 16`
(`bits::MAX_BITS_WIDTH`), with `+ - == != < <= > >=` (unsigned), `if`, `bit_and
bit_or bit_xor bit_not shl shr sar`, `extract<hi,lo>`, `concat`, `zext<M>`,
`sext<M>`, `bit`, `to_nat`, `to_bits<N>` and the literal `bits<N>(k)`. There is no
width inference and no implicit conversion: `a + 1` is `W0301`. A written width or
static argument out of range, or a shift count or bit index that is not an integer
literal, is `W0811`; the operators of VER04w section 6 (`*`, `div`, `rem`, a shift
by a `Bits` amount, `rotl`, `rotr`, `popcount`, `clz`, `ctz`, unary `-`) are `W0301`
with a message that names them. `bits`, `to_bits`, `extract`, `zext` and `sext` are
reserved only in a hardware document. `src/bits.rs` holds the value semantics
(total `u32` functions, checked against a `u128` reference); the evaluator and the
circuit builder come in slices 4 and 5.

A model body starts on the line of its `=`; the two-line form is `W0001`.

### `Bits<N>` in the evaluator (VER04w slice 4)

`Evaluator::new_hardware` evaluates a hardware document: `EvalValue::Bits { width,
value }` holds a canonical `value < 2^width`, every form of VER04w 3.5 evaluates
(arithmetic wraps modulo `2^N`; `concat` puts its first argument high; `zext<M>` and
`sext<M>` take the target width; a shift count or bit index of `N` or more is decided
before any host shift), and `codegen::run_hardware_examples` runs every `example` of
a document and reports `(name, passed)`. The budgets are the ordinary ones: work or
depth past `CodegenLimits` is `W0703`. The first hardware document is
`code/specs/hardware/nibble-alu.warrant`.

```rust
let results = run_hardware_examples(&file, CodegenLimits::default())?;
assert!(results.iter().all(|(_, passed)| *passed));
```

```text
warrant adder v1 profile hardware
  model sum_of(a: Bits<4>, b: Bits<4>, cin: Bool) -> Bits<4> = extract<3,0>(zext<5>(a) + zext<5>(b) + (if cin then bits<5>(1) else bits<5>(0)))
```

### Bit-blasting (VER04w slice 5)

The circuit builder is the separate crate `warrant-bitblast`. It owns `W0812` (a model
that cannot be bit-blasted: `*`, `to_nat`, `match`, tuples, lists, quantifiers, an
unknown model) and `W0813` (a bit-blast budget: AND gates, input bits, lowering nodes,
lowering depth), as `BlastCode`, because the diagnostic enums here are per phase.

### `machine` and `refines` checking (VER04y slice 3)

`profile machine` documents are checked: `check_hardware(&file)` validates flat-able state,
input and output types (`W0817`), the rows of every `machine` (`W0815`) and `refines`
(`W0816`), the wiring-only `abs` expression and its coverage, and types the `set<f>(agg, v)`
builtin. The checker evaluates nothing. The results are in `CheckedWarrantModule::machines` and
`refinements` (flat leaf layout, `abs_map`). Limits are `MachineLimits`; use
`check_hardware_with_machine_limits(&file, CheckerLimits::default(), limits)` to change them
(state bits 256 up to 1024, io bits 64 up to 128, steps 4 up to 8). The cases live in
`code/specs/fixtures/warrant-profile-machine-check-v1/`.

### Running a `machine` (VER04y slice 4)

`Evaluator::new_hardware` evaluates `profile machine` documents. `set<f>(r, e)` returns `r`
(a record or tuple) with field or component `f` replaced, and `==` on records and tuples is
structural. Two entry points run a machine:

```rust
let mut ev = Evaluator::new_hardware(&file, CodegenLimits::default());
assert!(ev.machine_init_holds("AccCarry", &state)?);
// The state after each step, one per input.
let states = ev.run_machine("AccCarry", &state, &inputs)?;
```

`init` is a predicate, so the caller names the starting state; `run_machine` does not require
it to satisfy `init`. A document that declares a `machine` or `refines` is checked
(`check_hardware`, default limits) once per evaluator, and nothing in it is evaluated if it
does not check. A state or input that is not a value of the declared type is refused
(`W0702`) before any step runs. One call is one evaluation: `CodegenLimits` bound work and
depth over the whole trace, the data meter bounds what is built, and the returned states are
bounded at 64 MiB (`W0703`). Run a longer trace in several calls. The evaluator does not run
`refines` claims; that is slice 6b.
