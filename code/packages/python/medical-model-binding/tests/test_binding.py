"""Source/identity corruption controls; synthetic bytes are not trained models."""

import unittest
from copy import deepcopy
from dataclasses import FrozenInstanceError, asdict
from types import SimpleNamespace

from medical_model_binding import ArtifactIdentity, bind_exports, canonical, digest, document


class Reader:
    def __init__(self, weights, *, step=2000, threshold=0.3):
        self.config = {"context": 128}
        self.vocabulary = {"kind": ["fact"]}
        self.table = {"fixture": 0.5}
        self.manifest = {
            "version": 1,
            "architecture": "fixed",
            "config": self.config,
            "schema": self.vocabulary,
            "parameter_count": 38910,
            "weights_sha256": digest(weights),
            "training": {"steps": step, "selected_threshold": threshold},
        }
        self.rebind()

    def rebind(self):
        self.identity = ArtifactIdentity(
            digest(canonical(self.manifest)),
            digest(canonical(self.manifest)),
            self.manifest["weights_sha256"],
            digest(canonical(self.table)),
        )

    def artifact_identity(self):
        return self.identity


def fixture():
    p, c = Reader(b"parent"), Reader(b"selected")
    cp = SimpleNamespace(step=2000, state=SimpleNamespace(model=b"selected"))
    model = {
        "manifest": canonical(c.manifest),
        "weights": b"selected",
        "grounding": canonical(p.table),
    }
    pins = {
        "parent_weights_sha256": digest(b"parent"),
        "parent_manifest_sha256": digest(canonical(p.manifest)),
        "grounding_raw_sha256": digest(model["grounding"]),
        "grounding_canonical_sha256": digest(model["grounding"]),
    }
    return p, c, cp, model, pins, canonical(p.manifest)


def run(values, threshold=0.3):
    p, c, cp, model, pins, parentraw = values
    return bind_exports(p, c, cp, threshold, model, pins, parent_manifest_raw=parentraw)


class BindingTests(unittest.TestCase):
    def test_complete_ticket_is_exact_and_inputs_not_modified(self):
        values = fixture()
        original = deepcopy(values[3:])
        ticket = run(values)
        self.assertEqual(
            asdict(ticket),
            {
                "manifest_sha256": digest(values[3]["manifest"]),
                "weights_sha256": digest(b"selected"),
                "grounding_raw_sha256": digest(values[3]["grounding"]),
                "grounding_canonical_sha256": digest(values[3]["grounding"]),
                "selected_step": 2000,
                "selected_threshold": 0.3,
            },
        )
        self.assertEqual(values[3:], original)
        with self.assertRaises(FrozenInstanceError):
            ticket.selected_step = 7

    def test_bounded_json_utf8_finite_duplicate_object_controls(self):
        self.assertEqual(document(b'{"x":.5}'.replace(b":.", b":0."), 20), {"x": 0.5})
        for raw, limit in (
            (b"", 10),
            (bytearray(b"{}"), 10),
            (b"{}", 1),
            (b"[]", 10),
            (b'{"a":1,"a":2}', 50),
            (b'{"n":NaN}', 30),
            (b'{"n":1e999}', 30),
            (b"\xff", 10),
        ):
            with self.subTest(raw=raw), self.assertRaises((ValueError, UnicodeError)):
                document(raw, limit)

    def test_exact_selected_export_parent_and_grounding_joins(self):
        for kind in (
            "weights",
            "manifest",
            "grounding",
            "parent_manifest",
            "parent_table",
            "candidate_table",
            "reference",
            "observed",
            "pin_parent",
            "pin_ground_raw",
            "pin_ground_canonical",
        ):
            with self.subTest(kind=kind):
                v = list(fixture())
                p, c, cp, m, e, raw = v
                if kind in ("weights", "manifest", "grounding"):
                    m[kind] += b" "
                elif kind == "parent_manifest":
                    v[-1] += b" "
                elif kind == "parent_table":
                    p.table["changed"] = True
                elif kind == "candidate_table":
                    c.table["changed"] = True
                elif kind == "reference":
                    p.identity = object()
                elif kind == "observed":
                    c.identity = object()
                elif kind == "pin_parent":
                    e["parent_weights_sha256"] = "0" * 64
                elif kind == "pin_ground_raw":
                    e["grounding_raw_sha256"] = "0" * 64
                else:
                    e["grounding_canonical_sha256"] = "0" * 64
                with self.assertRaises(ValueError):
                    run(v)

    def test_coherent_artifacts_cannot_change_selected_metadata_or_schema(self):
        for kind in (
            "threshold",
            "step",
            "architecture",
            "config",
            "schema",
            "version",
            "parameter_count",
        ):
            with self.subTest(kind=kind):
                v = fixture()
                c = v[1]
                if kind == "threshold":
                    c.manifest["training"]["selected_threshold"] = 0.5
                elif kind == "step":
                    c.manifest["training"]["steps"] = 3000
                else:
                    c.manifest[kind] = "changed"
                c.rebind()
                v[3]["manifest"] = canonical(c.manifest)
                with self.assertRaises(ValueError):
                    run(v)

    def test_closed_shape_immutable_weights_and_independent_selection_numbers(self):
        for model in ({}, {"extra": b"x"}, None):
            v = list(fixture())
            v[3] = model
            with self.assertRaises(ValueError):
                run(v)
        for raw in (bytearray(b"selected"), b""):
            v = fixture()
            v[3]["weights"] = raw
            with self.assertRaises(ValueError):
                run(v)
        for step, threshold in (
            (True, 0.3),
            (0, 0.3),
            (2**53, 0.3),
            (2000, True),
            (2000, float("nan")),
            (2000, -0.1),
            (2000, 1.1),
        ):
            v = fixture()
            v[2].step = step
            with self.assertRaises(ValueError):
                run(v, threshold)
        v = fixture()
        v[2].state.model = bytearray(b"selected")
        with self.assertRaises(ValueError):
            run(v)


if __name__ == "__main__":
    unittest.main()
