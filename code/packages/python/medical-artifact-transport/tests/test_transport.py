"""Remote-like scoped services exercise streams without filesystem/network access."""

import unittest
from hashlib import sha256

from medical_artifact_transport import Artifact, Part, Snapshot, fetch, transfer


def part(name, raw):
    return Part(name, sha256(raw).hexdigest(), len(raw))


class ReadContext:
    def __init__(self, owner, chunks):
        self.owner, self.chunks = owner, chunks

    def __enter__(self):
        return iter(self.chunks)

    def __exit__(self, *_):
        self.owner.closed += 1
        self.owner.events.append("reader")
        return self.owner.suppress


class Reader:
    def __init__(self, granted, *, suppress=False, events=None):
        self.granted, self.suppress = granted, suppress
        self.requests, self.closed = [], 0
        self.events = events if events is not None else []

    def open(self, descriptor):
        self.requests.append(descriptor)
        return ReadContext(self, self.granted[descriptor])


class Stage:
    def __init__(self, owner, artifact, expected):
        self.owner, self.artifact, self.expected = owner, artifact, expected
        self.parts, self.published = {}, False

    def __enter__(self):
        return self

    def write(self, name, chunk):
        if self.owner.fail_write:
            raise OSError("staging write interrupted")
        self.parts[name] = self.parts.get(name, b"") + chunk

    def commit(self):
        self.owner.commit_calls += 1
        if self.owner.conflict:
            raise ValueError("concurrent publication changed expected version")
        if self.owner.false_receipt:
            return None
        for p in self.artifact.parts:
            assert part(p.name, self.parts[p.name]) == p
        snapshot = Snapshot(self.artifact, "version-" + str(self.owner.commit_calls))
        self.owner.head = snapshot
        self.owner.used = self.published = True
        return snapshot

    def __exit__(self, *_):
        self.owner.closed += 1
        self.owner.events.append("staging")
        if not self.published:
            self.owner.incomplete.append(self.parts)
        return self.owner.suppress


class Publisher:
    def __init__(
        self, *, conflict=False, false_receipt=False, suppress=False, fail_write=False, events=None
    ):
        self.head, self.used = None, False
        self.conflict, self.false_receipt, self.suppress = conflict, false_receipt, suppress
        self.fail_write = fail_write
        self.events = events if events is not None else []
        self.commit_calls, self.closed, self.incomplete = 0, 0, []

    def stage(self, artifact, expected):
        if self.used and self.head is None:
            raise ValueError("missing head is not a fresh destination")
        current = self.head.version if self.head else None
        if expected != current:
            raise ValueError("stale conditional publication version")
        return Stage(self, artifact, expected)


class TransportTests(unittest.TestCase):
    def test_paging_and_multipart_publication_use_only_granted_chunks(self):
        model, state = b"model-weights", b"optimizer-state"
        a, b = part("weights.npz", model), part("optimizer.bin", state)
        reader = Reader({a: [model[:1], model[1:6], model[6:]], b: [state]})
        self.assertEqual(fetch(a, reader), model)
        publisher = Publisher()
        artifact = Artifact((a, b))
        receipt = transfer(artifact, reader, publisher, expected_version=None)
        self.assertEqual(receipt, publisher.head)
        self.assertEqual(publisher.commit_calls, 1)
        self.assertEqual((reader.closed, publisher.closed), (3, 1))
        self.assertEqual(reader.requests, [a, a, b])
        with self.assertRaises(KeyError):
            fetch(part("ungranted", b"sibling"), reader)
        with self.assertRaises(ValueError):
            transfer(artifact, reader, publisher, expected_version=None)
        transfer(artifact, reader, publisher, expected_version=receipt.version)
        self.assertEqual(publisher.commit_calls, 2)
        publisher.head = None  # Simulated damaged state of this test-owned service.
        with self.assertRaises(ValueError):
            transfer(artifact, reader, publisher, expected_version=None)

    def test_invalid_descriptors_and_missing_services_fail_before_effects(self):
        for name, digest, size in [
            ("..", "a" * 64, 1),
            ("../sibling", "a" * 64, 1),
            ("x", "BAD", 1),
            ("x", "a" * 64, True),
            ("x", "a" * 64, 0),
            ("x", "a" * 64, 67108865),
        ]:
            with self.assertRaises(ValueError):
                Part(name, digest, size)
        p = part("x", b"x")
        for values in [
            [],
            (),
            (p, p),
            (p,) * 17,
            tuple(Part(str(i), "a" * 64, 67108864) for i in range(5)),
            (None,),
        ]:
            with self.assertRaises(ValueError):
                Artifact(values)
        for value in [None, "", "x" * 257, 1]:
            with self.assertRaises(ValueError):
                Snapshot(Artifact((p,)), value)
        with self.assertRaises(ValueError):
            Snapshot(None, "version")
        with self.assertRaises(ValueError):
            fetch(None, Reader({}))
        with self.assertRaises(ValueError):
            fetch(p, None)
        for artifact, reader, publisher in [
            (None, Reader({}), Publisher()),
            (Artifact((p,)), None, Publisher()),
            (Artifact((p,)), Reader({}), None),
        ]:
            with self.assertRaises(ValueError):
                transfer(artifact, reader, publisher, expected_version=None)
        with self.assertRaises(ValueError):
            transfer(Artifact((p,)), Reader({}), Publisher(), expected_version=123)

    def test_corruption_and_partial_transfer_never_commit(self):
        p = part("model", b"valid")
        for chunks in [
            [],
            [b""],
            [b"bad"],
            [b"other"],
            [b"valid", b"extra"],
            [bytearray(b"valid")],
            [b"x" * 65537],
        ]:
            reader, publisher = Reader({p: chunks}), Publisher()
            with self.assertRaises(ValueError):
                transfer(Artifact((p,)), reader, publisher, expected_version=None)
            self.assertEqual(publisher.commit_calls, 0)
            self.assertIsNone(publisher.head)
            self.assertEqual((reader.closed, publisher.closed), (1, 1))
            self.assertEqual(len(publisher.incomplete), 1)

    def test_bounded_chunk_count_and_suppressed_provider_failures(self):
        p = part("x", b"x" * 65537)
        with self.assertRaises(ValueError):
            fetch(p, Reader({p: (b"x" for _ in range(65537))}))
        q = part("short", b"ok")
        with self.assertRaises(ValueError):
            fetch(q, Reader({q: [b"ok", b""]}, suppress=True))
        with self.assertRaises(ValueError):
            transfer(
                Artifact((q,)),
                Reader({q: [b"bad"]}),
                Publisher(suppress=True),
                expected_version=None,
            )

    def test_commit_conflicts_and_false_receipts_are_not_retried(self):
        p = part("x", b"ok")
        for publisher in [Publisher(conflict=True), Publisher(false_receipt=True, suppress=True)]:
            with self.assertRaises(ValueError):
                transfer(Artifact((p,)), Reader({p: [b"ok"]}), publisher, expected_version=None)
            self.assertEqual(publisher.commit_calls, 1)
            self.assertEqual(publisher.closed, 1)
            self.assertIsNone(publisher.head)

    def test_consumer_write_failure_closes_suspended_reader_before_staging(self):
        p = part("weights", b"abc")
        events = []
        reader, publisher = (
            Reader({p: [b"a", b"bc"]}, events=events),
            Publisher(fail_write=True, events=events),
        )
        with self.assertRaises(OSError):
            transfer(Artifact((p,)), reader, publisher, expected_version=None)
        self.assertEqual(reader.closed, 1)
        self.assertEqual(publisher.closed, 1)
        self.assertEqual(publisher.commit_calls, 0)
        self.assertIsNone(publisher.head)
        self.assertEqual(events, ["reader", "staging"])


if __name__ == "__main__":
    unittest.main()
