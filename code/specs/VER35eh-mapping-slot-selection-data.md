# VER35eh — Retained raw contexts and pinned mapping-slot metadata

Work item #22018 under #22014/#22013/#21303/#21161/#21158. Commit before code.
Exact-head active PR failures/conflicts and dependency-ready main deliveries
take priority. This is a separately named PARTIAL DATA view, never a semantic
function universe or a substitute for a required strict checker.

## Closed original-byte boundary and complete raw admission

Add `ver35_mapping_selection.project_mapping_selection(payload)`, accepting
original immutable ELF bytes only. Re-admit the complete unchanged rooted
partial graph view for EVERY raw record before selection. Keep all original
regions, prefixes, records, IDs, unknown definitions and strict dispositions
through the frozen parent view. No parser changes, skipped/unselected malformed
input, fallback to another profile, default operator, rebasing or evaluation.
No caller selection/dummy/hash policy, DTO/parser/backend/provider/root/version/
limit option. Every existing cap and refusal remains unchanged.

## Pin the narrow native metadata rule

Public LLVM0a5579eb649d3634a9c30ac873300cc2944fa070
`llvm/lib/ProfileData/Coverage/CoverageMappingReader.cpp` defines:

- Lines539–544: nonzero FunctionHash is never dummy; hash0 delegates to the checker.
- Lines472–500: exactly one virtual mapping, zero expressions, exactly one region,
  and low two bits of the first encoded region word equal zero.
- Lines623–664: first NameRef creates a stable slot; old real wins, old dummy wins
  over new dummy, new real replaces old dummy in its existing slot.

The low-two-bit condition is deliberately NOT code-kind or effective-count
equality. Supported skipped/branch/MCDC words may satisfy it, even with direct
counters in subsequent fields. A gap's high coordinate bit does not change the
first encoded region word. Complete prior graph admission still applies; e.g.
a one-file expansion cycle refuses before any selection metadata is returned.
This narrow profile models the already-admitted records in their original
section order; it does not claim all inputs accepted by the native reader.

Use exact previously admitted NameRef integers as lookup keys, not filename
labels, FunctionHash equality or guessed decoded semantic names. Keep initial
slot order stable across replacements. All raw records, including ignored and
superseded records, stay retained. Record each raw ID, slot index, dummy flag,
decision (insert/replace/keep-real/keep-dummy) and previous selected raw ID at
that decision, plus each slot's first raw ID and final selected raw ID. A
replacement does not allocate a new slot. Final selected flags are derived
from slot/raw indices without rewriting earlier decision history.

Native dummy/slot metadata is not proof of unused code or complete semantic
selection. It does not resolve any raw-slot versus reported-function discrepancy.
Do not call a native statistics counter, slot count or matching count a complete
function/effect universe. Counter/profile/source/SDK/origin binding stays open.

## Immutable bounded descriptions

Return frozen parent/record/slot tuples. Build a bounded dictionary keyed by
actual record NameRefs and one linear record/slot list; no copied per-slot
populations or candidate fan-out. Work/storage/descriptions remain linear in
admitted records, terms and bytes. No recursion/path enumeration/native parser.

Fresh descriptions preserve the entire parent's partial diagnostic description
and its unchanged strict disposition/refusal, plus raw decisions and final slot
indices. No plaintext names/paths or input-dependent error text. Always status
partial-data-only and eligibility/capability not-evaluated, including fully
observed or all-dummy inputs. Expose pinned metadata scope separately from
semantic function selection, expansion/MCDC evaluation, live profile binding,
actual source spans, complete universes/effects and authenticated origin.

## Independent controls and delivery

Use original-byte literal known-name-key fixtures and explicit independent
mapping words. Cover all dummy-prefix conditions and hash0/nonzero/max, low-tag
versus code/count semantics, multiple/interleaved names and replacements, stable
slots/original IDs, same NameRef with different hashes and filename tables,
all duplicate transition pairs, malformed later unselected input, inactive
conflict/cycle refusal before selection, unknown/strict refusal retention,
original identities, frozen/fresh/private models and closed API. Exercise the
real4096-record cap and4097 refusal without limit/imported-state hooks.

Run focused coverage, full related tests, registry contract/runner/new command,
Ruff, full docs/lessons/diff and exact-head independent security review before
verified shelving. Any retained inspection stays private/bounded/data-only,
preserves strict refusals and cannot authenticate execution. Dependency-ordered
actual main merges and fresh integration/review precede a main PR. Return the
borrowed warehouse after shelving; do not delete that physical checkout.
No native/candidate execution, executor/store/provider adoption, registry/key/
account/enrollment/F13 or package qualification operation.


## Fresh-main delivery boundary

This delivery starts from actual main
`b3317e71110d897b780d5bb0c677ede4fef01bb4`, after rooted partial DATA PR22097
actually merged its expected reviewed head. All18 recursively imported
production/test Python prerequisites have identical bytes/modes to reviewed
selection shelf `b487272fd800cf96a8406be3ea6647b1c7149e52`.

Preserve this whole normative prefix and every original non-spec blob/mode.
Commit the spec before importing the original tests and implementation. Run
focused meaningful coverage, the bounded pure related suite, registry contracts
and only the new command, scoped policy/Ruff, docs/lessons/whitespace and exact
source/preservation review before the normal protected PR. No raw/private
actual artifact or native/SDK/source program is inspected or executed.

The original strict graph API/refusal and all complete raw contexts remain
unchanged. Matching slots or native-looking counts cannot establish a complete
function/effect universe, source/producer authentication, capability judgment
or release qualification. This stays partial DATA with eligibility unevaluated.
