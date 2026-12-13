"""Local metadata-only fixtures: no server/producer authenticity is inferred."""

import copy
import hashlib
import random
import tracemalloc
import unittest
from unittest.mock import patch

from test_release_descriptor import compact, fixture

from scalar_affine_vm_experiment.release_descriptor import build_release_descriptor
from scalar_affine_vm_experiment.release_state import classify_local_release_state


def state_fixture():
    files, options = fixture()
    descriptor = build_release_descriptor(files, **options)
    # Independent metadata construction, not a claimed real API transcript.
    assets = [
        {"name": name, "state": "uploaded", "size": len(raw), "digest": "sha256:" + hashlib.sha256(raw).hexdigest()}
        for name, raw in sorted({**files, "release-descriptor.json": descriptor}.items())
    ]
    state = {
        "format": "NN59-release-state-v1",
        "repository": "adhithyan15/coding-adventures",
        "tag_target": "a" * 40,
        "release": {
            "tag_name": "nn59-affine-v1-" + "a" * 40 + "-fixture",
            "target_commitish": "a" * 40,
            "immutable": True,
            "draft": False,
            "prerelease": False,
            "assets": assets,
        },
    }
    return descriptor, files, state


class ReleaseStateTests(unittest.TestCase):
    def test_independent_create_noop_truth_table_and_no_mutation(self):
        descriptor, files, state = state_fixture()
        before = copy.deepcopy((descriptor, files, state))
        self.assertEqual(classify_local_release_state(descriptor, files, compact(state)), "noop")
        self.assertEqual((descriptor, files, state), before)
        # Only absent+absent is create. A present matching release is noop.
        for release_present in (False, True):
            for target in (None, "a" * 40, "b" * 40):
                case = copy.deepcopy(state)
                case["release"] = case["release"] if release_present else None
                case["tag_target"] = target
                expected = "create" if not release_present and target is None else "noop" if release_present and target == "a" * 40 else None
                if expected:
                    self.assertEqual(classify_local_release_state(descriptor, files, compact(case)), expected)
                else:
                    with self.assertRaises(ValueError):
                        classify_local_release_state(descriptor, files, compact(case))

    def test_flags_identity_and_exact_shape_reject(self):
        descriptor, files, state = state_fixture()
        for key, expected in (("immutable", True), ("draft", False), ("prerelease", False)):
            for value in (None, 0, 1, "false", [], {}, not expected):
                case = copy.deepcopy(state)
                case["release"][key] = value
                with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                    classify_local_release_state(descriptor, files, compact(case))
            case = copy.deepcopy(state)
            del case["release"][key]
            with self.assertRaises(ValueError):
                classify_local_release_state(descriptor, files, compact(case))
        for key, value in (
            ("format", "other"),
            ("repository", "other/repository"),
            ("tag_target", "main"),
            ("tag_target", True),
            ("release", []),
            ("release", True),
        ):
            case = copy.deepcopy(state)
            case[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                classify_local_release_state(descriptor, files, compact(case))
        for key, value in (("tag_name", "wrong"), ("target_commitish", "main"), ("target_commitish", "b" * 40), ("assets", None), ("assets", [])):
            case = copy.deepcopy(state)
            case["release"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                classify_local_release_state(descriptor, files, compact(case))
        for where in ("root", "release", "asset"):
            case = copy.deepcopy(state)
            obj = case if where == "root" else case["release"] if where == "release" else case["release"]["assets"][0]
            obj["unknown"] = 1
            with self.assertRaises(ValueError):
                classify_local_release_state(descriptor, files, compact(case))

    def test_all_eleven_asset_positions_and_counts(self):
        descriptor, files, state = state_fixture()
        for index in range(11):
            for key, value in (
                ("name", "../escape"),
                ("state", "new"),
                ("size", True),
                ("size", 1.0),
                ("size", -1),
                ("digest", "sha256:" + "0" * 64),
                ("digest", None),
            ):
                case = copy.deepcopy(state)
                case["release"]["assets"][index][key] = value
                with self.subTest(index=index, key=key), self.assertRaises(ValueError):
                    classify_local_release_state(descriptor, files, compact(case))
            case = copy.deepcopy(state)
            case["release"]["assets"][index] = copy.deepcopy(case["release"]["assets"][(index + 1) % 11])
            with self.assertRaises(ValueError):
                classify_local_release_state(descriptor, files, compact(case))
        for assets in (state["release"]["assets"][:-1], state["release"]["assets"] + [state["release"]["assets"][0]], [None] * 11):
            case = copy.deepcopy(state)
            case["release"]["assets"] = assets
            with self.assertRaises(ValueError):
                classify_local_release_state(descriptor, files, compact(case))

    def test_order_property_utf8_fuzz_and_capsule_parser(self):
        descriptor, files, state = state_fixture()
        rng = random.Random(590061)
        for _ in range(128):
            case = copy.deepcopy(state)
            rng.shuffle(case["release"]["assets"])
            names = list(files)
            rng.shuffle(names)
            self.assertEqual(classify_local_release_state(descriptor, {n: files[n] for n in names}, compact(case)), "noop")
            raw = bytearray(compact(case))
            raw[rng.randrange(len(raw))] = 255
            with self.assertRaises(ValueError):
                classify_local_release_state(descriptor, files, bytes(raw))
        raw = compact(state)
        for bad in (
            raw + b" ",
            b"{}",
            b"[]",
            b"null",
            b"{",
            b'"unterminated',
            b"[" * 7 + b"]" * 7,
            b'{"a":NaN}',
            b'{"a":Infinity}',
            b'{"a":1e999}',
            b'{"a":' + b"9" * 100 + b"}",
            b'{"a":1,"a":2}',
            raw.replace(b'"draft":false', b'"draft":false,"draft":false'),
            b'{"a":"' + b"x" * 129 + b'"}',
            b'"\\ud800"',
        ):
            with self.subTest(raw=bad[:30]), self.assertRaises(ValueError):
                classify_local_release_state(descriptor, files, bad)
        # Ordered key schema is deliberate, independent of asset-array order.
        case = dict(reversed(list(state.items())))
        with self.assertRaises(ValueError):
            classify_local_release_state(descriptor, files, compact(case))

    def test_admission_bounds_precede_hash_or_copy(self):
        descriptor, files, state = state_fixture()
        raw = compact(state)
        for desc, metadata in (
            (None, raw),
            (bytearray(descriptor), raw),
            (b"x" * 8193, raw),
            (descriptor, None),
            (descriptor, bytearray(raw)),
            (descriptor, b"x" * 8193),
        ):
            with (
                patch("scalar_affine_vm_experiment.release_state.validate_release_descriptor", side_effect=AssertionError("validator reached")),
                self.assertRaises(ValueError),
            ):
                classify_local_release_state(desc, files, metadata)
        huge = {str(i): b"x" for i in range(50_000)}
        tracemalloc.start()
        try:
            with self.assertRaises(ValueError):
                classify_local_release_state(descriptor, huge, raw)
            _, peak = tracemalloc.get_traced_memory()
        finally:
            tracemalloc.stop()
        self.assertLess(peak, 262_144)
        for badfiles in (None, [], {}, {**files, "../other": b"x"}):
            with self.assertRaises(ValueError):
                classify_local_release_state(descriptor, badfiles, raw)
        with self.assertRaises(ValueError):
            classify_local_release_state(b"{}", files, raw)

    def test_one_byte_size_bool_is_not_integer(self):
        files, options = fixture()
        files["inference-input.json"] = b"0"
        descriptor = build_release_descriptor(files, **options)
        _, _, state = state_fixture()
        state["release"]["assets"] = [
            {"name": name, "state": "uploaded", "size": len(raw), "digest": "sha256:" + hashlib.sha256(raw).hexdigest()}
            for name, raw in sorted({**files, "release-descriptor.json": descriptor}.items())
        ]
        self.assertEqual(classify_local_release_state(descriptor, files, compact(state)), "noop")
        next(asset for asset in state["release"]["assets"] if asset["name"] == "inference-input.json")["size"] = True
        with self.assertRaises(ValueError):
            classify_local_release_state(descriptor, files, compact(state))
