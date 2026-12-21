"""Retain every context while modeling pinned native mapping-slot metadata.

VER35eh uses the narrow hash/prefix rule in LLVM Reader.cpp472–500/539–544,
then the stable-slot replacement rule623–664. These are metadata predicates,
not statements about the complete shipped function universe or unused code.
All original contexts are admitted first; selection never hides invalid data.
"""

from __future__ import annotations

from dataclasses import dataclass

import ver35_rooted_mapping_graphs as rooted_data


class MappingSelectionError(Exception):
    """Fixed refusal without names, paths, hashes or input-dependent details."""


@dataclass(frozen=True)
class RecordSelection:
    function_index: int
    slot_index: int
    dummy: bool
    decision: str
    previous_function_index: int | None


@dataclass(frozen=True)
class MappingSlot:
    name_group: int
    first_function_index: int
    selected_function_index: int


def _dummy(function, prefix, batch):
    # Native checks low TAG bits, not decoded kind or an evaluated count.
    # Full admission already proved the sole array belongs to the sole file.
    return (function.function_hash == 0 and len(prefix.virtual_files) == 1
            and not prefix.expressions and len(batch.regions) == 1
            and batch.regions[0].word & 3 == 0)


@dataclass(frozen=True)
class MappingSelection:
    rooted: rooted_data.RootedMappingGraphs
    records: tuple[RecordSelection, ...]
    slots: tuple[MappingSlot, ...]

    def describe(self):
        parent = self.rooted.describe()
        return {"profile": "ver35-llvm7-mapping-slot-metadata-v1", "status": "partial-data-only",
                "scope": "pinned-native-nameref-slot-metadata-over-all-admitted-raw-contexts",
                "identity": dict(parent["identity"]), "rooted_graph_data": parent,
                "strict_all_definition_profile": parent["strict_all_definition_profile"],
                "record_order": "original-section-order", "slot_order": "first-nameref-occurrence",
                "records": [{"function_index": row.function_index, "slot_index": row.slot_index,
                             "dummy": row.dummy, "decision": row.decision,
                             "previous_function_index": row.previous_function_index,
                             "final_selected": self.slots[row.slot_index].selected_function_index == row.function_index}
                            for row in self.records],
                "slots": [{"name_group": row.name_group, "first_function_index": row.first_function_index,
                           "selected_function_index": row.selected_function_index} for row in self.slots],
                "dummy_scope": "pinned-zero-hash-and-serialized-prefix-predicate-only",
                "semantic_function_selection": "not-established", "function_universe": "not-established",
                "instruction_universe": "not-established", "mapping_completeness": "not-established",
                "expression_evaluation": "not-performed", "expansion_counter_resolution": "not-performed",
                "mcdc_graph_validation": "not-performed", "counter_profile_binding": "not-established",
                "source_span_binding": "not-established", "source_native_binding": "not-established",
                "complete_effects": "not-established", "origin": "not-authenticated",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def project_mapping_selection(payload):
    try:
        rooted = rooted_data.project_rooted_mapping_graphs(payload)
    except rooted_data.RootedGraphError:
        raise MappingSelectionError("mapping selection rooted admission refused") from None
    regions = rooted.regions
    references = regions.prefixes.references
    functions = references.filenames.envelopes.functions
    lookup, slots, decisions = {}, [], []
    # One slot/index list and one decision per actual record. The whole parent
    # was admitted before this loop: ignored rows are never a parsing shortcut.
    for function, prefix, batch, link in zip(functions, regions.prefixes.prefixes, regions.batches, references.links, strict=True):
        dummy = _dummy(function, prefix, batch)
        slot_index = lookup.get(function.name_ref)
        previous = None
        if slot_index is None:
            slot_index = len(slots)
            lookup[function.name_ref] = slot_index
            slots.append(MappingSlot(link.name_group, function.index, function.index))
            decision = "insert"
        else:
            slot = slots[slot_index]
            previous = slot.selected_function_index
            if not decisions[previous].dummy:
                decision = "keep-real"
            elif dummy:
                decision = "keep-dummy"
            else:
                decision = "replace"
                slots[slot_index] = MappingSlot(slot.name_group, slot.first_function_index, function.index)
        decisions.append(RecordSelection(function.index, slot_index, dummy, decision, previous))
    return MappingSelection(rooted, tuple(decisions), tuple(slots))
