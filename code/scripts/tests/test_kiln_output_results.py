"""Portable output admission, independent of native execution and host storage."""

import dataclasses
import hashlib
import importlib
import pathlib
import subprocess
import sys
import unittest
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parents[3]
CAS_SRC = ROOT / "code/packages/python/content_addressable_storage/src"
CI = ROOT / "code/programs/go/kiln/ci"
sys.path.insert(0, str(CAS_SRC))
sys.path.insert(0, str(CI))
m = importlib.import_module("output_results")
from coding_adventures_content_addressable_storage import (  # noqa: E402
    Digest,
    HashAlgorithm,
    MemoryBackend,
    VerifiedCAS,
)


def sha256(data):
    return hashlib.sha256(data).digest()


ALGORITHM = HashAlgorithm("sha256", 32, sha256)
LIMITS = m.OutputLimits(4, 100, 100, 200)


class Source:
    def __init__(self, files):
        self.files, self.calls = files, []

    def read(self, name, max_bytes):
        self.calls.append((name, max_bytes))
        return self.files[name]


class Store:
    def __init__(self):
        self.backend = MemoryBackend()
        self.cas = VerifiedCAS(self.backend, ALGORITHM)
        self.calls = []

    def put(self, data):
        self.calls.append(("put", data))
        return self.cas.put(data)

    def get(self, address):
        self.calls.append(("get", address))
        return self.cas.get(address)


def expected(name="product", data=b"product"):
    return m.ExpectedOutput(name, len(data), ALGORITHM.digest(data))


class OutputResultsTests(unittest.TestCase):
    def check_error(self, kind, records=None, source=None, cas=None,
                    algorithm=ALGORITHM, limits=LIMITS):
        source = source if source is not None else Source({"product": b"product"})
        cas = cas if cas is not None else Store()
        records = [expected()] if records is None else records
        with self.assertRaises(m.OutputResultError) as caught:
            m.store_outputs(records, source, cas, algorithm, limits)
        self.assertEqual(caught.exception.kind, kind)
        self.assertNotIn("b'", str(caught.exception))
        return caught.exception, source, cas

    def test_roundtrip_order_dedup_and_opaque_names(self):
        files = {"z/../logical": b"same", "a": b"same", "empty": b""}
        source, store = Source(files), Store()
        rows = [expected(name, data) for name, data in files.items()]
        result = m.store_outputs(iter(rows), source, store, ALGORITHM, LIMITS)
        self.assertEqual(tuple(row.name for row in result), ("a", "empty", "z/../logical"))
        self.assertEqual(source.calls, [("a", 4), ("empty", 0), ("z/../logical", 4)])
        self.assertEqual(result[0].digest, result[2].digest)
        self.assertEqual(store.cas.get(result[1].digest), b"")
        self.assertEqual(m.store_outputs(rows, source, store, ALGORITHM, LIMITS), result)
        with self.assertRaises(dataclasses.FrozenInstanceError):
            result[0].size = 999

    def test_empty_set_has_no_provider_operations(self):
        source, store = Source({}), Store()
        algorithm = HashAlgorithm("sha256", 32, mock.Mock(side_effect=AssertionError))
        self.assertEqual(m.store_outputs([], source, store, algorithm,
                                        m.OutputLimits(0, 0, 0, 0)), ())
        self.assertEqual((source.calls, store.calls), ([], []))

    def test_all_metadata_precedes_every_provider_operation(self):
        invalid = [
            {}, m.ExpectedOutput("", 0, ALGORITHM.digest(b"")),
            m.ExpectedOutput(b"name", 0, ALGORITHM.digest(b"")),
            m.ExpectedOutput("\ud800", 0, ALGORITHM.digest(b"")),
            m.ExpectedOutput("x" * 101, 0, ALGORITHM.digest(b"")),
            m.ExpectedOutput("x", True, ALGORITHM.digest(b"")),
            m.ExpectedOutput("x", -1, ALGORITHM.digest(b"")),
            m.ExpectedOutput("x", 101, ALGORITHM.digest(b"")),
            m.ExpectedOutput("x", 0, Digest("other", b"0" * 32)),
            m.ExpectedOutput("x", 0, Digest("sha256", b"0")),
            m.ExpectedOutput("x", 0, "not-a-digest"),
        ]
        hash_call = mock.Mock(side_effect=AssertionError("hash must not run"))
        algorithm = HashAlgorithm("sha256", 32, hash_call)
        for row in invalid:
            with self.subTest(row=row):
                _, source, store = self.check_error(
                    "invalid_metadata", [expected(), row], algorithm=algorithm)
                self.assertEqual((source.calls, store.calls), ([], []))
        self.assertEqual(hash_call.call_count, 0)

    def test_duplicate_aggregate_count_and_utf8_byte_limits(self):
        cases = [([expected(), expected()], LIMITS),
                 ([expected("a", b"a" * 100), expected("b", b"b" * 100),
                   expected("c", b"c")], LIMITS),
                 ([expected(str(i), b"") for i in range(5)], LIMITS),
                 ([expected("é", b"")], m.OutputLimits(1, 1, 0, 0))]
        for records, limits in cases:
            with self.subTest(records=records):
                _, source, store = self.check_error("invalid_metadata", records, limits=limits)
                self.assertEqual((source.calls, store.calls), ([], []))

    def test_count_collection_stops_before_unbounded_tail(self):
        seen = []

        def records():
            for i in range(100):
                seen.append(i)
                yield expected(str(i), b"")

        self.check_error("invalid_metadata", records(), limits=m.OutputLimits(2, 10, 0, 0))
        self.assertEqual(seen, [0, 1, 2])

    def test_invalid_limits_and_missing_interfaces_fail_closed(self):
        for field in dataclasses.fields(LIMITS):
            for value in (-1, True, 1.5, "1"):
                with self.subTest(field=field.name, value=value):
                    self.check_error("invalid_metadata", limits=dataclasses.replace(
                        LIMITS, **{field.name: value}))
        self.check_error("invalid_metadata", limits=object())
        self.check_error("invalid_metadata", algorithm=object())
        self.check_error("invalid_metadata", source=object())
        self.check_error("invalid_metadata", cas=object())
        self.check_error("invalid_metadata", cas=type("PutOnly", (), {"put": lambda _: None})())
        self.check_error("invalid_metadata", records=42)

    def test_metadata_iterator_exception_retains_cause(self):
        cause = RuntimeError("record source failed")

        def broken():
            yield expected()
            raise cause

        error, source, store = self.check_error("invalid_metadata", broken())
        self.assertIs(error.__cause__, cause)
        self.assertEqual((source.calls, store.calls), ([], []))

    def test_missing_and_failed_source_retain_cause(self):
        error, _, store = self.check_error("source_missing", source=Source({}))
        self.assertIsInstance(error.__cause__, KeyError)
        self.assertEqual(error.name, "product")
        self.assertEqual(store.calls, [])
        cause = OSError("provider unavailable")
        source = type("Broken", (), {"read": mock.Mock(side_effect=cause)})()
        error, _, store = self.check_error("source_failure", source=source)
        self.assertIs(error.__cause__, cause)
        self.assertEqual(store.calls, [])

    def test_source_type_size_and_hash_tampering_never_reach_cas(self):
        for data in (bytearray(b"product"), memoryview(b"product"), "product",
                     b"", b"different", b"PRODUCt"):
            with self.subTest(data=data):
                _, _, store = self.check_error("content_mismatch", source=Source({"product": data}))
                self.assertEqual(store.calls, [])

    def test_hash_provider_failures_retain_validated_cause(self):
        for value in (lambda _: b"short", lambda _: bytearray(32),
                      mock.Mock(side_effect=RuntimeError("hash unavailable"))):
            error, _, store = self.check_error(
                "content_mismatch", algorithm=HashAlgorithm("sha256", 32, value))
            self.assertIsNotNone(error.__cause__)
            self.assertEqual(store.calls, [])

    def test_cas_put_failure_or_wrong_identity_never_reads(self):
        for result in (Digest("sha256", b"0" * 32), "not-digest", None):
            store = Store()
            store.put = mock.Mock(return_value=result)
            store.get = mock.Mock(side_effect=AssertionError("get must not run"))
            self.check_error("cas_identity", cas=store)
            store.get.assert_not_called()
        store = Store()
        cause = OSError("write unavailable")
        store.put = mock.Mock(side_effect=cause)
        error, _, _ = self.check_error("cas_failure", cas=store)
        self.assertIs(error.__cause__, cause)

    def test_cas_get_failure_and_readback_type_size_content(self):
        store = Store()
        cause = KeyError("object lost after put")
        store.get = mock.Mock(side_effect=cause)
        error, _, _ = self.check_error("cas_failure", cas=store)
        self.assertIs(error.__cause__, cause)
        for value in (bytearray(b"product"), b"", b"PRODUCt"):
            with self.subTest(value=value):
                store.get = mock.Mock(return_value=value)
                self.check_error("readback_mismatch", cas=store)

    def test_readback_hash_runs_independently(self):
        calls = []

        def changing_hash(data):
            calls.append(data)
            return sha256(data) if len(calls) == 1 else b"0" * 32

        self.check_error("readback_mismatch", algorithm=HashAlgorithm("sha256", 32, changing_hash))
        self.assertEqual(calls, [b"product", b"product"])

    def test_collision_cannot_substitute_different_readback_bytes(self):
        algorithm = HashAlgorithm("constant", 1, lambda _: b"x")
        row = m.ExpectedOutput("one", 3, algorithm.digest(b"one"))
        store = type("LyingStore", (), {
            "put": lambda _, data: row.digest,
            "get": lambda _, address: b"two",
        })()
        self.check_error("readback_mismatch", [row], Source({"one": b"one"}),
                         store, algorithm)

    def test_readback_hash_exception_retains_provider_cause(self):
        cause = RuntimeError("hash failed on readback")
        hash_call = mock.Mock(side_effect=[sha256(b"product"), cause])
        error, _, _ = self.check_error("readback_mismatch", algorithm=HashAlgorithm(
            "sha256", 32, hash_call))
        self.assertIs(error.__cause__.__cause__, cause)

    def test_exact_budgets_admit_utf8_name_and_payload(self):
        source, store = Source({"é": b"ab"}), Store()
        result = m.store_outputs([expected("é", b"ab")], source, store,
                                 ALGORITHM, m.OutputLimits(1, 2, 2, 2))
        self.assertEqual(result, (m.StoredOutput("é", 2, ALGORITHM.digest(b"ab")),))

    def test_corrupt_existing_object_is_not_replaced(self):
        class CorruptBackend:
            def read(self, address):
                return b"corrupt"

            def put_if_absent(self, address, data):
                return b"corrupt"

        cas = VerifiedCAS(CorruptBackend(), ALGORITHM)
        error, _, _ = self.check_error("cas_failure", cas=cas)
        self.assertIsNotNone(error.__cause__)

    def test_partial_failure_leaves_only_unreferenced_objects(self):
        store = Store()
        source = Source({"a": b"first"})
        error, _, _ = self.check_error("source_missing", [expected("z", b"last"),
                                                       expected("a", b"first")], source, store)
        self.assertEqual(error.name, "z")
        self.assertEqual(store.cas.get(ALGORITHM.digest(b"first")), b"first")
        self.assertEqual([call[0] for call in store.calls], ["put", "get"])

    def test_consumer_filelike_source_and_backend_with_host_io_denied(self):
        # Trusted imports and module loading precede denial. The consumer's
        # provider uses BytesIO; no path/FD or native filesystem module is needed.
        program = '''
import builtins, hashlib, io, os, sys
from unittest import mock
sys.path[:0] = [CI, CAS_SRC]
import output_results as m
from coding_adventures_content_addressable_storage import HashAlgorithm, VerifiedCAS
assert not any(n.endswith((".filesystem", "._legacy")) for n in sys.modules)
class Files:
    def __init__(self): self.items = {}
    def read(self, address):
        value = self.items[address]
        value.seek(0)
        return value.read()
    def put_if_absent(self, address, data):
        if address not in self.items: self.items[address] = io.BytesIO(data)
        return self.read(address)
class Source:
    def __init__(self): self.stream = io.BytesIO(b"browser bytes")
    def read(self, name, max_bytes):
        assert name == "opaque/../name"
        self.stream.seek(0)
        return self.stream.read(max_bytes + 1)
algorithm = HashAlgorithm("sha256", 32, lambda b: hashlib.sha256(b).digest())
files = Files()
cas = VerifiedCAS(files, algorithm)
row = m.ExpectedOutput("opaque/../name", 13, algorithm.digest(b"browser bytes"))
denied = []
def deny(*a, **kw):
    denied.append(True)
    raise AssertionError("ambient host I/O attempted")
original_import = builtins.__import__
def guarded_import(name, *args, **kwargs):
    if name.startswith(("pathlib", "subprocess", "socket")) or name.endswith(("filesystem", "_legacy")):
        deny()
    return original_import(name, *args, **kwargs)
with mock.patch.object(builtins, "open", deny), mock.patch.object(io, "open", deny), mock.patch.object(builtins, "input", deny), mock.patch.object(builtins, "__import__", guarded_import):
    with mock.patch.multiple(os, **{name: deny for name in ("open", "read", "write", "stat", "lstat", "listdir", "scandir", "mkdir", "unlink", "getenv", "system")}):
        for control in (lambda: builtins.open("denial-control"), lambda: io.open("denial-control"), lambda: os.open("denial-control", 0)):
            try: control()
            except AssertionError: pass
            else: raise AssertionError("denial guard was not live")
        assert len(denied) == 3
        denied.clear()
        result = m.store_outputs([row], Source(), cas, algorithm, m.OutputLimits(1, 100, 100, 100))
        assert result[0].digest == row.digest
        assert cas.get(row.digest) == b"browser bytes"
        assert m.store_outputs([row], Source(), cas, algorithm, m.OutputLimits(1, 100, 100, 100)) == result
        assert len(files.items) == 1
assert denied == []
'''
        program = "CI = " + repr(str(CI)) + "\nCAS_SRC = " + repr(str(CAS_SRC)) + "\n" + program
        result = subprocess.run([sys.executable, "-I", "-S", "-c", program],
                                capture_output=True, text=True, timeout=20)
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()
