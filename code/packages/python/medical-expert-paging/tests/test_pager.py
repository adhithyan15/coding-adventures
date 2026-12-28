"""Control fixtures only: never load a neural model or heldout clinical record."""

import unittest
from contextlib import contextmanager
from hashlib import sha256

from medical_artifact_transport import Artifact, Part

from medical_expert_paging import Expert, Pager


def expert(name, raw=b"model"):
    return Expert(name, Artifact((Part(name + ".weights", sha256(raw).hexdigest(), len(raw)),)))


class Memory:
    def __init__(self, values):
        self.values, self.reads = values, []

    @contextmanager
    def open(self, part):
        self.reads.append(part.name)
        yield iter((self.values[part.name],))


class Operations:
    def __init__(self):
        self.live, self.events = [], []
        self.fail_load = self.fail_release = self.fail_infer = False
        self.release_error = None

    def load(self, descriptor, parts):
        if self.live:
            raise AssertionError("two simultaneously resident models")
        self.events.append(("load", descriptor.name, parts))
        if self.fail_load:
            raise ValueError("loader failure")
        model = {"expert": descriptor.name}
        self.live.append(model)
        return model

    def release(self, model):
        self.events.append(("release", model["expert"]))
        if self.fail_release:
            raise ValueError("release failure")
        if self.release_error is not None:
            raise self.release_error
        self.live.remove(model)

    def infer(self, model, source):
        self.events.append(("infer", model["expert"], source))
        if self.fail_infer:
            raise ValueError("inference failure")
        return {"source": source, "prediction": model["expert"]}


class PagerTest(unittest.TestCase):
    def setUp(self):
        self.experts = (expert("mycin"), expert("medication_allergy"))
        self.reader = Memory({e.artifact.parts[0].name: b"model" for e in self.experts})
        self.ops = Operations()
        self.pager = Pager(
            self.experts,
            reader=self.reader,
            load=self.ops.load,
            release=self.ops.release,
            infer=self.ops.infer,
        )

    def dispatch(self, chosen, **extra):
        return self.pager.dispatch(registry=self.experts, chosen=chosen, source=b"fixture", **extra)

    def test_one_model_paging_sequence_and_raw_identity(self):
        outputs = []
        self.assertEqual(self.pager.experts, self.experts)
        with self.pager:
            for selected in (
                ("mycin",),
                ("medication_allergy",),
                ("medication_allergy",),
                ("mycin",),
            ):
                outputs.extend(self.dispatch(selected))
            self.assertEqual(
                [o.expert.name for o in outputs],
                ["mycin", "medication_allergy", "medication_allergy", "mycin"],
            )
            self.assertEqual(outputs[0].raw, {"source": b"fixture", "prediction": "mycin"})
            self.assertEqual(self.pager.statistics.successful_loads, 3)
            self.assertEqual(self.pager.statistics.cache_hits, 1)
            self.assertEqual(self.pager.statistics.evictions, 2)
            self.assertEqual(self.pager.statistics.verified_bytes, 15)
            self.assertEqual(self.pager.statistics.resident, "mycin")
        self.assertEqual(self.ops.live, [])
        self.assertIsNone(self.pager.statistics.resident)
        self.pager.close()
        with self.assertRaises(ValueError):
            self.pager.__enter__()
        with self.assertRaises(ValueError):
            self.dispatch(("mycin",))

    def test_registry_binding_unknown_duplicate_and_bounds_precede_reads(self):
        for chosen in (("other",), ("mycin", "mycin"), ("mycin",) * 3, ["mycin"], (1,)):
            with self.assertRaises(ValueError):
                self.dispatch(chosen)
        for registry in (
            self.experts[::-1],
            (expert("other"), self.experts[1]),
            list(self.experts),
        ):
            with self.assertRaises(ValueError):
                self.pager.dispatch(registry=registry, chosen=("mycin",), source=b"x")
        for source in (b"", b"a" * 129, "x", b"\xff"):
            with self.assertRaises((ValueError, UnicodeError)):
                self.pager.dispatch(registry=self.experts, chosen=("mycin",), source=source)
        self.assertEqual(self.reader.reads, [])
        self.assertEqual(self.dispatch(()), ())

    def test_corruption_evicts_before_attempt_without_loading(self):
        self.dispatch(("mycin",))
        self.reader.values["medication_allergy.weights"] = b"wrong"
        with self.assertRaises(ValueError):
            self.dispatch(("medication_allergy",))
        self.assertEqual(self.ops.live, [])
        self.assertEqual(self.pager.statistics.successful_loads, 1)
        self.assertEqual(self.pager.statistics.evictions, 1)
        self.assertIsNone(self.pager.statistics.resident)

    def test_loader_failure_and_explicit_no_model_rejected(self):
        self.ops.fail_load = True
        with self.assertRaises(ValueError):
            self.dispatch(("mycin",))
        self.assertIsNone(self.pager.statistics.resident)
        self.assertEqual(self.pager.statistics.successful_loads, 0)
        other = Pager(
            self.experts,
            reader=self.reader,
            load=lambda *_: None,
            release=self.ops.release,
            infer=self.ops.infer,
        )
        with self.assertRaises(ValueError):
            other.dispatch(registry=self.experts, chosen=("mycin",), source=b"x")

    def test_release_failure_closes_and_stops_next_read(self):
        self.dispatch(("mycin",))
        self.ops.fail_release = True
        with self.assertRaises(ValueError):
            self.dispatch(("medication_allergy",))
        self.assertEqual(self.reader.reads, ["mycin.weights"])
        with self.assertRaises(ValueError):
            self.dispatch(("mycin",))

    def test_base_exception_release_closes_before_another_load(self):
        for interruption in (KeyboardInterrupt("cancel"), SystemExit(7)):
            operations = Operations()
            pager = Pager(
                self.experts,
                reader=self.reader,
                load=operations.load,
                release=operations.release,
                infer=operations.infer,
            )
            pager.dispatch(registry=self.experts, chosen=("mycin",), source=b"x")
            reads_before = len(self.reader.reads)
            operations.release_error = interruption
            with self.assertRaises(type(interruption)) as raised:
                pager.dispatch(registry=self.experts, chosen=("medication_allergy",), source=b"x")
            self.assertIs(raised.exception, interruption)
            with self.assertRaises(ValueError):
                pager.dispatch(registry=self.experts, chosen=("mycin",), source=b"x")
            self.assertEqual(len(self.reader.reads), reads_before)
            self.assertEqual(pager.statistics.successful_loads, 1)

    def test_inference_failure_propagates_without_fallback(self):
        self.ops.fail_infer = True
        with self.assertRaises(ValueError):
            self.dispatch(("mycin", "medication_allergy"))
        self.assertEqual(self.reader.reads, ["mycin.weights"])
        self.pager.close()

    def test_descriptor_and_operation_admission(self):
        for name in ("", "../x", "MYCIN", "a" * 65, 1):
            with self.assertRaises(ValueError):
                Expert(name, self.experts[0].artifact)
        with self.assertRaises(ValueError):
            Expert("okay", None)
        for registry in (
            (),
            self.experts * 9,
            (self.experts[0],) * 2,
            (None,),
            list(self.experts),
        ):
            with self.assertRaises(ValueError):
                Pager(
                    registry,
                    reader=self.reader,
                    load=self.ops.load,
                    release=self.ops.release,
                    infer=self.ops.infer,
                )
        for reader, load in ((None, self.ops.load), (self.reader, None)):
            with self.assertRaises(ValueError):
                Pager(
                    self.experts,
                    reader=reader,
                    load=load,
                    release=self.ops.release,
                    infer=self.ops.infer,
                )


if __name__ == "__main__":
    unittest.main()
