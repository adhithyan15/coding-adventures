# SAFEX09 — Source-Bound WIR Helper Receipts

**Status:** the scalar range helper is extracted and called by the checked
SafeX runtime. A test-only source-bound adopter is implemented at
`tests/safex_scalar_receipt.rs`; its positive test reconstructs the expected
WIR obligation and verifies a retained DRAT artifact with the kernel. Its
result is conditional WIR helper equivalence only. Rust source-to-WIR
semantics remain `assumed`, and linked production reachability remains
`not_established`. The adopter reads and pins the fixed eight-file frame; a
bounded live source-tree inventory guard now refuses unlisted and irregular
source entries before framing and frame verification. It applies to the trusted
local checkout and does not defend against concurrent tree mutation. This does
not prove Rust source semantics or a whole-language assurance claim.

## 1. Purpose and assurance boundary

SAFEX08 can independently recheck a DRAT proof only when its caller supplies
expected WIR and expected DIMACS reconstructed from independent inputs. This
slice defines how a small SafeX production helper may be selected from an
exact bounded Rust source snapshot, lowered through the existing confined Rust
frontend, associated with a separately specified WIR model, and paired with an
SAFEX08 artifact.

A successful receipt establishes all of the following concrete facts:

1. the receipt names the exact bytes of one `warrant-src-v1` source frame;
2. the selected source file, function, signature, and body spans are within
   those bytes and match the selector;
3. the confined frontend accepted the selected function and produced the
   committed WIR function encoding;
4. an independently supplied model identity and expected CNF match the
   artifact's WIR obligation exactly; and
5. the retained DRAT artifact passes the independent `drat-check` kernel.

It does **not** establish that the frontend's interpretation is equivalent to
Rust, that a source call is linked into the shipped binary, or that the model
is the intended SafeX requirement. The first two remain explicit trusted
assumptions/consumer evidence. Frontend acceptance is only a syntax/lowering
result. The receipt must say `source_to_wir_semantics: assumed` and
`linked_production_reachability: not_established` unless a later independent
source-semantics or build/linkage mechanism discharges them.

## 2. Versioned receipt inputs and identity

A receipt is reconstructed from four independently supplied inputs, never by
trusting fields copied from the artifact alone:

* **Source snapshot:** exact `warrant-src-v1` frame bytes, parsed by
  `parse_warrant_source_frame`. The frame digest is SHA-256 over the complete
  frame bytes. For the scalar classifier profile below, the selected file is
  the canonical frame-relative path `scalar.rs` (repository path
  `src/scalar.rs`); `lib.rs` and `program.rs` are separately pinned for the
  module declaration and source-visible caller check. Frame paths remain
  relative to the crate's `src/` directory; the `src/` prefix is a fixed
  mapping, not a receipt-selected prefix. Each file digest is SHA-256 over its
  exact content bytes.
* **Function selector:** exact path, function name, expected visibility,
  parameter names/types, return type, and independently pinned parser-AST
  spans. Parse the selected file with `rust_subset::parse_rust_file`; require
  exactly one matching function and compare the parser's byte-offset
  `FnDecl::span` and body span to those pinned AST spans before lowering or
  model construction. Raw textual declaration/brace offsets are separate
  source-inspection coordinates and must not be substituted for parser-AST
  spans. Recompute the selected function's canonical
  identity from its exact source slice and structural AST encoding. Reject
  stale/missing spans, duplicate names, nested or generic forms outside the
  eligible profile, and any parse/lowering refusal.
* **Claim/model input:** a distinct stable claim ID, claim statement/version,
  independent model-builder ID/version, and digest of the model source or
  canonical model inputs. Reconstruct expected WIR model and expected DIMACS
  from these inputs and the freshly lowered selected function. Never accept
  expected DIMACS, model identity, or function identity solely from receipt or
  artifact fields. A changed claim/model digest creates a different receipt
  identity even if the formula bytes happen to coincide.
* **Proof artifact:** the SAFEX08 `EquivalenceProofArtifact`, checked through
  `verify_equivalence_artifact(expected_function, expected_dimacs,
  expected_miter_kind, artifact)` and the configured `EquivalenceArtifactLimits`.
  The expected function and formula must be independently reconstructed before
  calling this verifier.

Use domain-separated SHA-256 identities with a schema/version tag and
length-prefixed fields. The receipt identity commits to the source frame
 digest, selected file path and digest, function name/signature/body span and
source-slice digest, canonical lowered WIR encoding digest, lowering profile
ID, claim ID/version, model-builder ID/version and model-input digest, exact
expected DIMACS digest, miter kind, and SAFEX08 obligation identity. The
artifact's own WIR/CNF identity remains a nested commitment, not a substitute
for reconstructing any input. Include the kernel name/version and successful
kernel result in the returned report; do not make the kernel result caller
editable evidence.

The source snapshot parser already provides finite admission bounds: at most
128 MiB frame, 4096 files, 8 MiB/file, 64 MiB aggregate content, normalized
UTF-8 `.rs` paths, and bounded tree depth/entries. The receipt parser must
reject before copying source contents and must use the SAFEX08 artifact
admission limits before formatting/hashing/parsing artifact strings. Any new
receipt-specific serialized input must have an explicit byte/record quota and
one-over tests. Do not claim producer peak-memory bounds from post-serialization
artifact size checks; either bound serialization before growth or report that
producer serialization peak is outside this receipt's bound. The SAFEX08
byte caps currently apply after the solver has produced DIMACS/DRAT strings
and before producer-side kernel replay; they do not bound solver memory or
peak serialization allocation. `SymbolicConfig` also has no general bit-width
cap today. This receipt must not imply a whole-solver or total-process memory
bound; a separate bounded serializer/solver-budget slice is required for that
claim.

### Live source-tree inventory admission

Before `canonical_source_files` reads or frames source bytes, and before
`validate_and_lower` parses or accepts a supplied frame, the test harness must
inventory the actual source tree rooted at the compile-time
`CARGO_MANIFEST_DIR/src`. The root and expected paths are fixed in the checked-in
test; no frame, receipt, environment variable, or artifact field may choose or
expand the walk root or trusted path set. The inventory must match the exact
eight-path manifest in §4 before the source-file read loop and before a source
frame is emitted. Receipt verification repeats the bounded inventory check
before parsing its supplied frame.

The recursive walk has explicit limits independent of the number of expected
files:

* Visit at most 64 filesystem entries total, including directories and
  non-Rust files; refuse before processing entry 65.
* Descend at most 8 directory levels below `src`; refuse before descending
  below the bound.
* Limit each component to 64 UTF-8 bytes and the complete slash-separated
  relative path to 128 UTF-8 bytes. Check both before appending to the traversal
  path.
* Require UTF-8, relative, normal path components with canonical ASCII names
  and `/` separators. Reject empty, `.`, `..`, separator-containing,
  absolute, drive-prefixed, or otherwise noncanonical entry names. Detect
  duplicate canonical Rust paths and compare the sorted result with the
  trusted manifest.

Inspect entry types without following links. Refuse a symlink root or any
symlink entry, whether its target is a file or directory, and never recurse
through a link. Refuse a non-regular entry with an `.rs` suffix before
descending into it. Ordinary non-`.rs` regular files may be ignored as source
content, but still count toward the entry, depth, and path limits; refuse other
special entries. Missing or additional `.rs` files, enumeration failures, and
all path or quota violations fail closed. The frame is generated from the
admitted sorted inventory, never from the manifest alone, so an unlisted new
`src/**/*.rs` file cannot be hidden.

Tests use a bounded temporary fixture tree, not mutations to the package's
real source directory. They cover the exact eight-file tree and sorted frame,
added and missing Rust files (including rejection before frame parsing or
generation), a reordered or duplicated frame path, root/file/directory
symlinks, duplicate and noncanonical names, a directory named with an `.rs`
suffix rejected before visiting its child, and exact/one-over entry, depth,
component, and relative-path limits. These tests establish admission for a
trusted local checkout. They do not defend against concurrent source-tree
mutation during the walk/read, establish Rust source-to-WIR semantic
faithfulness, or prove linked production reachability.

## 3. Eligible source profile and fail-closed rules

The first profile is a single-file, single-function proof target. It supports
only source and WIR constructs explicitly enumerated by the adopter's receipt
profile. It refuses on unsupported types, operations, casts, effects, external
calls, function pointers, macros, loops, memory access, panic paths, unresolved
names, or control-flow/termination not accepted by the selected proof query.
It refuses if any operation's Rust semantics differ from the WIR lowering or
symbolic evaluator semantics unless that difference is proven irrelevant by a
separate exact rule in the profile.

The current WIR lowering maps Rust `&&`/`||` to eager boolean `BitAnd`/`BitOr`.
That is not short-circuit Rust semantics in general; the initial helper profile
therefore requires a pure, total right-hand expression without effects, traps,
or unsupported operations, or refuses the helper. Arithmetic is lowered with
`OverflowMode::Wrap`; proof profiles must state and match the Rust source
integer type/overflow behavior, and may not silently equate checked arithmetic
with wrapping arithmetic. The current AST/lowering path does not model
`checked_add`/`Option`/`?` as an exact checked-counter helper; `WorkMeter::charge`
is therefore not an eligible first target without a separate faithful model.

The receipt must distinguish parser success, lowering success, symbolic proof
success, independent certificate-kernel success, source semantic faithfulness,
and linked production use as separate fields. Unsupported or ambiguous source
is `Refused`/`Unknown`, never a weaker proved result.

## 4. Source selection and call-site evidence

The existing `source_equivalence` module is designed for refusal-only export
selection and does not provide a source-bound helper receipt. A receipt API
must add an explicit helper selector rather than reinterpret public-export
selection. It records the helper's AST span and the exact source slice so edits
before, inside, or after the helper are visible through the file/frame digest
and selector checks.

For an adopter claiming “production-called”, the receipt inputs must also
include a source-visible direct call edge: caller file/function identity,
caller function span/body digest, call expression span, and the callee path.
The source analyzer may report that this edge appears in the snapshot, but
without an independently validated call graph/build linkage it must report
`linked_production_reachability: not_established`. A source call edge alone
must not be promoted to proof that the compiled artifact invokes the helper.
The adopter's build/runtime tests or separate linkage evidence must substantiate
that fact.

### Reviewed scalar source snapshot and selectors

The scalar adopter's fixed source profile is `warrant-src-v1` over exactly the
following eight sorted `.rs` paths. These digests were derived from Git blobs
at reviewed source commit `5fb91839cbbd9cdbc734f8f97d326314e1b29b4a`; they are
trusted profile inputs, not values learned from an incoming source frame or
receipt. The `ast.rs`, `checked.rs` and `lib.rs` digests were refreshed for regex-engine
0.7.0 (issue #22557, a legacy-parser fix), and the `ast.rs` digest again for
0.8.0 (legacy-parser anchors and code-point escapes). For 0.9.0 (legacy-profile
multi-line anchors and scoped flags, #22595) the `ast.rs`, `lib.rs` and
`program.rs` digests were refreshed, along with the byte offsets below; the
same three digests were refreshed again within 0.9.0 when compile memory was
bounded (#22626), where the caller's class parameter took the type that holds a
shared range table, and `program.rs` and its offsets once more when repeated bodies
stopped being recompiled. Bounded matching (#22639) refreshed
`lib.rs` and `program.rs` again, with the offsets, the module declaration's
included. Reporting a program's size (#22639, `program_size` and
`class_range_count`) refreshed them once more. The text of the helper, module
declaration, caller body and call expression is unchanged. If the reviewed source head changes before implementation or
publication, refresh the full table and selectors from that new reviewed Git
tree before using the profile.

| Frame path (relative to `src/`) | SHA-256 |
| --- | --- |
| `ast.rs` | `93119a75a6c3459eb190dad7a06473a8a53b257d15c995fdf415750e578449fc` |
| `casefold.rs` | `cea5cea92cf3ec66cd5ee4241bc6f97099d273dcdb4258e7fc66612f590f7f7e` |
| `checked.rs` | `5b290573a6d1e666a203f2e56ffeb748ce13cbbdcecca7e517209163fc2e764c` |
| `checked/runtime.rs` | `6d9ab1379c9659a1ae5213e51d7c376991ac8be156c9a63626c66074334b746c` |
| `lib.rs` | `ef62fda4679d3b16fa2f35991be0efe2061fed370d7ca201db434dd613c7b540` |
| `program.rs` | `27dc2ee05ff9789604074e2d841178070bc59c1a4801a4eb891f0862165d969a` |
| `scalar.rs` | `63a55c18738cd526119740be97b104b4f9d71c1c3560988855be8c66d01ebf23` |
| `unicode_tables.rs` | `446973f7f740038a9c4be4e3460eaade43b85cd926865e9087ed078d2d91a69c` |

The selected helper is `pub(super) fn scalar_range_relation(value: u32,
start: u32, end: u32) -> u8` in `scalar.rs`. Raw source inspection finds the
declaration beginning at byte 289 and the opening-brace-through-closing-brace
interval `[365, 472)`. These are not the confined parser's AST spans: for the
approved `scalar.rs` blob, `FnDecl::span` is `[303, 473)` and the AST body span
is `[365, 473)` (the parser includes the trailing newline in these AST ranges).
The adopter MUST compare both AST spans to these literal selector constants
before lowering or constructing the symbolic model; it may not merely capture
the parser-produced spans dynamically. The trusted `mod scalar;` declaration
in `lib.rs` spans `[2746, 2757)`. In `program.rs`, the
trusted `class_matches_checked` declaration begins at byte 83023, its body
spans `[83226, 83811)`, and the unique call expression
`scalar_range_relation(u32::from(ch), u32::from(range.start),
u32::from(range.end))` spans `[83459, 83541)`. Whole-file pins for `lib.rs` and
`program.rs` detect source changes around these spans, including comments,
raw-string decoys, call-before-charge edits, and mapping changes. This is a
reviewed byte-pinned snapshot check, not a general parser-proven call graph or
production-linkage proof.

The registered source claim is `SFX-CLAIM-RANGE-001`; the profile is
`safex-scalar-range-v1`; the independent model is
`safex-scalar-range-bits-v1@1`. The independently authored candidate model
source in `tests/support/safex_scalar_model.rs` is pinned by SHA-256
`bc307f1dca4a3ea56952ef940feef5fe3e2b9f4c3d0c857584acbc19c5218553`. The
model digest must be computed from the checked-in trusted model bytes, never
accepted as authority from receipt fields.

### Current reviewed diagnostic source frame

The preceding table and receipts remain historical for their reviewed source
snapshot. For the current source frame at reviewed head
`23ecef021182a660578629bf6e1ab561338ad772`, supersede only the historical
`ast.rs` and `checked.rs` digest values with this complete eight-file table:

| Frame path (relative to `src/`) | Current SHA-256 |
| --- | --- |
| `ast.rs` | `be89ef18265aa10e574be15d64f43e3b29c7d894afe35f59ddd254c3f990e0ed` |
| `casefold.rs` | `cea5cea92cf3ec66cd5ee4241bc6f97099d273dcdb4258e7fc66612f590f7f7e` |
| `checked.rs` | `d4ea0593adcde211962a1c8f20a09e72224e86db71ebfe3a603b9713aba60762` |
| `checked/runtime.rs` | `6d9ab1379c9659a1ae5213e51d7c376991ac8be156c9a63626c66074334b746c` |
| `lib.rs` | `ef62fda4679d3b16fa2f35991be0efe2061fed370d7ca201db434dd613c7b540` |
| `program.rs` | `27dc2ee05ff9789604074e2d841178070bc59c1a4801a4eb891f0862165d969a` |
| `scalar.rs` | `63a55c18738cd526119740be97b104b4f9d71c1c3560988855be8c66d01ebf23` |
| `unicode_tables.rs` | `446973f7f740038a9c4be4e3460eaade43b85cd926865e9087ed078d2d91a69c` |

The current Git blob identities are pinned alongside these values in SAFEX16.
Exactly two source files differ from the previous reviewed frame: `ast.rs`
implements the SAFEX13 `\\k<` diagnostic boundary, and `checked.rs` changes
only the test's expected byte-span end from 8 to 3. The six other file bytes,
the selected helper, module declaration, caller and source selectors are
unchanged. These new values are trusted constants; the test must not learn
them from a candidate frame. Existing receipts remain bound to their original
frame bytes. Any receipt reconstructed over this current eight-file frame has
a new frame digest and receipt identity.

regex-engine 0.7.0 (issue #22557, a legacy-parser fix) then changed `ast.rs`,
`checked.rs` and `lib.rs`, and 0.8.0 (legacy-parser anchors and code-point
escapes) changed `ast.rs` again. 0.9.0 (#22595, #22626, #22639) changed
`ast.rs`, `lib.rs` and `program.rs`, and moved the byte offsets as recorded
below. The table above holds the digests after all three. The text of the helper,
module declaration, caller body and call expression is unchanged.

## 5. Minimal SafeX adopter candidate and dependency

The smallest plausible production helper is a scalar range classifier:

```rust
pub(super) fn scalar_range_relation(value: u32, start: u32, end: u32) -> u8 {
    if value < start { return 0u8; }
    if value > end { return 2u8; }
    return 1u8;
}
```

The result codes are fixed: `0` means below the range, `1` means inside the
closed range, and `2` means above the range. Evaluation order is part of the
claim: test `value < start` first; only if false test `value > end`; otherwise
return inside. For reversed endpoints where both tests hold, below-start wins
and the helper returns `0`. At `value == end`, the range includes the endpoint
unless the first below-start test applies. The claim quantifies over every
`u32` triple, including reversed endpoints and values that are not Unicode
scalars. The production caller supplies a scalar converted from `char`; the
proof does not narrow the helper's input domain to those call-site values.

The helper belongs in a standalone parseable source file such as
`src/scalar.rs`, declared by a private crate-root `mod scalar;`. The restricted
`pub(super)` visibility is supported by the confined Rust parser and permits
the sibling `program` module to call it without adding a public crate API. The
source-bound selector hashes and parses the exact helper file and binds the
selected function's `pub(super)` signature and body spans. Other restricted
visibilities, including `pub(crate)`, are outside the parser profile and must
be refused.

The helper is extracted in `src/scalar.rs`, declared by private `mod scalar;`,
and called by `class_matches_checked` immediately after the existing
`meter.charge()`. The caller maps `0` to the existing `high = mid` path, `2` to
`low = mid + 1`, and `1` to the existing `Ok(!class.negated)` result. Runtime
tests show checked matching uses the helper and preserves results, including
direct classifier cases for reversed endpoints. The helper keeps the
below-first comparison order, adds no duplicate endpoint comparisons in the
caller, and leaves the charge count and binary-search transitions unchanged.

The test-only adopter is in `tests/safex_scalar_receipt.rs`. It admits the
actual source tree against the fixed eight-file manifest before reading or
framing the source, then selects the helper from that pinned frame,
reconstructs expected WIR/CNF with the private independent bit model, and
checks the retained artifact through the DRAT kernel. Verification repeats the
inventory admission before parsing the supplied frame. The bounded walker
rejects symlinks, unlisted or missing Rust files, noncanonical names, and
quota excess. It assumes a stable trusted local checkout during the walk and
does not prove source-to-WIR semantics or linked production reachability.

When `SAFEX_SOURCE_RECEIPT_OUT` requests a positive test export, the harness
must create the requested output directory with one atomic `create_dir`;
existing directories, files, or symlink roots are rejected. Every fixed
artifact file, including the checksum manifest, must be opened exclusively
with `create_new` and written with `write_all`, so an existing leaf or symlink
is rejected without truncation or following it. The path's parent and the
environment value are supplied by a trusted, stable test harness. This is a
no-overwrite guarantee for the requested output root and files, not a sandbox
or a defense against concurrent changes to that trusted parent.

The current confined parser/lowerer accepts this standalone source profile:
`pub(super)`, three `u32` arguments, `u8` return, suffixed `u8` literals,
comparisons, `if`, and explicit `return`. A symbolic WIR model independently
encodes the priority relation into an eight-bit result from unsigned `u32`
comparisons. The complete 96-bit input domain is covered symbolically, not by
finite testing. The query must use explicit `SymbolicConfig` limits and the
SAFEX08 certificate admission defaults, and must retain exact DIMACS/DRAT and
independently reconstructed expected CNF. `Proved` is acceptable only for a
bit-blasted mismatch obligation with a fresh retained-certificate kernel check;
a structurally false miter may be recorded as a smoke test but is not the
nontrivial classifier receipt. Wrong priority and wrong endpoint models must
produce counterexamples. A local feasibility probe accepted and lowered the
helper, produced a bit-blasted DRAT artifact, and independently reconstructed
matching CNF; its artifact and limits are recorded outside the source repository
in `/workspace/safex-warehouse/probes/source-range/README.md`. That probe is
conditional WIR-scope feasibility only. It is not a source-bound receipt, does
not prove Rust source semantics, and does not establish linked production use.

The extracted classifier preserves the checked matcher's existing charged
range classification and binary-search behavior. The adopter provides the
conditional WIR helper receipt described above. Source-semantics proof and
production-linkage evidence remain future work. `WorkMeter::charge` remains a
poor first target because it depends on checked overflow, `Result`
construction, and early error control that the current WIR profile does not
faithfully represent.

## 6. Trust inventory and assurance tier

A valid source-bound receipt provides **WIR helper equivalence with retained
kernel-checked certificate**, conditional on:

* the confined Rust parser/lowerer and their AST span accounting;
* the WIR semantics, symbolic execution, miter construction, and model builder;
* the assumption that the selected source helper's Rust semantics match its
  WIR lowering profile;
* the assumption that the independently supplied claim/model is the intended
  requirement; and
* separate evidence that production build/linkage reaches the source call
  edge.

The DRAT checker is independently exercised and is the only component that
checks the retained certificate. The receipt does not claim a source-level
formal proof, a proof of the frontend, whole-language conformance, all inputs
for source semantics, or an unconditional SafeX release-tier promotion.
Assurance reporting must keep the source semantic and linkage gaps visible and
must not rename this result “Verified SafeX” without separate review and
closure evidence.

## 7. Required tests for the adopter

The adopter must test:

* exact-source binding: change a byte in the selected function, signature,
  function span, selected path, or caller edge and reject the old receipt;
* mutate a byte in each of the eight registered `.rs` files and reject the
  candidate against its trusted digest before Rust parsing, lowering, model
  callback, or symbolic input creation; do not derive replacement digests
  from a self-consistent candidate frame;
* file/frame changes outside the function and reordered/duplicate/missing
  selectors reject stale or ambiguous identities;
* wrong function, wrong claim ID/version, wrong model-builder identity, wrong
  model input digest, wrong expected CNF, wrong miter kind, altered proof, and
  absent proof reject;
* independent expected function/CNF reconstruction is required; replaying
  only the artifact's own fields cannot pass as source-bound verification;
* source frame, selector, function encoding, DIMACS, DRAT, and serialized
  receipt quotas reject one-over values before large allocations/parsing;
* unsupported constructs/effects, eager-boolean side-effect cases, checked
  arithmetic, and unsupported return/control-flow paths fail closed;
* successful scalar range-classifier receipt checks the exact helper and
  below-first priority model, retains its artifact, and passes a fresh
  independent kernel check;
* reversed interval input where both below and above predicates are true returns
  code 0; an above-first mutant is falsified; equality at the upper endpoint
  returns code 1, and an exclusive-end mutant is falsified;
* an inequivalent or mutated helper cannot receive a proved receipt.

The updated test-only adopter enumerates the live `src/` tree within fixed
entry, depth, component, and path limits and requires exactly the eight trusted
Rust paths before reading/framing or parsing/verifying a receipt. It does not
defend against concurrent source-tree mutation, prove source-to-WIR semantics,
or establish linked production reachability.

A finite table of inputs may be included as regression coverage but is not
substitute for the symbolic WIR equivalence proof and is never reported as
exhaustive over `u32`.
