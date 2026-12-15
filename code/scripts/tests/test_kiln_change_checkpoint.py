"""Check byte provenance and admission without a filesystem/SDK/store adapter."""

import hashlib
import importlib.util
import json
from pathlib import Path
import unittest
from unittest import mock


SOURCE = Path(__file__).resolve().parents[2] / "programs/go/kiln/ci/change_shards.py"
SPEC = importlib.util.spec_from_file_location("checkpoint_core", SOURCE)
m = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(m)
PACKAGE = "example/renderer"
RECIPE = {"inputs": ["*.svg"], "outputs": ["image.png"], "tools": ["render"],
          "build": [["render", "draw"]], "test": [["render", "check"]]}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def wire(value):
    # Independent expected-byte construction uses the public JSON contract,
    # not the implementation's options, count or framing helpers.
    return json.dumps(value, ensure_ascii=False, sort_keys=True,
                      separators=(",", ":"), allow_nan=False).encode("utf-8")


def change(key="image.svg", data=b"image", previous=()):
    return {"key": key, "previous": sorted(previous),
            "value": None if data is None else {"sha256": sha(data), "mode": 420}}


def history(*changes, note="Explain the change.", package=PACKAGE, pretty=False):
    block = {"schema": "kiln-change/1", "package": package,
             "note": note, "changes": list(changes)}
    data = (json.dumps(block, ensure_ascii=False, indent=2).encode("utf-8") if pretty
            else wire(block)) + b"\n"
    return {f"kiln-{sha(data)}.json": data}


def checkpoint(shards, package=PACKAGE, snapshot=1 << 20, descriptor=1 << 20):
    return m.checkpoint(shards, package, max_snapshot_bytes=snapshot,
                        max_descriptor_bytes=descriptor)


class CheckpointBytesTests(unittest.TestCase):
    def test_exact_descriptor_and_unchanged_snapshot_bind_every_supplied_byte(self):
        a, b = change(), change("other.svg", b"other")
        shards = history(a) | history(b, pretty=True)
        before = dict(shards)
        descriptor, snapshot = checkpoint(shards)
        expected_state = {
            "values": {row["key"]: row["value"] for row in (a, b)},
            "heads": {row["key"]: [sha(wire(row))] for row in (a, b)},
            "history": sha(wire(sorted(sha(data) for data in shards.values()))),
        }
        self.assertEqual(snapshot, wire({"schema": "kiln-change-snapshot/1",
                                         "state": expected_state}) + b"\n")
        self.assertEqual(snapshot, m.compact(m.replay(shards, PACKAGE)))
        expected = {"schema": "kiln-change-checkpoint/1", "package": PACKAGE,
                    "shards": [{"name": name, "size": len(data), "sha256": sha(data)}
                               for name, data in sorted(shards.items())],
                    "snapshot": {"size": len(snapshot), "sha256": sha(snapshot)}}
        self.assertEqual(descriptor, wire(expected) + b"\n")
        self.assertEqual(checkpoint(dict(reversed(list(shards.items())))), (descriptor, snapshot))
        self.assertEqual(shards, before)

    def test_empty_history_has_original_snapshot_bytes(self):
        descriptor, snapshot = checkpoint({})
        self.assertEqual(snapshot,
                         b'{"schema":"kiln-change-snapshot/1","state":{"heads":{},'
                         b'"history":"4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945",'
                         b'"values":{}}}\n')
        self.assertEqual(json.loads(descriptor)["shards"], [])

    def test_note_and_whitespace_provenance_changes_without_changing_fact_heads(self):
        row = change()
        variants = [history(row), history(row, note="echo never execute"), history(row, pretty=True)]
        pairs = [checkpoint(shards) for shards in variants]
        states = [json.loads(snapshot)["state"] for _, snapshot in pairs]
        self.assertEqual(len({descriptor for descriptor, _ in pairs}), 3)
        self.assertEqual(len({state["history"] for state in states}), 3)
        self.assertTrue(all(state["heads"] == states[0]["heads"] for state in states))
        combined = json.loads(checkpoint(variants[0] | variants[1])[1])["state"]
        self.assertEqual(combined["heads"], states[0]["heads"])

    def test_tombstone_recipe_and_explicit_join_preserve_replay_semantics(self):
        initial = change()
        deleted = change(data=None, previous=[sha(wire(initial))])
        left = change(data=b"left", previous=[sha(wire(deleted))])
        right = change(data=b"right", previous=[sha(wire(deleted))])
        joined = change(data=b"chosen", previous=[sha(wire(left)), sha(wire(right))])
        recipe = {"key": "@recipe", "previous": [], "value": RECIPE}
        shards = history(initial, recipe) | history(deleted)
        self.assertIsNone(json.loads(checkpoint(shards)[1])["state"]["values"]["image.svg"])
        shards |= history(left) | history(right)
        with self.assertRaisesRegex(ValueError, "unresolved"):
            checkpoint(shards)
        shards |= history(joined)
        state = json.loads(checkpoint(shards)[1])["state"]
        self.assertEqual(state["values"], {"image.svg": joined["value"], "@recipe": RECIPE})
        self.assertEqual(state["heads"]["image.svg"], [sha(wire(joined))])

    def test_recipe_fork_requires_explicit_join_and_recipe_deletion_refuses(self):
        first = {"key": "@recipe", "previous": [], "value": RECIPE}
        left = dict(first, previous=[sha(wire(first))])
        right = dict(left, value=dict(RECIPE, build=[["render", "alternative"]]))
        shards = history(first) | history(left) | history(right)
        with self.assertRaisesRegex(ValueError, "unresolved"):
            checkpoint(shards)
        joined = dict(right, previous=sorted([sha(wire(left)), sha(wire(right))]))
        self.assertEqual(json.loads(checkpoint(shards | history(joined))[1])["state"]
                         ["values"]["@recipe"], right["value"])
        with self.assertRaises(ValueError):
            checkpoint(history(dict(first, value=None)))

    def test_missing_cross_key_parents_and_cycle_refuse_through_existing_replay(self):
        other = change("other.svg")
        for parent in ("0" * 64, sha(wire(other))):
            with self.subTest(parent=parent), self.assertRaisesRegex(ValueError, "predecessor"):
                checkpoint(history(other) | history(change(previous=[parent])))
        # A cryptographic fixed point is not a feasible fixture. Controlled
        # record IDs exercise the existing reducer's actual cycle check.
        one = {"key": "image.svg", "previous": ["2" * 64],
               "value": {"sha256": "1" * 64, "mode": 420}}
        two = {"key": "image.svg", "previous": ["1" * 64],
               "value": {"sha256": "2" * 64, "mode": 420}}
        with mock.patch.object(m, "identity", side_effect=lambda row: row["value"]["sha256"]):
            with self.assertRaisesRegex(ValueError, "cyclic"):
                checkpoint(history(one) | history(two))

    def test_hash_tamper_malformed_json_wrong_package_and_mode_refuse(self):
        shards = history(change())
        name, data = next(iter(shards.items()))
        cases = [{name: data + b" "}, {f"kiln-{sha(b'not json')}.json": b"not json"},
                 history(change(), package="another/package"),
                 history(dict(change(), value={"sha256": "0" * 64, "mode": 493}))]
        for candidate in cases:
            with self.subTest(candidate=candidate), self.assertRaises(ValueError):
                checkpoint(candidate)

    def test_one_admitted_capture_is_used_by_both_replay_and_descriptor(self):
        original = history(change())
        expected = dict(original)
        real_replay = m.replay

        def replay(captured, package):
            self.assertIsNot(captured, original)
            self.assertEqual(captured, expected)
            # Inject a change after capture to catch any later re-read. Real
            # callers must obey the stable-dict precondition, not rely on this.
            original.clear()
            return real_replay(captured, package)

        with mock.patch.object(m, "replay", side_effect=replay) as replay_call:
            descriptor, snapshot = checkpoint(original)
        self.assertEqual(replay_call.call_count, 1)
        self.assertEqual(len(json.loads(descriptor)["shards"]), 1)
        self.assertIn("image.svg", json.loads(snapshot)["state"]["values"])


class CheckpointAdmissionTests(unittest.TestCase):
    def assert_metadata_refusal(self, shards, package=PACKAGE, **limits):
        with mock.patch.object(m, "replay", side_effect=AssertionError("replay before admission")), \
                mock.patch.object(m, "digest", side_effect=AssertionError("hash before admission")):
            with self.assertRaises(ValueError):
                checkpoint(shards, package, **limits)

    def test_exact_builtins_reject_custom_callbacks_before_invocation(self):
        class Mapping(dict):
            def __len__(self):
                raise AssertionError("custom len")

            def items(self):
                raise AssertionError("custom items")

        class Text(str):
            def __len__(self):
                raise AssertionError("custom text len")

            def encode(self, *args):
                raise AssertionError("custom encode")

        class Payload(bytes):
            def __len__(self):
                raise AssertionError("custom bytes len")

        class Budget(int):
            def __le__(self, other):
                raise AssertionError("custom comparison")

        name = "kiln-" + "0" * 64 + ".json"
        for shards in (Mapping(), [], None, {Text(name): b""}, {name: Payload(b"")},
                       {name: bytearray()}, {name: memoryview(b"")}, {b"bytes-name": b""}):
            with self.subTest(shards_type=type(shards)):
                self.assert_metadata_refusal(shards)
        self.assert_metadata_refusal({}, Text(PACKAGE))
        for budget in (True, False, Budget(100), 0, -1, None, "100", 1.0):
            for field in ("snapshot", "descriptor"):
                with self.subTest(budget=budget, field=field):
                    self.assert_metadata_refusal({}, **{field: budget})

    def test_package_character_and_encoded_bounds_and_invalid_unicode(self):
        for package in (None, "", "x" * 257, "é" * 129, "a\x00", "a\r", "a\n", "\ud800"):
            with self.subTest(package=repr(package)):
                self.assert_metadata_refusal({}, package)
        for package in ("x" * 256, "é" * 128):
            self.assertEqual(json.loads(checkpoint({}, package)[0])["package"], package)

    def test_names_refuse_before_encoding_and_non_shards_never_disappear(self):
        for name in ("ordinary.md", "_meta.md", "../kiln-" + "0" * 64 + ".json",
                     "kiln-" + "A" * 64 + ".json", "kiln-" + "é" * 64 + ".json",
                     "kiln-" + "\ud800" * 64 + ".json", "x" * 10000):
            with self.subTest(name=repr(name)):
                self.assert_metadata_refusal({name: b""})

    def test_metadata_limits_precede_all_hashing_and_replay(self):
        def names(count, data):
            return {f"kiln-{i:064x}.json": data for i in range(count)}

        self.assert_metadata_refusal(names(4097, b""))
        self.assert_metadata_refusal(names(1, b"x" * ((1 << 20) + 1)))
        self.assert_metadata_refusal(names(17, b"x" * (1 << 20)))
        # Admission boundaries themselves should reach replay. No large fake
        # history is decoded or hashed merely to prove these metadata limits.
        for shards in (names(4096, b""), names(16, b"x" * (1 << 20))):
            with mock.patch.object(m, "replay", side_effect=RuntimeError("admitted")):
                with self.assertRaisesRegex(RuntimeError, "admitted"):
                    checkpoint(shards)

    def test_invalid_final_metadata_entry_precedes_replay_even_with_valid_prefix(self):
        shards = history(change()) | {"not-a-shard": b""}
        self.assert_metadata_refusal(shards)


class CheckpointBudgetTests(unittest.TestCase):
    def test_both_exact_and_one_less_complete_output_budgets(self):
        shards = history(change())
        descriptor, snapshot = checkpoint(shards)
        self.assertEqual(checkpoint(shards, snapshot=len(snapshot), descriptor=len(descriptor)),
                         (descriptor, snapshot))
        for snapshot_limit, descriptor_limit in ((len(snapshot) - 1, len(descriptor)),
                                                  (len(snapshot), len(descriptor) - 1)):
            with self.subTest(snapshot=snapshot_limit, descriptor=descriptor_limit):
                with mock.patch.object(m, "compact", side_effect=AssertionError("allocated early")):
                    with self.assertRaisesRegex(ValueError, "budget"):
                        checkpoint(shards, snapshot=snapshot_limit, descriptor=descriptor_limit)

    def test_unicode_escaping_and_integer_widths_use_existing_json_bytes(self):
        packages = ("a", "é/😀", "quote\"backslash\\tab\t", "a" * 256)
        for package in packages:
            for argv in ("é😀\t\"\\", "x" * 4096):
                recipe = {"key": "@recipe", "previous": [],
                          "value": dict(RECIPE, build=[["render", argv]])}
                shards = history(recipe, package=package)
                with self.subTest(package=package, argv_length=len(argv)):
                    descriptor, snapshot = checkpoint(shards, package)
                    self.assertEqual(snapshot, m.compact(m.replay(shards, package)))
                    self.assertEqual(checkpoint(shards, package, len(snapshot), len(descriptor)),
                                     (descriptor, snapshot))
                    self.assertEqual(json.loads(descriptor)["snapshot"]["sha256"], sha(snapshot))

    def test_invalid_unicode_recipe_never_reaches_complete_snapshot_allocation(self):
        recipe = {"key": "@recipe", "previous": [],
                  "value": dict(RECIPE, build=[["render", "\ud800"]])}
        # A valid JSON escape can decode to a lone surrogate. The old identity
        # encoder already refuses it; no repair or new weak acceptance path.
        block = {"schema": "kiln-change/1", "package": PACKAGE,
                 "note": "Explain", "changes": [recipe]}
        data = json.dumps(block).encode()
        with mock.patch.object(m, "compact", side_effect=AssertionError("allocated early")):
            with self.assertRaises(UnicodeEncodeError):
                checkpoint({f"kiln-{sha(data)}.json": data})

    def test_counting_stops_without_joining_remaining_serializer_chunks(self):
        def tokens():
            yield "{"
            raise AssertionError("count continued after output budget exceeded")

        with mock.patch.object(m.json.JSONEncoder, "iterencode", return_value=tokens()):
            with self.assertRaisesRegex(ValueError, "budget"):
                m._checkpoint_size({}, 1)

    def test_snapshot_and_descriptor_measurement_mismatch_refuse(self):
        real_compact, real_canonical = m.compact, m.canonical
        with mock.patch.object(m, "compact", side_effect=lambda state: real_compact(state) + b" "):
            with self.assertRaisesRegex(ValueError, "snapshot size measurement mismatch"):
                checkpoint({})

        def wrong_descriptor(value):
            result = real_canonical(value)
            if isinstance(value, dict) and value.get("schema") == "kiln-change-checkpoint/1":
                return result + b" "
            return result

        with mock.patch.object(m, "canonical", side_effect=wrong_descriptor):
            with self.assertRaisesRegex(ValueError, "descriptor size measurement mismatch"):
                checkpoint({})


if __name__ == "__main__":
    unittest.main()
