"""Real archive budgets over harmless original bytes; no imported-state changes.

Large expanded padding is compressed in owned chunks. Every named refusal is
checked at its intended stage; tighter grammar limits are explicitly separate
from the size policy. These controls neither extract nor execute a member.
"""

from __future__ import annotations

import hashlib
import io
import sys
import tarfile
import tempfile
import unittest
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import release_gate as gate

ROOT = "demo-0.1.0"


def header(name, size=0, kind=tarfile.REGTYPE, format=tarfile.GNU_FORMAT):
    info = tarfile.TarInfo(name)
    info.size, info.type, info.mode = size, kind, 0o644
    return info.tobuf(format=format, encoding="utf-8", errors="strict")


def gzip_chunks(chunks):
    compressor = zlib.compressobj(level=9, wbits=31)
    out = bytearray()
    for chunk in chunks:
        out.extend(compressor.compress(chunk))
    out.extend(compressor.flush())
    return bytes(out)


def zero_chunks(length):
    block = bytes(65536)
    while length >= len(block):
        yield block
        length -= len(block)
    if length:
        yield bytes(length)


def members(rows, format=tarfile.GNU_FORMAT):
    for name, size in rows:
        yield header(name, size, format=format)
        yield from zero_chunks(size + (-size) % 512)
    yield bytes(1024)


class ArchiveBudgetTests(unittest.TestCase):
    def setUp(self):
        fixture = tempfile.TemporaryDirectory()
        self.addCleanup(fixture.cleanup)
        self.path = Path(fixture.name) / (ROOT + ".crate")

    def inspect(self, raw):
        self.path.write_bytes(raw)
        return gate.inspect_artifact(self.path, expected_root=ROOT)

    def refuse(self, raw, reason):
        with self.assertRaisesRegex(gate.GateError, reason) as caught:
            self.inspect(raw)
        self.assertEqual(caught.exception.code, "ARTIFACT")

    def test_member_eight_mib_and_one_more_byte(self):
        raw = gzip_chunks(members([(ROOT + "/member", 8388608)]))
        result = self.inspect(raw)
        self.assertEqual(len(result.members["member"]), 8388608)
        self.assertEqual((result.length, result.sha256), (len(raw), hashlib.sha256(raw).hexdigest()))
        self.refuse(gzip_chunks(members([(ROOT + "/member", 8388609)])), "archive payload budget exceeded")

    def test_payload_sixty_four_mib_and_one_more_without_oversized_members(self):
        rows = [(ROOT + f"/m{i}", 8388608) for i in range(8)]
        result = self.inspect(gzip_chunks(members(rows)))
        self.assertEqual(len(result.members), 8)
        self.assertEqual(sum(map(len, result.members.values())), 67108864)
        del result
        self.refuse(gzip_chunks(members(rows + [(ROOT + "/extra", 1)])), "archive payload budget exceeded")

    def test_twenty_thousand_headers_include_long_name_metadata(self):
        def rows(count):
            yield from ((ROOT + f"/f{i:05d}", 0) for i in range(count))
            # GNU emits a metadata header plus the actual member header.
            yield ROOT + "/" + "z" * 120, 0
        result = self.inspect(gzip_chunks(members(rows(19998))))
        self.assertEqual(len(result.members), 19999)
        self.refuse(gzip_chunks(members(rows(19999))), "too many archive headers")

    def test_expanded_128_mib_and_one_more_zero_padding_byte(self):
        def chunks(size):
            yield header(ROOT + "/empty")
            yield from zero_chunks(size - 512)
        raw = gzip_chunks(chunks(134217728))
        self.assertEqual(self.inspect(raw).members, {"empty": b""})
        self.refuse(gzip_chunks(chunks(134217729)), "archive byte budget exceeded")

    def test_pax_sixty_four_kib_reaches_schema_and_next_byte_stops_before_body(self):
        # A schema-valid PAX document is tighter than the general body cap.
        # The at-cap original reaches key admission; it is NOT a valid max
        # schema. The one-over header omits a body, proving pre-read refusal.
        body = b"65536 unknown=" + b"x" * 65521 + b"\n"
        self.assertEqual(len(body), 65536)
        raw = gzip_chunks([header("PaxHeader", len(body), tarfile.XHDTYPE), body, bytes(1024)])
        self.refuse(raw, "duplicate or unsupported PAX attribute")
        self.refuse(gzip_chunks([header("PaxHeader", 65537, tarfile.XHDTYPE)]), "conflicting or oversized PAX header")

    def test_path_depth_and_utf8_byte_count_at_real_caps(self):
        at_depth = ROOT + "/" + "/".join(["d"] * 30 + ["f"])
        self.assertEqual(len(at_depth.split("/")), 32)
        self.assertEqual(len(self.inspect(gzip_chunks(members([(at_depth, 0)]))).members), 1)
        self.refuse(gzip_chunks(members([(at_depth + "/x", 0)])), "noncanonical archive path or unexpected root")
        components = ["é" * 127 + "a"] * 3 + ["é" * 122 + "x"]
        at_bytes = ROOT + "/" + "/".join(components)
        self.assertEqual(len(at_bytes.encode("utf-8")), 1024)
        self.assertEqual(len(self.inspect(gzip_chunks(members([(at_bytes, 0)], tarfile.PAX_FORMAT))).members), 1)
        self.refuse(gzip_chunks(members([(at_bytes + "x", 0)], tarfile.PAX_FORMAT)), "archive path exceeds its byte limit")

    def test_path_index_forty_thousand_nodes_and_one_more(self):
        def chunks(extra):
            # Root plus19999 distinct directory/file pairs gives39999 nodes.
            for index in range(19999):
                yield header(ROOT + f"/d{index:05d}/f")
            # A directory adds one node at cap, or two nodes one-over. Both
            # variants still have exactly20000 headers, avoiding that guard.
            yield header(ROOT + extra, kind=tarfile.DIRTYPE)
            yield bytes(1024)
        self.assertEqual(len(self.inspect(gzip_chunks(chunks("/extra"))).members), 19999)
        over = gzip_chunks(chunks("/extra/child"))
        self.refuse(over, "archive path-index budget exceeded")

    def test_path_metadata_brackets_real_sixteen_mib_before_other_limits(self):
        # Each unique first component begins a fresh31-node chain. Its total
        # prefix-byte charge is sum(10+31*j,j=1..31)=15686; shared root10 once.
        # GNU metadata doubles headers but remains far below20000; nodes stay
        # below40000. This brackets the real metadata ceiling, not max-schema.
        count = (16777216 - 10) // 15686
        self.assertLess(10 + count * 15686, 16777216)
        self.assertGreater(10 + (count + 1) * 15686, 16777216)
        self.assertLess(1 + 31 * (count + 1), 40000)
        def rows(size):
            for index in range(size):
                components = [f"{index:05d}" + "a" * 25] + ["d" * 30] * 29 + ["f" * 30]
                yield ROOT + "/" + "/".join(components), 0
        self.assertEqual(len(self.inspect(gzip_chunks(members(rows(count)))).members), count)
        self.refuse(gzip_chunks(members(rows(count + 1))), "archive path-index budget exceeded")

    def test_compressed_one_over_is_refused_before_invalid_gzip_read(self):
        # A caller-owned sparse inert file supplies the original descriptor
        # size; no claim that its at-cap invalid contents would be accepted.
        raw = gzip_chunks(members([(ROOT + "/positive", 1)]))
        self.assertEqual(self.inspect(raw).members, {"positive": b"\0"})
        with self.path.open("r+b") as stream:
            stream.truncate(67108865)
        with self.assertRaisesRegex(gate.GateError, "compressed artifact exceeds its byte limit"):
            gate.inspect_artifact(self.path, expected_root=ROOT)

    def test_budget_preallocation_and_actual_hundred_thousand_read_operations(self):
        class Reader:
            def __init__(self):
                self.calls, self.requested = 0, None
            def read(self, size):
                self.calls += 1
                self.requested = size
                return b""
        reader = Reader()
        budget = gate._ArtifactBudget(reader, 67108864)
        self.assertEqual(budget.read(10**9), b"")
        self.assertEqual(reader.requested, 67108865)
        reader = Reader()
        budget = gate._ArtifactBudget(reader, 67108864)
        for _ in range(100000):
            self.assertEqual(budget.read(0), b"")
        self.assertEqual(reader.calls, 100000)
        with self.assertRaisesRegex(gate.GateError, "archive read-operation budget exceeded"):
            budget.read(0)
        self.assertEqual(reader.calls, 100000)
        # Actual byte consumption also enforces the real helper ceiling.
        budget = gate._ArtifactBudget(io.BytesIO(b"x" * 67108865), 67108864)
        self.assertEqual(len(budget.read(67108864)), 67108864)
        with self.assertRaisesRegex(gate.GateError, "archive byte budget exceeded"):
            budget.read(1)


if __name__ == "__main__":
    unittest.main()
