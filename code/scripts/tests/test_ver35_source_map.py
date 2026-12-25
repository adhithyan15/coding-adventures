"""Pure fabricated packets prove correspondence only, never compiler origin."""

from __future__ import annotations

import copy
import hashlib
import json
import sys
import unittest
from dataclasses import FrozenInstanceError
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_source_map as source_map

CONTEXTS = {
    "fixed-fixture": ("ver35_source_fixture", ("/input/source-fixture.rs", "/input/source_module.rs")),
    "core-alloc-v1": ("wasm_leb128", ("/input/codec/src/capabilities.rs", "/input/codec/src/lib.rs")),
}
UNSET = object()


def encode(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True) + "\n").encode()


def fixture(profile="fixed-fixture", values=None):
    crate, paths = CONTEXTS[profile]
    sources = dict(zip(paths, values or (b"\xef\xbb\xbfpub fn fixture() {}\r\n", b"// caf\xc3\xa9\r\n"), strict=True))
    rows = []
    for index, (path, raw) in zip((0, 2), sources.items(), strict=True):
        normalized = (raw[3:] if raw.startswith(b"\xef\xbb\xbf") else raw).replace(b"\r\n", b"\n")
        rows.append({"index": index, "kind": "local-text", "path": path,
                     "raw_length": len(raw), "raw_sha256": hashlib.sha256(raw).hexdigest(),
                     "normalized_length": len(normalized), "normalized_sha256": hashlib.sha256(normalized).hexdigest()})
    value = {"schema": "ver35-local-source-map-v1", "scope": "local-text-source-map-snapshot",
             "snapshot": "after-analysis", "compiler_commit": "0ef1bc386059596dada8fb65b50425aab2ea637a",
             "target": "x86_64-unknown-linux-gnu", "edition": "2021", "optimization": "opt-level-0", "panic": "abort",
             "profile": profile, "crate_name": crate, "hash_algorithm": "sha256", "normalization": "utf8-bom-crlf-v1",
             "capability_verdict": "not-evaluated", "eligibility": "not-evaluated", "semantic_completeness": "not-established",
             "files": rows, "unprojected_imported_indices": [1], "unprojected_virtual_indices": [3]}
    return sources, value


class SourceMapTests(unittest.TestCase):
    def setUp(self):
        self.sources, self.value = fixture()

    def check(self, value=UNSET, sources=UNSET, profile="fixed-fixture"):
        return source_map.decode_source_map(encode(self.value if value is UNSET else value), profile=profile,
                                            sources=self.sources if sources is UNSET else sources)

    def test_both_closed_contexts_match_original_bytes_and_keep_data_immutable(self):
        for profile in CONTEXTS:
            sources, value = fixture(profile)
            before = copy.deepcopy((sources, value))
            result = self.check(value, sources, profile)
            self.assertEqual((sources, value), before)
            self.assertEqual(result.canonical, encode(value))
            self.assertEqual(tuple(row.path for row in result.files), tuple(sources))
            self.assertEqual(result.unprojected_imported_indices, (1,))
            self.assertEqual(result.unprojected_virtual_indices, (3,))
            summary = result.describe()
            self.assertEqual(summary["local_source_correspondence"], "matched-data-only")
            self.assertEqual(summary["capability_verdict"], "not-evaluated")
            self.assertEqual(summary["producer_origin"], "not-authenticated")
            self.assertEqual(summary["source_loader_coverage"], "not-established")
            self.assertEqual(summary["compiled_imports"], "not-projected")
            self.assertNotIn("pub fn", json.dumps(summary))
            with self.assertRaises(FrozenInstanceError):
                result.profile = "changed"
            with self.assertRaises(FrozenInstanceError):
                result.files[0].index = 4

    def test_normalization_removes_only_one_initial_bom_and_crlf(self):
        for raw, expected in [(b"", b""), (b"a\rb\r\nc", b"a\rb\nc"),
                              (b"\xef\xbb\xbf\xef\xbb\xbf\r\n", b"\xef\xbb\xbf\n"),
                              ("a\ufeff\r\n\u03bb".encode(), "a\ufeff\n\u03bb".encode())]:
            sources, value = fixture(values=(raw, b""))
            result = self.check(value, sources)
            self.assertEqual(result.files[0].raw_length, len(raw))
            self.assertEqual(result.files[0].normalized_length, len(expected))
            self.assertEqual(result.files[0].normalized_sha256, hashlib.sha256(expected).hexdigest())
        sources = dict(self.sources)
        sources[next(iter(sources))] = b"\xff"
        with self.assertRaises(source_map.SourceMapError):
            self.check(sources=sources)

    def test_every_fixed_context_field_rejects_unknown_missing_and_extra_values(self):
        for key in self.value.keys() - {"files", "unprojected_imported_indices", "unprojected_virtual_indices"}:
            for replacement in (None, True, 0, [], {}, "unsupported"):
                value = copy.deepcopy(self.value)
                value[key] = replacement
                with self.subTest(key=key, replacement=replacement), self.assertRaises(source_map.SourceMapError):
                    self.check(value)
        for key in self.value:
            value = copy.deepcopy(self.value)
            del value[key]
            with self.assertRaises(source_map.SourceMapError):
                self.check(value)
        with self.assertRaises(source_map.SourceMapError):
            self.check(self.value | {"approved": True})
        for profile in (None, 1, [], "unsupported", "core-alloc-v1"):
            with self.assertRaises(source_map.SourceMapError):
                self.check(profile=profile)

    def test_exact_source_mapping_paths_types_and_real_source_byte_limits(self):
        path = next(iter(self.sources))
        for sources in (None, [], {}, self.sources | {"/extra": b""},
                        {name: raw for name, raw in self.sources.items() if name != path},
                        self.sources | {path: "text"}, self.sources | {path: bytearray(b"text")},
                        {**{name: raw for name, raw in self.sources.items() if name != path}, 0: b"text"}):
            with self.subTest(sources=type(sources)), self.assertRaises(source_map.SourceMapError):
                self.check(sources=sources)
        class Bytes(bytes):
            pass
        class Mapping(dict):
            pass
        for sources in (Mapping(self.sources), self.sources | {path: Bytes(b"text")}):
            with self.assertRaises(source_map.SourceMapError):
                self.check(sources=sources)
        self.assertEqual(source_map.MAX_SOURCE, 8*1024*1024)
        raw = b"x"*(8*1024*1024)
        digest = hashlib.sha256(raw).hexdigest()
        for profile in CONTEXTS:
            sources, value = fixture(profile, values=(raw, raw))
            result = self.check(value, sources, profile)
            self.assertEqual(len(result.files), 2)
            self.assertEqual(tuple(row.raw_length for row in result.files), (8*1024*1024,)*2)
            self.assertEqual(tuple(row.normalized_length for row in result.files), (8*1024*1024,)*2)
            self.assertEqual(tuple(row.raw_sha256 for row in result.files), (digest, digest))
            self.assertEqual(tuple(row.normalized_sha256 for row in result.files), (digest, digest))
            self.assertEqual(result.canonical, encode(value))
            self.assertEqual(result.describe()["eligibility"], "not-evaluated")
            for path in sources:
                oversized = sources | {path: raw+b"x"}
                # Distinct fixed errors expose source-budget-before-JSON
                # refusal, without claiming instrumented hash call counts.
                for packet in (encode(value), b"{"):
                    with self.assertRaisesRegex(source_map.SourceMapError, "^expected source bytes exceed profile bounds$"):
                        source_map.decode_source_map(packet, profile=profile, sources=oversized)

    def test_file_identity_kind_path_length_hash_and_order_mutations_refuse(self):
        mutations = {"index": (None, True, -1, 4096), "kind": ("imported", None),
                     "path": ("/other", "/input/../source-fixture.rs", None),
                     "raw_length": (True, -1, 999, 8 * 1024 * 1024 + 1),
                     "normalized_length": (None, True, -1, 999),
                     "raw_sha256": (None, "a" * 64, "A" * 64, "a" * 63),
                     "normalized_sha256": (0, "b" * 64, "F" * 64)}
        for key, replacements in mutations.items():
            for replacement in replacements:
                value = copy.deepcopy(self.value)
                value["files"][0][key] = replacement
                with self.subTest(key=key, replacement=replacement), self.assertRaises(source_map.SourceMapError):
                    self.check(value)
        for rows in (None, {}, [], self.value["files"][:1], self.value["files"][::-1], [None, None],
                     [self.value["files"][0] | {"source": "hidden"}, self.value["files"][1]]):
            with self.assertRaises(source_map.SourceMapError):
                self.check(self.value | {"files": rows})
        sources = dict(self.sources)
        sources[next(iter(sources))] += b"drift"
        with self.assertRaises(source_map.SourceMapError):
            self.check(sources=sources)

    def test_slot_partition_requires_complete_unique_bounded_index_sets(self):
        for field in ("unprojected_imported_indices", "unprojected_virtual_indices"):
            for indices in (None, {}, [True], [-1], [4096], [0], [1, 1], [3, 1], [99], [0] * 4097):
                with self.subTest(field=field, indices=str(indices)[:30]), self.assertRaises(source_map.SourceMapError):
                    self.check(self.value | {field: indices})
        value = copy.deepcopy(self.value)
        value["files"][1]["index"] = 0
        with self.assertRaises(source_map.SourceMapError):
            self.check(value)
        value = copy.deepcopy(self.value)
        value["files"][1]["index"] = 1
        value["unprojected_imported_indices"] = []
        value["unprojected_virtual_indices"] = []
        summary = self.check(value).describe()
        self.assertEqual(summary["unprojected_imported_count"], 0)
        self.assertEqual(summary["eligibility"], "not-evaluated")
        self.assertEqual(summary["dependency_closure"], "not-established")
        value["unprojected_imported_indices"] = list(range(2, 4096))
        self.assertEqual(self.check(value).describe()["unprojected_imported_count"], 4094)
        value["unprojected_imported_indices"] = list(range(4096))
        with self.assertRaises(source_map.SourceMapError):
            self.check(value)

    def test_malformed_noncanonical_or_oversized_packets_are_fixed_refusals(self):
        encoded = encode(self.value)
        for payload in (None, "text", bytearray(encoded), b"", b"\xff", b"{}", encoded[:-1], encoded + b"\n",
                        encoded.replace(b'"ver35', b'"\\u0076er35', 1), encoded.replace(b":", b": ", 1),
                        encoded.replace(b'"index":0', b'"index":0.0', 1),
                        encoded.replace(b'"index":0', b'"index":NaN', 1),
                        encoded.replace(b'"index":0', b'"index":' + b"9" * 4301, 1),
                        b'{"a":1,"a":2}', b"[" * 5 + b"0" + b"]" * 5,
                        encode([0] * 17000), b" " * (64 * 1024 + 1)):
            with self.subTest(payload=type(payload)), self.assertRaises(source_map.SourceMapError) as error:
                source_map.decode_source_map(payload, profile="fixed-fixture", sources=self.sources)
            self.assertNotIn("/input", str(error.exception))


    def test_closed_data_api_has_no_provider_hooks_or_object_callbacks(self):
        class Trap:
            def __len__(self):
                raise AssertionError("caller length callback")

            def __bytes__(self):
                raise AssertionError("caller bytes callback")

            def __iter__(self):
                raise AssertionError("caller iteration callback")

        packet = encode(self.value)
        with self.assertRaisesRegex(source_map.SourceMapError, "^source map JSON is unsupported$"):
            source_map.decode_source_map(Trap(), profile="fixed-fixture", sources=self.sources)
        with self.assertRaisesRegex(source_map.SourceMapError, "^expected source mapping is unsupported$"):
            source_map.decode_source_map(packet, profile="fixed-fixture", sources=Trap())
        path = next(iter(self.sources))
        with self.assertRaisesRegex(source_map.SourceMapError, "^expected source bytes exceed profile bounds$"):
            source_map.decode_source_map(packet, profile="fixed-fixture", sources=self.sources | {path: Trap()})
        for key in ("provider", "backend", "parser", "source", "environment", "max_source", "max_bytes"):
            with self.assertRaises(TypeError):
                source_map.decode_source_map(packet, profile="fixed-fixture", sources=self.sources, **{key: object()})


if __name__ == "__main__":
    unittest.main()
