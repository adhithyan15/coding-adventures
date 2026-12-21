"""Literal role bytes are DATA; hashes cannot certify a compiler or consumer."""

from __future__ import annotations

import copy
import dataclasses
import hashlib
import json
import sys
import unittest
from pathlib import Path

# Explicit test/application composition; the receiver never discovers a path.
ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "packages/python/content_addressable_storage/src")]
import ver35_context_roles as context
from coding_adventures_content_addressable_storage.core import (
    Digest,
    HashAlgorithm,
    VerifiedCAS,
)
from coding_adventures_content_addressable_storage.memory import MemoryBackend

ROLES = ("source-archive", "source-members", "capability-declaration", "generated-interfaces",
         "sdk-archive", "sdk-distribution", "sdk-launcher", "production-context", "production-product",
         "instrumented-context", "instrumented-product", "profile", "analysis", "policy", "observation", "proof")


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode("ascii") + b"\n"


def digest(raw):
    return Digest("sha256", hashlib.sha256(raw).digest())


def fixture(payloads=None):
    payloads = tuple((role + ": inert bytes").encode("ascii") for role in ROLES) if payloads is None else payloads
    value = {"schema": "ver35-context-roles-v1", "profile": "bounded-inert-context-data-v1",
             "scope": "byte-role-correspondence-only", "origin": "not-authenticated",
             "capability_verdict": "not-evaluated", "eligibility": "not-evaluated",
             "members": [{"role": role, "length": len(raw), "algorithm": "sha256", "digest": digest(raw).hex}
                         for role, raw in zip(ROLES, payloads, strict=True)],
             "total_length": sum(map(len, payloads))}
    return value, payloads


class RecordingHash:
    def __init__(self, result=None, error=None):
        self.calls = []
        self.result, self.error = result, error

    def __call__(self, raw):
        self.calls.append(raw)
        if self.error is not None:
            raise self.error
        return hashlib.sha256(raw).digest() if self.result is None else self.result


class ContextRolesTests(unittest.TestCase):
    def setUp(self):
        self.value, self.payloads = fixture()
        self.hasher = RecordingHash()
        self.algorithm = HashAlgorithm("sha256", 32, self.hasher)

    def check(self, value=None, payloads=None, raw=None, **options):
        raw = encode(self.value if value is None else value) if raw is None else raw
        options = {"expected_manifest": digest(raw), "algorithm": self.algorithm} | options
        return context.admit_context_roles(raw, self.payloads if payloads is None else payloads, **options)

    def refuse(self, value=None, payloads=None, raw=None, *, no_hash=False, **options):
        self.hasher.calls.clear()
        with self.assertRaises(context.ContextRoleError) as caught:
            self.check(value, payloads, raw, **options)
        error = caught.exception
        self.assertEqual(str(error), "context role DATA refused")
        self.assertIsNone(error.__cause__)
        self.assertIsNone(error.__context__)
        if no_hash:
            self.assertEqual(self.hasher.calls, [])

    def test_literal_bytes_fixed_roles_and_explicit_cas_read_composition(self):
        # An application explicitly picks a memory backend and verified reads.
        store = VerifiedCAS(MemoryBackend(), self.algorithm)
        addresses = tuple(store.put(raw) for raw in self.payloads)
        raw = encode(self.value)
        stored_manifest = store.put(raw)
        read_payloads = tuple(store.get(address) for address in addresses)
        self.hasher.calls.clear()
        result = context.admit_context_roles(store.get(stored_manifest), read_payloads,
                                             expected_manifest=stored_manifest, algorithm=self.algorithm)
        self.assertEqual(result.manifest, raw)
        self.assertEqual(result.address, digest(raw))
        self.assertEqual(tuple(row.role for row in result.members), ROLES)
        self.assertEqual(tuple(row.payload for row in result.members), self.payloads)
        self.assertEqual(tuple(row.address for row in result.members), addresses)
        self.assertEqual(self.hasher.calls, [raw, raw, *self.payloads])
        description = result.describe()
        for key, expected in (("schema", "ver35-context-roles-v1"), ("profile", "bounded-inert-context-data-v1"),
                              ("scope", "byte-role-correspondence-only"), ("status", "data-only"),
                              ("origin", "not-authenticated"), ("capability_verdict", "not-evaluated"),
                              ("eligibility", "not-evaluated")):
            self.assertEqual(description[key], expected)
        for key in ("archive_member_binding", "managed_installation", "source_closure", "invocation_correspondence",
                    "complete_effects", "consumer_enforcement", "first_instruction_observation"):
            self.assertEqual(description[key], "not-established")
        self.assertEqual(description["members"], self.value["members"])
        self.assertEqual(description["total_length"], self.value["total_length"])
        self.assertEqual(description["manifest"], {"algorithm": "sha256", "digest": digest(raw).hex, "length": len(raw)})

    def test_output_frozen_and_descriptions_are_fresh_not_authority(self):
        original = copy.deepcopy(self.value)
        result = self.check()
        self.value["members"][0]["digest"] = "0" * 64
        view = result.describe()
        view["members"].clear()
        view["origin"] = "invented success"
        view["manifest"]["digest"] = "0" * 64
        self.assertEqual(result.describe()["members"], original["members"])
        self.assertEqual(result.describe()["origin"], "not-authenticated")
        for target, field, replacement in ((result, "manifest", b"changed"), (result.members[0], "payload", b"changed")):
            with self.assertRaises(dataclasses.FrozenInstanceError):
                setattr(target, field, replacement)
        self.assertEqual(result.manifest, encode(original))

    def test_all_role_bytes_may_be_equal_binary_without_collapsing_roles(self):
        payloads = (bytes(range(256)),) * 16
        value, payloads = fixture(payloads)
        result = self.check(value, payloads)
        self.assertEqual(len(result.members), 16)
        self.assertEqual(tuple(row.role for row in result.members), ROLES)
        self.assertEqual(len({row.address for row in result.members}), 1)

    def test_native_payload_and_manifest_types_and_exact_cardinality_before_hash(self):
        class Spoof:
            @property
            def __class__(self):
                raise AssertionError("private_marker should never be consulted")
        class TupleSubclass(tuple):
            pass
        class BytesSubclass(bytes):
            pass
        for payloads in (None, [], list(self.payloads), {}, self.payloads[:15], self.payloads + (b"x",),
                         TupleSubclass(self.payloads), Spoof()):
            self.refuse(payloads=payloads if payloads is not None else False, no_hash=True)
        for bad in (b"", bytearray(b"x"), memoryview(b"x"), "x", True, Spoof(), BytesSubclass(b"x")):
            self.refuse(payloads=self.payloads[:-1] + (bad,), no_hash=True)
        for bad in (b"", bytearray(encode(self.value)), memoryview(encode(self.value)), "x", True, Spoof(), BytesSubclass(b"x")):
            with self.assertRaises(context.ContextRoleError):
                context.admit_context_roles(bad, self.payloads, expected_manifest=digest(b"x"), algorithm=self.algorithm)
        self.assertEqual(self.hasher.calls, [])

    def test_closed_root_member_fields_fixed_texts_roles_and_order(self):
        for target in ("root", "last"):
            for change in ("missing", "extra", "type"):
                value = copy.deepcopy(self.value)
                row = value if target == "root" else value["members"][-1]
                if change == "missing":
                    row.pop(next(iter(row)))
                elif change == "extra":
                    row["private_marker"] = True
                elif target == "root":
                    value = []
                else:
                    value["members"][-1] = []
                self.refuse(value, no_hash=True)
        for key in self.value.keys() - {"members", "total_length"}:
            for bad in (True, "private_marker", 1, []):
                value = copy.deepcopy(self.value); value[key] = bad
                self.refuse(value, no_hash=True)
        for bad in (None, {}, [], self.value["members"][:-1], self.value["members"] * 2,
                    list(reversed(self.value["members"])), [self.value["members"][0]] * 16):
            value = copy.deepcopy(self.value); value["members"] = bad
            self.refuse(value, no_hash=True)
        for field in ("role", "algorithm", "digest"):
            for bad in (None, True, [], "private_marker", "F" * 64, "0" * 63, "0" * 65):
                value = copy.deepcopy(self.value); value["members"][-1][field] = bad
                self.refuse(value, no_hash=True)

    def test_sizes_exact_per_role_and_aggregate_maxima_and_one_over(self):
        one_max = (b"x" * 65536,) + (b"x",) * 15
        value, payloads = fixture(one_max)
        self.assertEqual(len(self.check(value, payloads).members[0].payload), 65536)
        at_total = (b"x" * 65536,) * 7 + (b"x" * 65528,) + (b"x",) * 8
        value, payloads = fixture(at_total)
        self.assertEqual(self.check(value, payloads).describe()["total_length"], 524288)
        too_total = at_total[:7] + (b"x" * 65529,) + at_total[8:]
        value, payloads = fixture(too_total)
        self.refuse(value, payloads, no_hash=True)
        value["total_length"] = 524288
        self.refuse(value, payloads, no_hash=True)
        too_role = (b"x" * 65537,) + (b"x",) * 15
        value, payloads = fixture(too_role)
        self.refuse(value, payloads, no_hash=True)
        value["members"][0]["length"] = 65536
        value["total_length"] -= 1
        self.refuse(value, payloads, no_hash=True)
        for field, maximum in (("length", 65536), ("total_length", 524288)):
            for bad in (0, -1, True, "1", maximum + 1):
                value = copy.deepcopy(self.value)
                (value if field == "total_length" else value["members"][-1])[field] = bad
                self.refuse(value, no_hash=True)

    def test_all_sizes_admitted_before_hash_even_when_last_actual_or_declared_differs(self):
        value = copy.deepcopy(self.value); value["members"][-1]["length"] += 1
        self.refuse(value, no_hash=True)
        value = copy.deepcopy(self.value); value["total_length"] += 1
        self.refuse(value, no_hash=True)
        self.refuse(payloads=self.payloads[:-1] + (self.payloads[-1] + b"x",), no_hash=True)

    def test_full_hash_mismatch_and_swapped_production_instrumented_roles_refuse(self):
        changed = self.payloads[:8] + (b"P" * len(self.payloads[8]),) + self.payloads[9:]
        self.refuse(payloads=changed)
        self.assertEqual(len(self.hasher.calls), 10)
        value = copy.deepcopy(self.value); value["members"][-1]["digest"] = "0" * 64
        self.refuse(value)
        self.assertEqual(len(self.hasher.calls), 17)
        swapped = list(self.payloads); swapped[8], swapped[10] = swapped[10], swapped[8]
        self.refuse(payloads=tuple(swapped), no_hash=True)
        same_size = list(self.payloads); same_size[8], same_size[10] = b"prod", b"inst"
        value, payloads = fixture(tuple(same_size))
        changed = list(payloads); changed[8], changed[10] = changed[10], changed[8]
        self.refuse(value, tuple(changed))
        self.assertEqual(len(self.hasher.calls), 10)
        self.refuse(expected_manifest=digest(b"stale independent expected bytes"))
        self.assertEqual(len(self.hasher.calls), 1)

    def test_repinning_changed_data_still_does_not_authenticate_or_certify_it(self):
        value, payloads = fixture(tuple(b"completely different" for _ in ROLES))
        result = self.check(value, payloads)
        self.assertEqual(result.describe()["origin"], "not-authenticated")
        self.assertEqual(result.describe()["eligibility"], "not-evaluated")

    def test_expected_identity_and_hash_provider_are_explicit_fixed_cas_roles(self):
        raw = encode(self.value)
        for expected in (None, raw, digest(raw).hex, Digest("other", b"x" * 32), Digest("sha256", b"x" * 31)):
            self.refuse(expected_manifest=expected, no_hash=True)
        for algorithm in (None, hashlib.sha256, HashAlgorithm("other", 32, self.hasher), HashAlgorithm("sha256", 31, self.hasher)):
            self.refuse(algorithm=algorithm, no_hash=True)
        with self.assertRaises(TypeError):
            context.admit_context_roles(raw, self.payloads)
        with self.assertRaises(TypeError):
            self.check(backend=MemoryBackend())

    def test_provider_failure_or_invalid_result_has_fixed_error_without_caught_causes(self):
        for provider in (RecordingHash(error=RuntimeError("private_marker /wallet")),
                         RecordingHash(result=b"x"), RecordingHash(result=bytearray(b"x" * 32))):
            self.refuse(algorithm=HashAlgorithm("sha256", 32, provider))
            self.assertEqual(provider.calls, [encode(self.value)])
        class Cancelled(BaseException):
            pass
        with self.assertRaises(Cancelled):
            self.check(algorithm=HashAlgorithm("sha256", 32, RecordingHash(error=Cancelled())))

    def test_strict_json_canonical_form_and_real_structure_byte_limits(self):
        raw = encode(self.value)
        invalid = (b"\xef\xbb\xbf" + raw, b"\xff", raw + b" ", raw[:-1],
                   raw.replace(b'"schema":', b'"schema":"x","schema":', 1),
                   raw.replace(b'"schema":', b'"\\u0073chema":"x","schema":', 1),
                   raw.replace(b'"schema":', b'"\\u0073chema":', 1),
                   raw.replace(b'"length":', b'"length":1,"length":', 1),
                   raw.replace(b'"length":', b'"length":1.0,"unused":', 1),
                   b'{"x":NaN}', b'{"x":1e2}', b'[[[[[0]]]]]', b'[' + b'0,' * 513 + b'0]',
                   b'{"x":"\\ud800"}', b'{"x":' + b'9' * 4301 + b'}',
                   raw + b" " * (16384 - len(raw)), raw + b" " * (16385 - len(raw)))
        for payload in invalid:
            with self.subTest(length=len(payload)):
                self.refuse(raw=payload, no_hash=True)


if __name__ == "__main__":
    unittest.main()
