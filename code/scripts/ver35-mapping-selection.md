# Mapping slots retain every raw context

`ver35_mapping_selection.project_mapping_selection(payload)` accepts original
immutable ELF bytes and re-admits the complete unchanged rooted partial-data
view for every raw context BEFORE computing any selection. No DTO, parser,
provider, selection/dummy/hash policy, root, version or limit hook. Invalid
later records cannot hide behind an already selected real record. All earlier
limits, original records/IDs/words, unknown definitions and strict refusals stay
retained in the frozen parent; no strict API changes or automatic fallback.

This models only pinned LLVM Reader.cpp472–500/539–544/623–664 at
`0a5579eb649d3634a9c30ac873300cc2944fa070`: a nonzero FunctionHash is never
dummy. Otherwise require one virtual mapping, zero expressions, one region and
low two bits of its encoded word zero. This is a prefix predicate, not decoded
code kind or evaluated counter equality. Skipped/branch/MCDC kinds can meet it;
complete graph checks still reject cycles even when a native dummy prefix alone
would match. No claims about all native-accepted inputs or unused compiled code.

First NameRef occurrence creates a stable slot. Old real wins; old dummy stays
over new dummy; new real replaces old dummy without moving its slot. NameRef
alone determines the slot, even if FunctionHash or filename tables differ.
Every raw record retains its original ID, slot, dummy flag, decision and prior
selected raw ID. Slots keep first and final raw IDs; final flags derive from
those indices without changing earlier decision history. Shared indices avoid
per-slot copied record populations; processing is iterative and linear in the
admitted populations/terms/bytes.

Fresh private descriptions include the complete parent partial description and
unchanged strict disposition/refusal. They always say partial-data-only and
eligibility/capability not-evaluated. Dummy/slot metadata cannot establish the
semantic function universe or reconcile a raw-slot/report function discrepancy.
No expression/profile evaluation, expansion propagation, MCDC semantics, actual
source spans, independently complete instruction/effect universes, source/SDK/
production/tool/evidence binding or authenticated origin is established.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_mapping_selection.py

Literal known-name keys and mapping bytes pin transitions independently of
production selection code. Controls cover every dummy condition, low-tag versus
kind/count semantics, nonzero/max hash, all duplicate pairs/interleaving,
unchanged first slots/raw IDs, different hashes/tables, malformed/contradictory/
cyclic unselected inputs, original-byte strict refusal, fresh/frozen/private/
closed APIs, actual4096 duplicate records and4097 refusal plus4096 distinct
stable slots. No imported-state or limit replacement (CI-S16).

See [VER35eh](../specs/VER35eh-mapping-slot-selection-data.md), #22018 and
[rooted partial graph data](ver35-rooted-mapping-graphs.md). Fresh prerequisite
main integration/checks/review precede a delivery PR. Local retained inspections
remain bounded/private/data-only; no native parser/program or executor/store/
provider adoption, registry/key/account/enrollment/F13 or qualification operation.
