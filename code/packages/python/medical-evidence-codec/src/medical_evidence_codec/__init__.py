"""Source-referenced exact-wire trace frames over injected source and CPU ports.

Think of a frame as a recipe plus a checksum, not an independent source copy.
The consumer preserves the ingredients and supplies a deterministic CPU replay.
A successful encode always bakes that recipe again and compares every original
JSONL byte. A matching score alone can never justify losing a diagnostic.
"""

import json
import math
import struct
from hashlib import sha256

from .ports import Note as Note
from .ports import Replay as Replay
from .ports import SourceReader as SourceReader

ATTRIBUTES = ("kind", "subject", "predicate", "value", "polarity", "certainty", "time")

MAX_WIRE = 8 * 1024 * 1024
MAX_PACKED = 131072
REASONS = (
    "uncertainty requires possible certainty",
    "uncertain assertions must use uncertainty kind",
    "query requires unknown certainty",
    "queries have unknown polarity; assertions require affirmed or denied",
    "below confidence threshold",
)
COUNTERS = ("successful_loads", "cache_hits", "evictions", "verified_bytes")
HEADER = struct.Struct(">4s32s32s32sIH")


def wire(value):
    return (
        json.dumps(
            value, sort_keys=True, separators=(",", ":"), ensure_ascii=False, allow_nan=False
        )
        + "\n"
    ).encode()


def note_identity(note):
    return sha256(
        wire(
            dict(
                role=note.role,
                id=note.id,
                complete=note.complete,
                stratum=note.stratum,
                targets=[
                    [
                        t.text,
                        t.window.start,
                        t.window.end,
                        t.window.eligible,
                        t.labels,
                        t.facts,
                        t.experts,
                    ]
                    for t in note.targets
                ],
            )
        )
    ).hexdigest()


def _score(value):
    if type(value) is int and value in (0, 1):
        return struct.pack(">Bd", 0, value)
    if type(value) is float and math.isfinite(value) and 0 <= value <= 1:
        return struct.pack(">Bd", 1, value)
    raise ValueError("exact finite confidence type required")


class Cursor:
    def __init__(self, raw):
        self.raw, self.at = raw, 0

    def take(self, count):
        if not 0 <= count <= len(self.raw) - self.at:
            raise ValueError("truncated packed evidence")
        value = self.raw[self.at : self.at + count]
        self.at += count
        return value

    def unpack(self, form):
        return struct.unpack(form, self.take(struct.calcsize(form)))

    def score(self):
        tag, value = self.unpack(">Bd")
        if (
            tag not in (0, 1)
            or not math.isfinite(value)
            or not 0 <= value <= 1
            or (tag == 0 and value not in (0.0, 1.0))
        ):
            raise ValueError("packed confidence differs")
        return int(value) if tag == 0 else value


class Codec:
    def __init__(
        self, *, binding, experts, vocabularies, note_pins, index_note, read_note, rebuild
    ):
        self.experts = experts
        if (
            type(experts) is not tuple
            or len(experts) != 2
            or any(type(e) is not str or not 1 <= len(e) <= 64 for e in experts)
            or len(set(experts)) != 2
            or type(binding) is not str
            or len(binding) != 64
            or any(c not in "0123456789abcdef" for c in binding)
            or type(vocabularies) is not dict
            or len(vocabularies) != 2
            or set(vocabularies) != set(self.experts)
            or type(note_pins) is not tuple
            or not 1 <= len(note_pins) <= 20000
            or any(
                type(p) is not tuple
                or len(p) != 2
                or any(
                    type(v) is not str
                    or len(v) != 64
                    or any(c not in "0123456789abcdef" for c in v)
                    for v in p
                )
                for p in note_pins
            )
            or not all(callable(x) for x in (index_note, read_note, rebuild))
        ):
            raise ValueError("exact source epoch and explicit scoped services required")
        self.binding, self.index_note, self.read_note, self.rebuild = (
            binding,
            index_note,
            read_note,
            rebuild,
        )
        self.note_pins = note_pins
        self.note_manifest_sha256 = sha256(wire(note_pins)).hexdigest()
        self.vocabulary, self.width, self.products = {}, {}, {}
        for expert in self.experts:
            heads = vocabularies[expert]
            if type(heads) is not dict or len(heads) != 7 or set(heads) != set(ATTRIBUTES):
                raise ValueError("complete vocabulary required")
            copied = {}
            for name in ATTRIBUTES:
                values = heads[name]
                if (
                    type(values) not in (tuple, list)
                    or not 1 <= len(values) <= 4096
                    or any(type(v) is not str or not 1 <= len(v) <= 128 for v in values)
                    or len(set(values)) != len(values)
                ):
                    raise ValueError("bounded unique vocabulary required")
                copied[name] = tuple(values)
            product = math.prod(len(copied[k]) for k in ATTRIBUTES)
            self.products[expert] = product
            self.width[expert] = max(1, ((product - 1).bit_length() + 7) // 8)
            self.vocabulary[expert] = copied

    # An ordinal grants only one resource. Check its expected hash before calling
    # the provider; then check annotation/window identity before CPU replay.
    def _note(self, index, digest):
        if type(index) is not int or not 0 <= index < len(self.note_pins):
            raise ValueError("closed census ordinal required before source acquisition")
        if digest.hex() != self.note_pins[index][0]:
            raise ValueError("source ordinal/hash correspondence differs before acquisition")
        note = self.read_note(index)
        if (
            type(note.raw) is not bytes
            or not 1 <= len(note.raw) <= 65536
            or sha256(note.raw).digest() != digest
        ):
            raise ValueError("exact immutable source row dependency differs")
        if len(note.targets) > 512:
            raise ValueError("source target bound")
        if note_identity(note) != self.note_pins[index][1]:
            raise ValueError("source ordinal annotation/window identity differs")
        return note

    # Mixed radix is a reversible odometer: each head has its own vocabulary
    # width. No frequency-based code or approximate label mapping is involved.
    def _labels(self, expert, item):
        word, factor = 0, 1
        for name in ATTRIBUTES:
            labels = self.vocabulary[expert][name]
            word += factor * labels.index(item[name])
            factor *= len(labels)
        return word.to_bytes(self.width[expert], "big")

    def _attributes(self, expert, raw):
        word = int.from_bytes(raw, "big")
        if word >= self.products[expert]:
            raise ValueError("packed attribute word differs")
        attributes = {}
        for name in ATTRIBUTES:
            labels = self.vocabulary[expert][name]
            attributes[name] = labels[word % len(labels)]
            word //= len(labels)
        return attributes

    # Every returned frame has already survived a complete independent replay.
    # The original wire checksum and the stored-frame checksum are different jobs.
    def encode(self, raw, note):
        if type(raw) is not bytes or not 1 <= len(raw) <= MAX_WIRE:
            raise ValueError("bounded exact producer wire required")
        record = json.loads(raw)
        if wire(record) != raw:
            raise ValueError("canonical producer wire required")
        index = self.index_note(note)
        digest = sha256(note.raw).digest()
        if self._note(index, digest) != note:
            raise ValueError("note index mapping differs")
        source = note.record()["text"].encode()
        payload = bytearray()
        for arm in ("parent", "candidate"):
            entry = record[arm]
            cache = entry["cache"]
            if (
                type(cache) is not dict
                or len(cache) != 5
                or set(cache) != set((*COUNTERS, "resident"))
            ):
                raise ValueError("exact frozen cache statistics required")
            counters = [cache[k] for k in COUNTERS]
            if any(type(v) is not int or not 0 <= v < 2**64 for v in counters):
                raise ValueError("bounded cache counters required")
            resident = (None, *self.experts).index(cache["resident"])
            payload.extend(struct.pack(">4QB", *counters, resident))
            routes = entry["routes"]
            if len(routes) != len(note.targets):
                raise ValueError("source window population differs")
            diagnostics = {
                (tuple(d["window"]), d["expert"]): d for d in entry["unfiltered_diagnostics"]
            }
            expected = {((r["start"], r["end"]), e) for r in routes for e in r["selected"]}
            if (
                len(diagnostics) != len(entry["unfiltered_diagnostics"])
                or set(diagnostics) != expected
            ):
                raise ValueError("complete exact expert trace population required")
            for route, target in zip(routes, note.targets, strict=True):
                window = target.window
                if (route["start"], route["end"], route["eligible"]) != (
                    window.start,
                    window.end,
                    window.eligible,
                ):
                    raise ValueError("actual original window differs")
                chosen = tuple(route["selected"])
                if chosen != tuple(e for e in self.experts if e in chosen) or (
                    not window.eligible and chosen
                ):
                    raise ValueError("closed ordered selection required")
                payload.append(sum(1 << self.experts.index(e) for e in chosen))
                if window.eligible:
                    if set(route["scores"]) != set(self.experts):
                        raise ValueError("complete routing probabilities required")
                    for expert in self.experts:
                        payload.extend(_score(route["scores"][expert]))
                elif route["scores"]:
                    raise ValueError("blocked window has routing scores")
                local = source[window.start : window.end]
                for expert in chosen:
                    if not 1 <= len(local) <= 128:
                        raise ValueError("eligible context bound")
                    d = diagnostics[((window.start, window.end), expert)]
                    frames, scores = d["neural"]["items"], d["confidence"]
                    if len(frames) != len(scores):
                        raise ValueError("complete original confidence required")
                    omitted = [w["entries"] for w in route["withheld"] if w["expert"] == expert]
                    if len(omitted) != 1:
                        raise ValueError("complete withheld trace required")
                    omitted = omitted[0]
                    spans = sorted(
                        [(f["span"]["start"], f["span"]["end"]) for f in frames]
                        + [(w["start"], w["end"]) for w in omitted]
                    )
                    previous = 0
                    for left, right in spans:
                        if (
                            type(left) is not int
                            or type(right) is not int
                            or not previous <= left < right <= len(local)
                        ):
                            raise ValueError("disjoint original BIO spans required")
                        local[:left].decode()
                        local[left:right].decode()
                        previous = right
                    if len(spans) > len(local.decode()):
                        raise ValueError("UTF8 character count bound")
                    payload.extend(struct.pack(">HH", len(frames), len(omitted)))
                    for item, confidence in zip(frames, scores, strict=True):
                        span = item["span"]
                        if (confidence["span"], confidence["quote"], confidence["occurrence"]) != (
                            span,
                            item["quote"],
                            item["occurrence"],
                        ):
                            raise ValueError("source-linked confidence differs")
                        payload.extend(struct.pack(">BB", span["start"], span["end"]))
                        payload.extend(self._labels(expert, item))
                        payload.extend(_score(confidence["score"]))
                    for item in omitted:
                        payload.extend(
                            struct.pack(
                                ">BBB", item["start"], item["end"], REASONS.index(item["reason"])
                            )
                        )
                        payload.extend(_score(item["confidence"]))
        packed = (
            HEADER.pack(
                b"EVR2", bytes.fromhex(self.binding), sha256(raw).digest(), digest, len(raw), index
            )
            + payload
        )
        if len(packed) > MAX_PACKED or self.decode(packed) != raw:
            raise ValueError("full original evidence replay differs")
        return packed

    def decode(self, packed):
        if type(packed) is not bytes or not HEADER.size <= len(packed) <= MAX_PACKED:
            raise ValueError("bounded packed record required")
        cursor = Cursor(packed)
        magic, binding, digest, row_digest, size, index = cursor.unpack(HEADER.format)
        if magic != b"EVR2" or binding.hex() != self.binding or not 1 <= size <= MAX_WIRE:
            raise ValueError("packed epoch/header differs")
        note = self._note(index, row_digest)
        source = note.record()["text"].encode()
        pending_arms = {}
        for arm in ("parent", "candidate"):
            *counters, resident = cursor.unpack(">4QB")
            if resident > 2:
                raise ValueError("closed cache resident required")
            cache = dict(
                zip(COUNTERS, counters, strict=True), resident=(None, *self.experts)[resident]
            )
            routes, traces = [], {}
            for position, target in enumerate(note.targets):
                window = target.window
                (mask,) = cursor.unpack(">B")
                if mask > 3 or (not window.eligible and mask):
                    raise ValueError("closed dispatch mask required")
                chosen = [e for j, e in enumerate(self.experts) if mask & (1 << j)]
                scores = {e: cursor.score() for e in self.experts} if window.eligible else {}
                routes.append(
                    dict(
                        start=window.start,
                        end=window.end,
                        eligible=window.eligible,
                        selected=chosen,
                        scores=scores,
                    )
                )
                local = source[window.start : window.end]
                for expert in chosen:
                    if not 1 <= len(local) <= 128:
                        raise ValueError("eligible local source bound")
                    nf, nw = cursor.unpack(">HH")
                    if nf + nw > len(local.decode()):
                        raise ValueError("packed character-count bound")
                    frames, confidences, withheld, spans = [], [], [], []
                    for _ in range(nf):
                        left, right = cursor.unpack(">BB")
                        if not 0 <= left < right <= len(local):
                            raise ValueError("packed frame span differs")
                        local[:left].decode()
                        local[:right].decode()
                        spans.append((left, right))
                        quote = local[left:right].decode()
                        occurrence = sum(
                            local[i : i + right - left] == local[left:right] for i in range(left)
                        )
                        frames.append(
                            dict(
                                self._attributes(expert, cursor.take(self.width[expert])),
                                quote=quote,
                                occurrence=occurrence,
                            )
                        )
                        confidences.append(cursor.score())
                    for _ in range(nw):
                        left, right, reason = cursor.unpack(">BBB")
                        if not 0 <= left < right <= len(local) or reason >= len(REASONS):
                            raise ValueError("packed withheld span/reason differs")
                        local[:left].decode()
                        local[:right].decode()
                        spans.append((left, right))
                        withheld.append(
                            dict(
                                start=left,
                                end=right,
                                reason=REASONS[reason],
                                confidence=cursor.score(),
                            )
                        )
                    previous = 0
                    for left, right in sorted(spans):
                        if left < previous:
                            raise ValueError("packed joint BIO spans overlap")
                        previous = right
                    traces[position, expert] = frames, confidences, withheld
            pending_arms[arm] = dict(routes=routes, cache=cache), traces
        if cursor.at != len(packed):
            raise ValueError("trailing packed evidence")
        arms = {
            arm: self.rebuild(note, metadata, traces)
            for arm, (metadata, traces) in pending_arms.items()
        }
        result = wire(dict(role=note.role, id=note.id, **arms))
        if len(result) != size or sha256(result).digest() != digest:
            raise ValueError("entire canonical audit wire differs")
        return result
