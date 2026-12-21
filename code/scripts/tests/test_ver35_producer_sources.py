"""Invented pinned source bytes remain data, never a trusted executable."""

from __future__ import annotations

import copy
import dataclasses
import hashlib
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_producer_sources as bundle


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode("ascii")+b"\n"


def fixture(sources=None):
    sources = {"main.rs": b"mod statements; fn main() {}\n", "statements.rs": b"pub fn statement_kind() {}\n"} if sources is None else sources
    # Independent literal contract, not the receiver's own header/role table.
    manifest = {"schema": "ver35-producer-source-bundle-v1", "profile": "typed-statements-v1", "scope": "closed-producer-source-data",
                "compiler_commit": "0ef1bc386059596dada8fb65b50425aab2ea637a", "edition": "2021", "entry": "main.rs",
                "producer_origin": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated",
                "members": [{"name": name, "length": len(sources[name]), "sha256": hashlib.sha256(sources[name]).hexdigest()}
                            for name in ("main.rs", "statements.rs")], "total_length": sum(len(raw) for raw in sources.values())}
    return manifest, sources


class ProducerSourcesTests(unittest.TestCase):
    def setUp(self):
        self.manifest, self.sources = fixture()

    def check(self, manifest=None, sources=None):
        raw = encode(self.manifest if manifest is None else manifest)
        return bundle.decode_source_bundle(raw, self.sources if sources is None else sources, expected_sha256=hashlib.sha256(raw).hexdigest())

    def refuse(self, manifest=None, sources=None, message=None):
        with self.assertRaisesRegex(bundle.SourceBundleError, ".*" if message is None else message) as error:
            self.check(manifest, sources)
        self.assertNotIn("private_marker", str(error.exception))

    def test_complete_pinned_data_retains_exact_immutable_bytes_without_authority(self):
        before = copy.deepcopy((self.manifest, self.sources))
        result = self.check()
        self.assertEqual(before, (self.manifest, self.sources))
        self.assertEqual(result.canonical, encode(self.manifest))
        self.assertEqual(tuple(row.name for row in result.members), ("main.rs", "statements.rs"))
        for row in result.members:
            self.assertEqual(row.payload, self.sources[row.name])
            self.assertEqual(row.sha256, hashlib.sha256(row.payload).hexdigest())
        description = result.describe()
        self.assertEqual(description["members"], self.manifest["members"])
        self.assertEqual(description["external_pin"], "matched-data-only")
        self.assertEqual(description["producer_origin"], "not-authenticated")
        self.assertEqual(description["build_receipt"], "not-authenticated")
        for key in ("capability_verdict", "eligibility"):
            self.assertEqual(description[key], "not-evaluated")
        for key in ("source_semantics", "source_correspondence", "physical_layout", "compiler_read_completeness", "effect_closure"):
            self.assertEqual(description[key], "not-established")
        self.sources["main.rs"] = b"inert replacement"
        self.manifest["members"][0]["sha256"] = "0"*64
        description["members"].clear()
        self.assertEqual(result.members[0].payload, before[1]["main.rs"])
        self.assertEqual(len(result.describe()["members"]), 2)
        for target, field in ((result, "canonical"), (result.members[0], "payload")):
            with self.assertRaises(dataclasses.FrozenInstanceError):
                setattr(target, field, b"other")

    def test_external_pin_is_required_separate_and_exact_lowercase_sha256(self):
        raw = encode(self.manifest)
        for wrong in (None, True, [], "private_marker", "0"*63, "F"*64, "0"*65, "0"*64):
            with self.subTest(wrong=wrong), self.assertRaises(bundle.SourceBundleError):
                bundle.decode_source_bundle(raw, self.sources, expected_sha256=wrong)
        with self.assertRaises(TypeError):
            bundle.decode_source_bundle(raw, self.sources)
        for key in ("profile", "source_path", "backend", "report_override"):
            with self.assertRaises(TypeError):
                bundle.decode_source_bundle(raw, self.sources, expected_sha256=hashlib.sha256(raw).hexdigest(), **{key: "other"})

    def test_exact_root_member_fields_and_fixed_context_reject_invented_grants(self):
        for target in ("root", "member"):
            for mode in ("type", "missing", "extra"):
                value = copy.deepcopy(self.manifest)
                row = value if target == "root" else value["members"][0]
                if mode == "missing":
                    row.pop(next(iter(row)))
                elif mode == "extra":
                    row["private_marker"] = True
                elif target == "root":
                    value = []
                else:
                    value["members"][0] = []
                with self.subTest(target=target, mode=mode):
                    self.refuse(value)
        for key in self.manifest.keys()-{"members", "total_length"}:
            for replacement in ("private_marker", True):
                value = copy.deepcopy(self.manifest)
                value[key] = replacement
                self.refuse(value, message="fixed context")

    def test_member_coverage_role_order_duplicate_alias_and_path_spellings_refuse(self):
        for rows in ({}, [], self.manifest["members"][:1], self.manifest["members"]*2,
                     list(reversed(self.manifest["members"])), [self.manifest["members"][0]]*2):
            value = copy.deepcopy(self.manifest)
            value["members"] = rows
            self.refuse(value)
        for name in (None, [], "../main.rs", "/main.rs", "./main.rs", "MAIN.rs", "statements.rs", "private_marker"):
            value = copy.deepcopy(self.manifest)
            value["members"][0]["name"] = name
            self.refuse(value, message="role order")
        for sources in ({}, {"main.rs": self.sources["main.rs"]}, self.sources | {"../private_marker": b"x"},
                        {"./main.rs": self.sources["main.rs"], "statements.rs": self.sources["statements.rs"]}):
            self.refuse(sources=sources, message="member roles")
        sources = {"main.rs": b"same inert bytes", "statements.rs": b"same inert bytes"}
        manifest, sources = fixture(sources)
        self.refuse(manifest, sources, "collides")

    def test_per_role_and_aggregate_limits_admit_exact_maxima_and_refuse_beyond(self):
        sources = {"main.rs": b"m"*65536, "statements.rs": b"s"*16384}
        manifest, sources = fixture(sources)
        self.assertEqual(self.check(manifest, sources).describe()["total_length"], 81920)
        for name in ("main.rs", "statements.rs"):
            changed = sources | {name: sources[name]+b"x"}
            value, changed = fixture(changed)
            self.refuse(value, changed)
            # Keep the claimed length within policy so actual bytes also have
            # to enforce the role cap, independently of the manifest integer.
            value["members"][0 if name == "main.rs" else 1]["length"] -= 1
            value["total_length"] = 81920
            self.refuse(value, changed, "bytes exceed")
        for key, maximum in (("total_length", 81920), ("length", 65536)):
            for wrong in (0, -1, True, "1", maximum+1):
                value = copy.deepcopy(self.manifest)
                (value if key == "total_length" else value["members"][0])[key] = wrong
                self.refuse(value, message="length exceeds")

    def test_member_hash_length_total_and_stale_bytes_are_independently_bound(self):
        for index in (0, 1):
            for key, wrong in (("length", 1), ("sha256", "0"*64), ("sha256", "private_marker"), ("sha256", "F"*64)):
                value = copy.deepcopy(self.manifest)
                value["members"][index][key] = wrong
                self.refuse(value)
            sources = dict(self.sources)
            sources[("main.rs", "statements.rs")[index]] += b"changed"
            self.refuse(sources=sources, message="member identity")
        value = copy.deepcopy(self.manifest)
        value["total_length"] += 1
        self.refuse(value, message="aggregate length")

    def test_nonbyte_empty_binary_nul_utf8_and_mutable_payloads_refuse_before_interpretation(self):
        class Payload(bytes):
            def __len__(self):
                raise AssertionError("do not invoke subclass")

        for wrong in (None, [], b"", bytearray(b"source"), memoryview(b"source"), Payload(b"source"), b"private_marker\x00", b"\xffprivate_marker"):
            sources = self.sources | {"main.rs": wrong}
            self.refuse(sources=sources)
        sources = {"main.rs": "// λ\nfn main(){}\n".encode(), "statements.rs": b"// different source\n"}
        manifest, sources = fixture(sources)
        self.assertEqual(self.check(manifest, sources).members[0].payload, sources["main.rs"])

    def test_provider_subclasses_and_custom_keys_acquire_no_callbacks(self):
        class Provider:
            def __iter__(self):
                raise AssertionError("no source discovery")

        class Dictionary(dict):
            def __iter__(self):
                raise AssertionError("no source discovery")

        for sources in (Provider(), Dictionary(self.sources), list(self.sources.items())):
            self.refuse(sources=sources, message="member roles")

        class Key:
            armed = False

            def __hash__(self):
                if self.armed:
                    raise AssertionError("no key hash callback")
                return 1

            def __eq__(self, _other):
                raise AssertionError("no key comparison callback")

        key = Key()
        sources = {key: b"source", "statements.rs": self.sources["statements.rs"]}
        key.armed = True
        self.refuse(sources=sources, message="member roles")

    def test_canonical_duplicate_node_depth_and_wire_budgets_stay_independent_of_pin(self):
        raw = encode(self.manifest)
        for payload in (raw[:-1], raw+b" ", json.dumps(self.manifest, indent=2).encode()+b"\n", b'{}\n',
                        b'{"private_marker":1,"private_marker":2}\n', b'x'*4097, b'['*5+b'0'+b']'*5,
                        b'['+b'0,'*128+b'0]'):
            # A matching caller-chosen digest cannot bypass canonical/schema
            # or parser limits, nor does it authenticate these invented bytes.
            with self.assertRaises(bundle.SourceBundleError):
                bundle.decode_source_bundle(payload, self.sources, expected_sha256=hashlib.sha256(payload).hexdigest())
        for payload in (None, {}, bytearray(raw)):
            with self.assertRaises(bundle.SourceBundleError):
                bundle.decode_source_bundle(payload, self.sources, expected_sha256="0"*64)

    def test_closed_entry_refuses_host_and_authority_overrides(self):
        # Direct calls exercise the public boundary without replacing imported
        # functions, interpreter modules or process-wide services. This tests
        # argument refusal, not denial of ambient services at runtime.
        raw = encode(self.manifest)
        pin = hashlib.sha256(raw).hexdigest()
        for key in ("backend", "filesystem", "opener", "source_root", "compiler", "max_total",
                    "profile", "origin", "eligibility", "capability_verdict"):
            with self.subTest(key=key), self.assertRaises(TypeError):
                bundle.decode_source_bundle(raw, self.sources, expected_sha256=pin, **{key: object()})
        result = bundle.decode_source_bundle(raw, self.sources, expected_sha256=pin)
        described = result.describe()
        described["members"].clear()
        described["eligibility"] = "invented"
        self.assertEqual(len(result.describe()["members"]), 2)
        self.assertEqual(result.describe()["eligibility"], "not-evaluated")
        self.assertEqual(result.describe()["external_pin"], "matched-data-only")


if __name__ == "__main__":
    unittest.main()
