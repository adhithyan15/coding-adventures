"""Owned in-memory source/replay collaborators; no model or corpus."""

import json
import struct
import unittest
from copy import deepcopy
from dataclasses import dataclass, replace
from hashlib import sha256

from medical_evidence_codec import ATTRIBUTES, HEADER, REASONS, Codec, Cursor, note_identity, wire

EXPERTS = ("alpha", "beta")


@dataclass(frozen=True)
class Window:
    start: int
    end: int
    eligible: bool = True


@dataclass(frozen=True)
class Target:
    text: str
    window: Window
    labels: tuple = (True, True)
    facts: tuple = (1, 1)
    experts: tuple = EXPERTS


@dataclass(frozen=True)
class Note:
    raw: bytes
    targets: tuple
    role: str = "engineering"
    id: str = "one"
    complete: tuple = EXPERTS
    stratum: str = "fixture"

    def record(self):
        return json.loads(self.raw)


def replay(note, metadata, traces):
    source = note.record()["text"].encode()
    routes, diagnostics = [], []
    for index, route in enumerate(metadata["routes"]):
        local = source[route["start"] : route["end"]]
        restored = dict(route, withheld=[])
        for expert in route["selected"]:
            frames, scores, withheld = traces[index, expert]
            checked, confidence = [], []
            for frame, score in zip(frames, scores, strict=True):
                left = -1
                for _ in range(frame["occurrence"] + 1):
                    left = local.find(frame["quote"].encode(), left + 1)
                span = dict(
                    start=left,
                    end=left + len(frame["quote"].encode()),
                    quote=frame["quote"],
                    snapshot=sha256(local).hexdigest(),
                )
                checked.append(dict(frame, span=span))
                confidence.append(
                    dict(
                        span=span, quote=frame["quote"], occurrence=frame["occurrence"], score=score
                    )
                )
            diagnostics.append(
                dict(
                    expert=expert,
                    window=[route["start"], route["end"]],
                    neural=dict(items=checked),
                    confidence=confidence,
                    outside_scope=[],
                    grounding_audit={"engineering": True},
                )
            )
            restored["withheld"].append(dict(expert=expert, entries=withheld))
        routes.append(restored)
    return dict(routes=routes, cache=metadata["cache"], unfiltered_diagnostics=diagnostics)


class Fixture:
    def __init__(self, text="µabcdef", *, eligible=True):
        self.source = text.encode()
        self.note = Note(
            wire({"text": text}), (Target(text, Window(0, len(self.source), eligible)),)
        )
        self.vocab = {e: {a: ["label"] for a in ATTRIBUTES} for e in EXPERTS}
        self.metadata = dict(
            cache=dict(
                successful_loads=1, cache_hits=0, evictions=0, verified_bytes=5, resident="alpha"
            ),
            routes=[
                dict(
                    start=0,
                    end=len(self.source),
                    eligible=eligible,
                    selected=list(EXPERTS) if eligible else [],
                    scores={e: 0.5 for e in EXPERTS} if eligible else {},
                )
            ],
        )
        frame = {**{a: "label" for a in ATTRIBUTES}, "quote": text[0], "occurrence": 0}
        withheld = [
            dict(start=2 + j, end=3 + j, confidence=0.01 * j, reason=r)
            for j, r in enumerate(REASONS)
        ]
        self.traces = (
            {(0, e): ([frame], [1 if e == "alpha" else -0.0], withheld) for e in EXPERTS}
            if eligible
            else {}
        )

    def codec(self, **changes):
        values = dict(
            binding="a" * 64,
            experts=EXPERTS,
            vocabularies=self.vocab,
            note_pins=((sha256(self.note.raw).hexdigest(), note_identity(self.note)),),
            index_note=lambda note: 0,
            read_note=lambda index: self.note,
            rebuild=replay,
        )
        values.update(changes)
        return Codec(**values)

    def record(self):
        arm = replay(self.note, self.metadata, self.traces)
        return deepcopy(dict(role=self.note.role, id=self.note.id, parent=arm, candidate=arm))


class Roundtrip(unittest.TestCase):
    def setUp(self):
        self.f = Fixture()
        self.codec = self.f.codec()
        self.raw = wire(self.f.record())
        self.packed = self.codec.encode(self.raw, self.f.note)

    def test_exact_types_reasons_and_alternate_grants(self):
        self.assertEqual(self.codec.decode(self.packed), self.raw)
        self.assertEqual(
            self.codec.encode(self.codec.decode(self.packed), self.f.note), self.packed
        )
        for reason in REASONS:
            self.assertIn(reason.encode(), self.raw)
        blocked = Fixture(eligible=False)
        codec = blocked.codec()
        raw = wire(blocked.record())
        self.assertEqual(codec.decode(codec.encode(raw, blocked.note)), raw)

    def test_source_boundaries_before_replay(self):
        events = []
        codec = self.f.codec(read_note=lambda index: events.append(index))
        for index in (-1, True, 1, "0"):
            with self.subTest(index=index), self.assertRaises(ValueError):
                codec._note(index, bytes.fromhex("a" * 64))
        with self.assertRaises(ValueError):
            codec._note(0, bytes.fromhex("b" * 64))
        self.assertEqual(events, [])
        for note in (replace(self.f.note, raw=b"{}"), replace(self.f.note, stratum="changed")):
            with self.assertRaises(ValueError):
                self.f.codec(read_note=lambda index: note).decode(self.packed)

    def test_constructor_and_input_copy(self):
        for changes in (
            dict(binding="bad"),
            dict(experts=("a", "a")),
            dict(experts=("a",)),
            dict(experts=("", "b")),
            dict(vocabularies={}),
            dict(note_pins=()),
            dict(note_pins=(("bad", "bad"),)),
            dict(index_note=None),
        ):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                self.f.codec(**changes)
        for vocab in (
            {e: {} for e in EXPERTS},
            {e: {a: [] for a in ATTRIBUTES} for e in EXPERTS},
            {e: {a: ["x", "x"] for a in ATTRIBUTES} for e in EXPERTS},
        ):
            with self.assertRaises(ValueError):
                self.f.codec(vocabularies=vocab)
        self.f.vocab["alpha"]["value"][0] = "mutated"
        self.assertEqual(self.codec.decode(self.packed), self.raw)

    def test_cursor_and_binary_corruption(self):
        for raw in (
            b"",
            b"\x02" + struct.pack(">d", 0.5),
            b"\x00" + struct.pack(">d", 0.5),
            b"\x01" + struct.pack(">d", float("inf")),
        ):
            with self.assertRaises(ValueError):
                Cursor(raw).score()
        with self.assertRaises(ValueError):
            Cursor(b"x").take(-1)
        for bad in (
            b"",
            self.packed[:-1],
            self.packed + b"x",
            self.packed[:4] + b"\0" * 32 + self.packed[36:],
        ):
            with self.assertRaises(ValueError):
                self.codec.decode(bad)
        for offset, octet in (
            (HEADER.size + 32, 255),
            (HEADER.size + 33, 255),
            (HEADER.size + 56, 255),
        ):
            bad = self.packed[:offset] + bytes([octet]) + self.packed[offset + 1 :]
            with self.assertRaises(ValueError):
                self.codec.decode(bad)
        with self.assertRaises(ValueError):
            self.codec._attributes("alpha", b"\xff")

    def test_complete_diagnostic_equality(self):
        value = self.f.record()
        value["parent"]["unfiltered_diagnostics"][0]["grounding_audit"]["unexpected"] = [1]
        with self.assertRaises(ValueError):
            self.codec.encode(wire(value), self.f.note)

    def test_negative_controls_are_independent_and_reach_specific_guards(self):
        old = self.f.record()
        old["parent"]["cache"].pop("resident")
        self.assertIn("resident", self.f.record()["parent"]["cache"])
        value = self.f.record()
        value["parent"]["routes"][0]["end"] = 0
        for entry in value["parent"]["unfiltered_diagnostics"]:
            entry["window"][1] = 0
        with self.assertRaisesRegex(ValueError, "actual original window"):
            self.codec.encode(wire(value), self.f.note)
        blocked = Fixture(eligible=False)
        value = blocked.record()
        value["parent"]["routes"][0]["scores"] = {"alpha": 0.5}
        with self.assertRaisesRegex(ValueError, "blocked window"):
            blocked.codec().encode(wire(value), blocked.note)
        oversized = Fixture("a" * 129)
        with self.assertRaisesRegex(ValueError, "eligible context"):
            oversized.codec().encode(wire(oversized.record()), oversized.note)
        too_many = replace(self.f.note, targets=self.f.note.targets * 513)
        with self.assertRaisesRegex(ValueError, "source target bound"):
            self.f.codec(read_note=lambda i: too_many)._note(0, sha256(too_many.raw).digest())
        with self.assertRaisesRegex(ValueError, "note index mapping"):
            self.codec.encode(self.raw, replace(self.f.note, stratum="other"))

    def test_binary_counts_withheld_and_context_bounds(self):
        counts = HEADER.size + 33 + 1 + 18
        bad = self.packed[:counts] + struct.pack(">H", 65535) + self.packed[counts + 2 :]
        with self.assertRaisesRegex(ValueError, "character-count"):
            self.codec.decode(bad)
        reason = counts + 4 + 12 + 2
        bad = self.packed[:reason] + b"\xff" + self.packed[reason + 1 :]
        with self.assertRaisesRegex(ValueError, "withheld span/reason"):
            self.codec.decode(bad)
        note = replace(
            self.f.note, raw=wire({"text": "a" * 129}), targets=(Target("a" * 129, Window(0, 129)),)
        )
        codec = self.f.codec(
            read_note=lambda i: note,
            note_pins=((sha256(note.raw).hexdigest(), note_identity(note)),),
        )
        header = list(HEADER.unpack(self.packed[: HEADER.size]))
        header[3] = sha256(note.raw).digest()
        bad = HEADER.pack(*header) + self.packed[HEADER.size :]
        with self.assertRaisesRegex(ValueError, "eligible local source"):
            codec.decode(bad)

    def test_joint_span_and_utf8_guards_precede_all_replay(self):
        f = Fixture()
        second = {**{a: "label" for a in ATTRIBUTES}, "quote": "a", "occurrence": 0}
        for expert in EXPERTS:
            frames, scores, omitted = f.traces[0, expert]
            frames.append(second)
            scores.append(0.7)
            for j, item in enumerate(omitted):
                item.update(start=3 + j, end=4 + j)
        raw = wire(f.record())
        encoded = f.codec().encode(raw, f.note)
        arm_bytes = 33 + 19 + 2 * (4 + 24 + 60)
        for arm in ("parent", "candidate"):
            base = HEADER.size + (arm_bytes if arm == "candidate" else 0) + 33 + 19 + 4
            for family, relative, bounds in (
                ("accepted/accepted", 12, (0, 2)),
                ("accepted/withheld", 24, (0, 2)),
                ("withheld/withheld", 36, (3, 4)),
                ("withheld/startUTF8", 24, (1, 2)),
                ("withheld/endUTF8", 24, (0, 1)),
                ("accepted/startUTF8", 12, (1, 2)),
                ("accepted/endUTF8", 12, (0, 1)),
            ):
                bad = encoded[: base + relative] + bytes(bounds) + encoded[base + relative + 2 :]
                if "/" in family and "UTF8" not in family:
                    altered = deepcopy(f.traces)
                    frames, scores, omitted = altered[0, EXPERTS[0]]
                    if family == "accepted/accepted":
                        frames[1] = dict(frames[0])
                    else:
                        which = 1 if family == "withheld/withheld" else 0
                        omitted[which].update(start=bounds[0], end=bounds[1])
                    record = f.record()
                    record[arm] = replay(f.note, f.metadata, altered)
                    expected = wire(record)
                    header = list(HEADER.unpack(bad[: HEADER.size]))
                    header[2], header[4] = sha256(expected).digest(), len(expected)
                    bad = HEADER.pack(*header) + bad[HEADER.size :]
                calls = []

                def guarded(note, metadata, traces):
                    calls.append(1)
                    return replay(note, metadata, traces)

                with (
                    self.subTest(arm=arm, family=family),
                    self.assertRaises((ValueError, UnicodeError)),
                ):
                    f.codec(rebuild=guarded).decode(bad)
                self.assertEqual(calls, [])

    def test_original_validation_failures(self):
        mutations = [
            lambda x: x["parent"]["cache"].pop("resident"),
            lambda x: x["parent"]["cache"].update(verified_bytes=True),
            lambda x: x["parent"]["routes"].clear(),
            lambda x: x["parent"]["unfiltered_diagnostics"].append(
                x["parent"]["unfiltered_diagnostics"][0]
            ),
            lambda x: x["parent"]["routes"][0].update(end=0),
            lambda x: x["parent"]["routes"][0].update(selected=["beta", "alpha"]),
            lambda x: x["parent"]["routes"][0]["scores"].pop("alpha"),
            lambda x: x["parent"]["unfiltered_diagnostics"][0]["confidence"].clear(),
            lambda x: x["parent"]["routes"][0]["withheld"].clear(),
            lambda x: x["parent"]["routes"][0]["withheld"][0]["entries"][0].update(start=0),
            lambda x: x["parent"]["unfiltered_diagnostics"][0]["confidence"][0].update(
                occurrence=1
            ),
            lambda x: x["parent"]["unfiltered_diagnostics"][0]["confidence"][0].update(score=2),
        ]
        for mutate in mutations:
            value = self.f.record()
            mutate(value)
            with self.subTest(mutation=mutate), self.assertRaises(ValueError):
                self.codec.encode(wire(value), self.f.note)
        for raw in (b"", b" {}\n", "text"):
            with self.assertRaises(ValueError):
                self.codec.encode(raw, self.f.note)


if __name__ == "__main__":
    unittest.main()
