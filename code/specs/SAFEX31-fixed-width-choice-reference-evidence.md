# SAFEX31: Independent evidence for fixed-width frontend choices

## 1. Purpose and scope

Specify a finite synthetic reference experiment before extending the admitted
Pomsky or Rosie CPU profiles beyond their existing literal/class sequences.
This slice changes no frontend, VM, runtime default, dependency grant or host
authority. It supplies independently authored expected behavior for a possible
later profile. Dataset acquisition and source mining remain paused. These cases
are conformance fixtures, not a representative corpus or a compatibility rate.

Existing warehouse class profiles and their recorded observations remain
immutable. No successful experiment makes their parent PRs merged, establishes
performance, admits general PEG constructs or qualifies SIMD/GPU execution.

## 2. Closed model and eligibility

Each model node is exactly one of a nonempty UTF-8 literal, a nonempty sorted
distinct ASCII membership list, an ordered nonempty sequence, or an ordered
choice with at least two arms. Unknown fields, malformed nodes and excessive
depth, nodes, arm edges or data are errors. Each case supplies its unchanged
upstream source separately: the model neither parses frontend source nor
imports a SafeX frontend, generated regex or VM matcher.

Compute widths with checked additions. A literal has its UTF-8 byte length;
an ASCII class has width one; a sequence sums child widths. A choice is eligible
only if all arms have the same positive byte width and are recursively eligible.
The initial Rosie cases use printable ASCII literals and the existing admitted
positive ASCII class forms. Pomsky cases use known admitted literal/class forms;
new normalization or escape semantics are outside this experiment.

The fixture generator and model have explicit limits, independent of future
frontend limits: depth 16, 256 nodes/case, 16 arms/choice, 256 total arm edges,
4,096 literal bytes/case, 256 membership entries/case, 512 texts/case, 4,096
UTF-8 bytes/text and 1,000,000 model work units/case. Refuse exhaustion before
enumeration or observation. Do not enumerate a choice's Cartesian language.

Maintain separate interpreters: an ordered PEG interpreter returns the first
successful arm's endpoint, while a regular-language interpreter keeps possible
endpoints so a failed continuation may retry. For eligible trees, every success
at a fixed starting offset ends at the same offset. Induction over literals,
classes, sequences and equal-width choices therefore makes continuation unable
to distinguish committed choice from retry under capture-free Boolean/whole-span
results. Check agreement independently for every admitted fixture/input.

Include an out-of-profile counterexample: choice between `a` and `ab`, followed
by `c`, on `abc`. PEG commitment fails while regular-language retry succeeds.
This demonstrates why unrestricted choice cannot be lowered by this argument.
It is an expected model disagreement, not an admitted positive test or evidence
that either upstream language is invalid. Equal-width arm reordering may be
observationally invisible; do not claim a Boolean/span witness for that fault.

## 3. Source syntax and operations

Pin Pomsky v0.12.0 and Rosie v1.4.1 source/compiler identities already used by
the class reference experiment. Record the exact source facts separately from
native observations. In particular Rosie's sequence and `/` have equal
precedence and associate right in the pinned RPL documentation. Do not render
unbracketed sequences as regex-like alternation arms.

Rosie cases put choices inside explicit raw braces. Each arm is one literal,
class or raw group; a multi-item arm is itself a raw group. Candidate examples
include `{"ab" / "cd"}`, `{{"a" [bc]} / {[de] "f"}}` and
`{"x" {"a" / [bc]} "y"}`. Their native acceptance is a measured obligation,
not assumed here. Cooked parentheses and implicit token boundaries remain out
of scope. Pomsky source uses explicitly grouped, pinned-source choice syntax.

Compare AtStart, WholeText and Search selected UTF-8 byte spans and Booleans.
Rosie's native prefix entry is observed at each UTF-8 boundary. WholeText may
filter the prefix endpoint and Search may select the first successful prefix
only after equal-width eligibility is established. These adapters do not model
general variable-width PEG behavior. Pomsky's compiler output is observed with
the pinned Rust regex matcher using explicit AtStart/WholeText wrappers and
unchanged Search, as in the earlier reference experiment.

## 4. Collection and failure accounting

Freeze the model/source/text inputs, generator and expected results before
running reference tools. Inputs cover disjoint and overlapping arms, shared
prefixes, duplicate accepted branches where upstream permits them, nested
choices/sequences, Unicode/NUL input, every ASCII input byte, exact hits and
prefix/suffix distractors. Retain initial discrepancies without silently
repairing fixtures after observing an upstream result.

Use the existing bounded application-boundary process interface: pinned
executable/library/runtime hashes, injected arguments and input, finite time,
CPU/address-space/stack/output/descriptor limits, concurrent drains and explicit
kill/reap. The application owns files/processes; production libraries gain none
of these services. This is not a filesystem/network sandbox.

Use a fresh observation directory. Preserve raw requests, stdout, stderr,
exit/API statuses, diagnostics, tool/source identities and all observations.
Reference compiler refusals are separate from matches; API/process/protocol
failures are failed observations, never successful no-match. For Rosie, semantic
compile refusal requires API success, zero pattern handle and nonempty validated
diagnostics, following the forward strict validator. Supplementary unsupported
source is compile-only unless separately specified; do not assign model spans
to it or count it as positive profile coverage.

## 5. Qualification and subsequent implementation

Test model eligibility/work/depth/node/data limits and the commitment
counterexample with owned values. Demonstrate that dropped alternatives and
incorrect class membership change some expected fixture result. Check model
output schemas, UTF-8 boundaries, complete per-pattern/per-text/per-scope
accounting and immutable input hashes before and after collection. Retain
independent raw-protocol and summary reconstruction before using the fixtures
to qualify frontend code.

A later frontend slice must first amend its own specification and grammar,
preserve earlier fixtures, bound aggregate arm/node/work/storage costs before
allocation, lower finite choices without Cartesian expansion and call the
checked VM constructor. No safety policy, snippet-composition check, logical
meter, dynamic budget or typed refusal may be weakened. Core refusals stay
refusals. Broader semantic or performance claims require separate evidence.

Delivery uses reviewed, scanned warehouse commits and small parent-first PRs
under CI-S19. This experiment does not authorize an aggregate frontend/VM PR
or publication of an archive.
