"""Memory/remote-like contract controls, never durable cloud proof."""

import unittest
from contextlib import contextmanager

from medical_final_evidence import MAX_BODY, NAMES, Journal, Part, describe


class Memory:
    def __init__(self, fault=None):
        self.fault, self.objects, self.pending = fault, {}, []
        self.calls, self.closed, self.chunks = 0, 0, []

    def claim(self, raw):
        self.calls += 1
        if self.objects:
            raise FileExistsError("used")
        self.objects["FINAL_STARTED.json"] = raw
        if self.fault == "claim":
            raise OSError("lost response")
        return None if self.fault == "claim-receipt" else describe("FINAL_STARTED.json", raw)

    @contextmanager
    def stage(self, part):
        self.calls += 1
        pending = bytearray()
        self.pending.append(pending)
        owner = self
        if self.fault == "open":
            raise OSError("staging failed")

        class Upload:
            def write(self, chunk):
                owner.chunks.append(len(chunk))
                pending.extend(chunk)
                if owner.fault == "suppress-interrupt":
                    raise KeyboardInterrupt("cancelled staged write")
                if owner.fault in ("write", "suppress-write"):
                    raise OSError("partial")

            def commit(self):
                if part.name in owner.objects:
                    raise FileExistsError("no overwrite")
                owner.objects[part.name] = bytes(pending)
                if owner.fault in ("commit", "suppress-commit"):
                    raise OSError("lost commit response")
                return (
                    None
                    if owner.fault in ("receipt", "suppress-receipt")
                    else describe(part.name, bytes(pending))
                )

        try:
            yield Upload()
        except BaseException:
            if not self.fault or not self.fault.startswith("suppress-"):
                raise
        finally:
            self.closed += 1
            if self.fault == "exit":
                raise OSError("exit failed")


class EvidenceTests(unittest.TestCase):
    def test_suppressed_write_commit_receipt_or_cancellation_stays_blocked(self):
        for fault in (
            "suppress-write",
            "suppress-commit",
            "suppress-receipt",
            "suppress-interrupt",
        ):
            with self.subTest(fault=fault):
                store = Memory(fault)
                journal = Journal(store)
                journal.begin(b"claim")
                with self.assertRaisesRegex(ValueError, "suppressed"):
                    journal.write("RESULT.json", b"partial")
                self.assertEqual((journal.phase, store.closed), ("blocked", 1))
                calls = store.calls
                with self.assertRaises(ValueError):
                    journal.write("FAILURE.json", b"retry")
                with self.assertRaises(ValueError):
                    journal.begin(b"retry")
                self.assertEqual(store.calls, calls)

    def test_complete_chunked_transactions_independent_scopes(self):
        a, b = Memory(), Memory()
        x, y = Journal(a), Journal(b)
        self.assertEqual(x.phase, "new")
        x.begin(b"A")
        y.begin(b"B")
        raw = b"abc" * 50000
        self.assertEqual(x.write("RESULT.json", raw), describe("RESULT.json", raw))
        self.assertEqual(a.objects["RESULT.json"], raw)
        self.assertNotIn("RESULT.json", b.objects)
        self.assertEqual(a.chunks, [65536, 65536, 18928])
        self.assertEqual(a.closed, 1)
        for name in NAMES - {"RESULT.json"}:
            x.write(name, b"{}")
        for operation in (lambda: x.begin(b"again"), lambda: x.write("RESULT.json", b"replace")):
            with self.assertRaises(ValueError):
                operation()

    def test_unknown_outcome_blocks_before_any_retry(self):
        for fault in ("claim", "claim-receipt", "open", "write", "commit", "receipt", "exit"):
            with self.subTest(fault=fault):
                store = Memory(fault)
                j = Journal(store)
                with self.assertRaises((OSError, ValueError)):
                    j.begin(b"A")
                    j.write("RESULT.json", b"body")
                self.assertEqual(j.phase, "blocked")
                calls = store.calls
                with self.assertRaises(ValueError):
                    j.begin(b"retry")
                with self.assertRaises(ValueError):
                    j.write("FAILURE.json", b"retry")
                self.assertEqual(store.calls, calls)
                if fault in ("write", "commit", "receipt", "exit"):
                    self.assertEqual(store.closed, 1)
                    self.assertEqual(store.pending[0], b"body")

    def test_existing_store_or_body_cannot_be_overwritten(self):
        store = Memory()
        store.claim(b"original")
        j = Journal(store)
        with self.assertRaises(FileExistsError):
            j.begin(b"replace")
        self.assertEqual(store.objects["FINAL_STARTED.json"], b"original")
        store = Memory()
        j = Journal(store)
        j.begin(b"claim")
        store.objects["RESULT.json"] = b"original"
        with self.assertRaises(FileExistsError):
            j.write("RESULT.json", b"replace")
        self.assertEqual(store.objects["RESULT.json"], b"original")
        self.assertEqual(j.phase, "blocked")

    def test_invalid_authority_names_receipts_and_budgets_before_effects(self):
        for value in (None, object()):
            with self.assertRaises(ValueError):
                Journal(value)
        for args in [
            ("RESULT.json", "0" * 64, True),
            ("../escape", "0" * 64, 1),
            ("RESULT.json", "g" * 64, 1),
            ("RESULT.json", "0", 1),
            ("RESULT.json", "0" * 64, 0),
            ("RESULT.json", "0" * 64, MAX_BODY + 1),
            ("FINAL_STARTED.json", "0" * 64, 65537),
            (None, "0" * 64, 1),
        ]:
            with self.assertRaises(ValueError):
                Part(*args)
        for raw in (b"", bytearray(b"x"), "x", b"x" * 65537):
            with self.assertRaises(ValueError):
                describe("FINAL_STARTED.json", raw)
        store = Memory()
        j = Journal(store)
        with self.assertRaises(ValueError):
            j.write("RESULT.json", b"x")
        with self.assertRaises(ValueError):
            j.begin(b"")
        self.assertEqual((j.phase, store.calls), ("new", 0))
        j.begin(b"x")
        for name in ("../escape", "FINAL_STARTED.json", None):
            with self.assertRaises(ValueError):
                j.write(name, b"x")
        self.assertEqual(store.calls, 1)


if __name__ == "__main__":
    unittest.main()
