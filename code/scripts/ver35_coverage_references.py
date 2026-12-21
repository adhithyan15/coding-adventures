"""Legacy-key byte correspondence is neither authentication nor semantics.

Store each byte group's occurrences once. Thousands of raw records can point
at one group without multiplying thousands of duplicate candidate lists.
VER35eb; dummy/semantic selection and mapping bodies remain uninterpreted.
"""

from __future__ import annotations

import hashlib
from dataclasses import dataclass

import ver35_coverage_envelopes as envelope_data
import ver35_coverage_filenames as filename_data
import ver35_profile_names as name_data


class CoverageReferenceError(Exception):
    """Fixed refusal without byte labels, paths, hashes or caller values."""


def _key(payload):
    # Established implementation for LLVM's legacy lookup format ONLY. This
    # value authenticates nothing and is not the SHA256 byte identity below.
    try:
        digest = hashlib.md5(payload, usedforsecurity=False).digest()
    except ValueError:
        raise CoverageReferenceError("legacy lookup implementation unavailable") from None
    return int.from_bytes(digest[:8], "little")


@dataclass(frozen=True)
class LookupGroup:
    key: int
    payload: bytes
    occurrences: tuple[tuple[int, ...], ...]


class _Groups:
    """Owned construction state; freeze copies every mutable occurrence list."""

    def __init__(self):
        self._indices, self._rows = {}, []

    def add(self, key, payload, occurrence):
        index = self._indices.get(key)
        if index is None:
            index = len(self._rows)
            self._indices[key] = index
            self._rows.append((key, payload, [occurrence]))
        else:
            if self._rows[index][1] != payload:
                raise CoverageReferenceError("raw reference byte agreement differs")
            self._rows[index][2].append(occurrence)
        return index

    def find(self, key):
        return self._indices.get(key)

    def freeze(self):
        return tuple(LookupGroup(key, payload, tuple(occurrences)) for key, payload, occurrences in self._rows)


@dataclass(frozen=True)
class FunctionLink:
    function_index: int
    name_group: int
    filename_group: int


@dataclass(frozen=True)
class CoverageReferences:
    filenames: filename_data.CoverageFilenames
    profile_names: name_data.ProfileNames
    filename_groups: tuple[LookupGroup, ...]
    name_groups: tuple[LookupGroup, ...]
    links: tuple[FunctionLink, ...]

    def describe(self):
        identity = envelope_data._identity
        functions = self.filenames.envelopes.functions
        return {"profile": "ver35-llvm7-reference-correspondence-data-v1", "status": "data-only",
                "identity": identity(self.filenames.envelopes.sections.payload), "raw_version_word": 6,
                "lookup_key_scope": "legacy-format-only-not-authentication", "byte_agreement": "exact-bytes",
                "filename_tables": [{"module_index": row.module_index, "encoded": identity(row.encoded),
                                     "decoded": {"identity_scope": "derived-filename-string-payload", **identity(row.decoded)}}
                                    for row in self.filenames.tables],
                "profile_blocks": [{"block_index": row.index, "encoded": identity(row.encoded),
                                    "decoded": {"identity_scope": "derived-profile-name-payload", **identity(row.decoded)}}
                                   for row in self.profile_names.blocks],
                "filename_groups": [{"key_hex": f"{group.key:016x}", "encoded": identity(group.payload),
                                     "module_indices": [position[0] for position in group.occurrences]} for group in self.filename_groups],
                "name_groups": [{"key_hex": f"{group.key:016x}",
                                 "label": {"identity_scope": "derived-profile-name-label", **identity(group.payload)},
                                 "occurrences": [{"block_index": position[0], "name_index": position[1]} for position in group.occurrences]}
                                for group in self.name_groups],
                "functions": [{"function_index": link.function_index, "name_group": link.name_group, "filename_group": link.filename_group,
                               "name_ref_hex": f"{functions[link.function_index].name_ref:016x}",
                               "filenames_ref_hex": f"{functions[link.function_index].filenames_ref:016x}",
                               "function_hash_hex": f"{functions[link.function_index].function_hash:016x}",
                               "mapping": identity(functions[link.function_index].mapping)} for link in self.links],
                "semantic_function_deduplication": "not-performed", "dummy_selection": "not-performed", "region_decoding": "not-performed",
                "path_resolution": "not-performed", "virtual_file_mapping": "not-established", "function_universe": "not-established",
                "instruction_universe": "not-established", "mapping_completeness": "not-established", "source_span_binding": "not-established",
                "source_native_binding": "not-established", "complete_effects": "not-established", "origin": "not-authenticated",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def correlate_coverage_references(payload):
    try:
        filenames = filename_data.decode_coverage_filenames(payload)
        profile_names = name_data.decode_profile_names(payload)
    except (filename_data.CoverageFilenameError, name_data.ProfileNameError):
        raise CoverageReferenceError("raw reference byte admission refused") from None
    file_index, name_index = _Groups(), _Groups()
    for table in filenames.tables:
        file_index.add(_key(table.encoded), table.encoded, (table.module_index,))
    for block in profile_names.blocks:
        for index, name in enumerate(block.names):
            name_index.add(_key(name), name, (block.index, index))
    links = []
    for index, function in enumerate(filenames.envelopes.functions):
        name_group = name_index.find(function.name_ref)
        if name_group is None:
            raise CoverageReferenceError("raw reference name lookup missing")
        filename_group = file_index.find(function.filenames_ref)
        if filename_group is None:
            raise CoverageReferenceError("raw reference filename lookup missing")
        links.append(FunctionLink(index, name_group, filename_group))
    return CoverageReferences(filenames, profile_names, file_index.freeze(), name_index.freeze(), tuple(links))
