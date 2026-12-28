"""Owned context/value controls; no native default or monkey patches."""

import unittest
from contextlib import contextmanager
from hashlib import sha256

from medical_artifact_transport import Part, fetch
from medical_artifact_transport.streams import PartStreamReader


class Resource:
    def __init__(self, chunks):
        self.chunks, self.opened, self.closed = chunks, [], 0

    @contextmanager
    def open(self, identifier):
        self.opened.append(identifier)
        try:
            yield iter(self.chunks)
        finally:
            self.closed += 1


class Streams(unittest.TestCase):
    def part(self, raw=b"x", name="owned"):
        return Part(name, sha256(raw).hexdigest(), len(raw))

    def test_partition_and_verified_fetch(self):
        raw = b"x" * 1048576 + b"tail"
        p = self.part(raw)
        resource = Resource((raw[:1048576], raw[1048576:]))
        reader = PartStreamReader((p,), resources=resource)
        with reader.open(p) as chunks:
            pieces = tuple(chunks)
        self.assertEqual(b"".join(pieces), raw)
        self.assertTrue(all(0 < len(c) <= 65536 for c in pieces))
        self.assertEqual(fetch(p, reader), raw)
        self.assertEqual(resource.opened, ["owned", "owned"])
        self.assertEqual(resource.closed, 2)

    def test_exact_grant_before_any_provider_call(self):
        p = self.part()
        resource = Resource((b"x",))
        reader = PartStreamReader((p,), resources=resource)
        for other in (
            None,
            self.part(name="sibling"),
            Part(p.name, "a" * 64, 1),
            Part(p.name, p.digest, 2),
        ):
            with self.assertRaises(ValueError):
                with reader.open(other):
                    pass
        self.assertEqual(resource.opened, [])

    def test_descriptor_provider_bounds(self):
        p = self.part()
        for parts, provider in (
            ((), Resource(())),
            ([p], Resource(())),
            ((None,), Resource(())),
            ((p, p), Resource(())),
            ((p,), object()),
            ((p,) * 49, Resource(())),
        ):
            with self.assertRaises(ValueError):
                PartStreamReader(parts, resources=provider)

    def test_underlying_chunk_shape_and_count(self):
        p = self.part()
        for chunks in ((b"",), (bytearray(b"x"),), (b"x" * 1048577,), (b"x",) * 65537):
            resource = Resource(chunks)
            with self.assertRaises(ValueError):
                with PartStreamReader((p,), resources=resource).open(p) as source:
                    tuple(source)
            self.assertEqual(resource.closed, 1)

    def test_early_exit_and_consumer_failure_close_scope(self):
        p = self.part()
        resource = Resource((b"x", b"y"))
        reader = PartStreamReader((p,), resources=resource)
        with reader.open(p) as chunks:
            self.assertEqual(next(chunks), b"x")
        with self.assertRaisesRegex(RuntimeError, "consumer"):
            with reader.open(p):
                raise RuntimeError("consumer")
        self.assertEqual(resource.closed, 2)

    def test_suppression_is_not_success(self):
        class Suppression:
            def __enter__(self):
                return iter((b"",))

            def __exit__(self, *args):
                return True

        class Backend:
            def open(self, identifier):
                return Suppression()

        p = self.part()
        reader = PartStreamReader((p,), resources=Backend())
        with self.assertRaisesRegex(ValueError, "suppressed"):
            with reader.open(p) as chunks:
                tuple(chunks)
        with self.assertRaisesRegex(ValueError, "suppressed"):
            with reader.open(p):
                raise RuntimeError("consumer")

    def test_backend_error_propagates(self):
        class Failure:
            def __enter__(self):
                raise RuntimeError("backend")

            def __exit__(self, *args):
                return False

        class Backend:
            def open(self, identifier):
                return Failure()

        p = self.part()
        with self.assertRaisesRegex(RuntimeError, "backend"):
            with PartStreamReader((p,), resources=Backend()).open(p):
                pass
