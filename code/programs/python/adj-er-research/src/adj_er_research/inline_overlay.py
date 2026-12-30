"""Frozen sentence-open fragment scoring, nested locator repair and gap filling."""

import json
import os
import re
from bisect import bisect_right
from collections import namedtuple
from functools import cache
from hashlib import sha256
from io import BytesIO
from itertools import batched, islice
from math import prod
from stat import S_ISREG
from zipfile import ZIP_STORED, BadZipFile, ZipFile

import numpy as np

from .inline_spans import DIM, Note
from .schema import GROUPS, VALUES

Hit = namedtuple("Hit", ["start", "end", "field", "value", "score"])
LABELS = {
    group: [""] + [f"{field}:{value}" for field in fields for value in VALUES[field]]
    for group, fields in GROUPS.items()
}
LIMIT = 28
KEEP = 5
BATCH_SIZE = 4096
PROFILE_BYTES = 4096
ARCHIVE_BYTES = 256 * 1024
SENTENCE_END = frozenset(("?", "!", "."))
SENTENCE_EDGE = SENTENCE_END | frozenset((":", ";", "—", ","))
SCOPE = tuple(
    re.compile(rx, re.IGNORECASE)
    for rx in (
        r"\b(older|archive\w*|old|history|prior|earlier|remote|previous|resolved|different visit)\b",
        r"\b(visitor|relative|friend|family|partner|companion|child|bystander|neighbor|another patient)\b",
        r"\b(reject\w*|mistak\w*|incorrect|wrong|supersed\w*|invalid|retract\w*|correct\w*|crossed.out)\b",
        r"\b(example|training|practice|sample|conditional|scenario|hypothetical|if|possible later)\b",
        r"\b(today|present|patient|current|now|this visit|on arrival|this encounter|bedside)\b",
    )
)


def contextual_features(note, spans):
    result = np.zeros((len(spans), 23), dtype=np.float32)
    for i, (left, right) in enumerate(spans):
        begin, end = note.char_starts[left], note.char_ends[right]
        low = note.char_starts[max(0, left - 14)]
        high = note.char_ends[min(len(note.words) - 1, right + 8)]
        before, after = note.text[low:begin], note.text[end:high]
        # Attribution cues on either side of the exact byte interval are features.
        # Punctuation inside a paragraph remains visible to the model.
        near_left = re.split(r"(?<=[.!?;])\s+|\n\n+", before.rstrip())[-1]
        near_right = re.split(r"(?<=[.!?;])\s+|\n\n+", after.lstrip())[0]
        previous = note.words[left - 1] if left else ""
        nxt = note.words[right + 1] if right + 1 < len(note.words) else ""
        size = right - left + 1
        result[i] = [
            *(bool(rx.search(near_left)) for rx in SCOPE),
            *(bool(rx.search(near_right)) for rx in SCOPE),
            *(bool(rx.search(note.text[begin:end])) for rx in SCOPE),
            not previous,
            not nxt,
            previous in SENTENCE_EDGE,
            nxt in SENTENCE_END,
            note.words[right] in SENTENCE_END,
            size / LIMIT,
            begin / max(1, len(note.text)),
            end / max(1, len(note.text)),
        ]
    return np.concatenate((note.dense(spans), result), axis=1)


def interval_path(hits, threshold):
    ends = [hit.end for hit in hits]
    best = [0.0]
    chosen = [False] * len(hits)
    previous = []
    for index, hit in enumerate(hits):
        position = bisect_right(ends, hit.start, 0, index)
        previous.append(position)
        total = best[position] + hit.score - threshold
        if hit.score > threshold and total > best[index]:
            best.append(total)
            chosen[index] = True
        else:
            best.append(best[index])
    path = []
    index = len(hits)
    while index:
        index -= 1
        if chosen[index]:
            path.append(index)
            index = previous[index]
    return best[-1], path


def _field_interval_path(hits, threshold):
    """Choose compatible intervals while reserving at most one hit per field."""
    masks = {field: 1 << i for i, field in enumerate(sorted({h.field for h in hits}))}
    if len(masks) == len(hits):
        return interval_path(hits, threshold)[1]

    ends = [hit.end for hit in hits]
    previous = [bisect_right(ends, hit.start, 0, i) for i, hit in enumerate(hits)]

    # Each request retains at most five hits for each of four experts. The
    # mask covers only the fixed evidence fields. It records fields already
    # taken to the right of the prefix under consideration.
    @cache
    def best(length, used):
        if not length:
            return 0.0, ()
        i = length - 1
        hit = hits[i]
        skip = best(i, used)
        bit = masks[hit.field]
        if used & bit:
            return skip
        subtotal, prefix = best(previous[i], used | bit)
        take = subtotal + hit.score - threshold
        return (take, (*prefix, i)) if take > skip[0] else skip

    _, path = best(len(hits), 0)
    best.cache_clear()
    return path


def overlap(left, right):
    return left[0] < right[1] and right[0] < left[1]


def nested(left, right):
    return (left[0] <= right[0] and left[1] >= right[1]) or (
        right[0] <= left[0] and right[1] >= left[1]
    )


def repair(existing, suggestions):
    revised = list(existing)
    for new in suggestions:
        old_indices = [
            i
            for i, old in enumerate(revised)
            if old["field"] == new["field"]
            and old["value"] == new["value"]
            and nested(old["span"], new["span"])
        ]
        if len(old_indices) == 1:
            at = old_indices[0]
            if not any(
                i != at and overlap(new["span"], f["span"])
                for i, f in enumerate(revised)
            ):
                revised[at] = new
    return fill_gaps(revised, suggestions)


def fill_gaps(existing, additions):
    result = list(existing)
    contributed = {fact["field"] for fact in existing}
    for new in additions:
        a, b = new["span"]
        if new["field"] in contributed or any(
            a < old["span"][1] and old["span"][0] < b for old in result
        ):
            continue
        result.append(new)
        contributed.add(new["field"])
    return sorted(result, key=lambda f: (f["field"], f["span"]))


def _unique_keys(items):
    result = dict(items)
    if len(result) != len(items):
        raise ValueError("duplicate inline profile key")
    return result


def _read_limited(path, limit):
    # Reject known special files before opening. Nonblocking open closes the
    # stat/open gap for a replaced FIFO on systems that support named pipes.
    if not S_ISREG(path.stat().st_mode):
        raise ValueError(f"inline file must be regular: {path.name}")
    flags = os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NONBLOCK", 0)
    with os.fdopen(os.open(path, flags), "rb") as stream:
        if not S_ISREG(os.fstat(stream.fileno()).st_mode):
            raise ValueError(f"inline file must be regular: {path.name}")
        data = stream.read(limit + 1)
    if len(data) > limit:
        raise ValueError(f"oversized inline file: {path.name}")
    return data


def load_profile(path):
    """Version 1 specifies one calibrated decoder, with a digest per expert."""
    cfg = json.loads(
        _read_limited(path, PROFILE_BYTES).decode("utf-8"),
        object_pairs_hook=_unique_keys,
    )
    if (
        not isinstance(cfg, dict)
        or set(cfg) != {"version", "threshold", "label_margin", "pages"}
        or type(cfg["version"]) is not int
        or cfg["version"] != 1
        or type(cfg["threshold"]) not in (int, float)
        or cfg["threshold"] != 2.0
        or type(cfg["label_margin"]) not in (int, float)
        or cfg["label_margin"] != 1.0
        or not isinstance(cfg["pages"], dict)
        or set(cfg["pages"]) != {f"{group}.npz" for group in GROUPS}
        or any(
            not isinstance(v, str) or not re.fullmatch(r"[a-f0-9]{64}", v)
            for v in cfg["pages"].values()
        )
    ):
        raise ValueError("invalid frozen inline profile")
    return cfg


def _payload(archive, member, shape):
    # Compare to the canonical frozen NPY 1.0 header without parsing a
    # file-supplied dtype or shape. Every size comes from the local schema.
    header = BytesIO()
    np.lib.format.write_array_header_1_0(
        header, {"descr": "<f4", "fortran_order": False, "shape": shape}
    )
    prefix = header.getvalue()
    size = len(prefix) + 4 * prod(shape)
    if (
        member.compress_type != ZIP_STORED
        or member.flag_bits & 1
        or member.file_size != size
        or member.compress_size != size
    ):
        raise ValueError(f"invalid inline member: {member.filename}")
    with archive.open(member) as stream:
        data = stream.read(size + 1)
    if len(data) != size or not data.startswith(prefix):
        raise ValueError(f"invalid inline array layout: {member.filename}")
    return data[len(prefix) :]


def load_expert(root, group, config):
    """Check the same bytes we decode on each miss. Never cache a partial page."""
    name = f"{group}.npz"
    data = _read_limited(root / "inline-experts" / name, ARCHIVE_BYTES)
    if sha256(data).hexdigest() != config["pages"][name]:
        raise ValueError(f"inline expert digest mismatch: {name}")
    classes = len(LABELS[group])
    shapes = {"w": (DIM + 23, 64), "b": (64,), "u": (64, classes), "c": (classes,)}
    try:
        with ZipFile(BytesIO(data)) as archive:
            members = archive.infolist()
            expected = sorted(f"{key}.npy" for key in shapes)
            if sorted(m.orig_filename for m in members) != expected:
                raise ValueError(f"unexpected inline arrays: {name}")
            payloads = {
                key: _payload(archive, archive.getinfo(f"{key}.npy"), shape)
                for key, shape in shapes.items()
            }
    except (BadZipFile, NotImplementedError) as exc:
        raise ValueError(f"invalid inline archive: {name}") from exc

    arrays = {}
    for key, shape in shapes.items():
        value = np.frombuffer(payloads[key], dtype="<f4").reshape(shape)
        if not np.isfinite(value).all():
            raise ValueError(f"invalid inline array: {name}/{key}")
        arrays[key] = value
    return arrays


class InlineRequest:
    """Reuse short-note features and carry only scalar predictions between pages."""

    def __init__(self, text, config):
        self.config = config
        self.note = Note(text)
        spans = list(islice(self.note.proposals(LIMIT), BATCH_SIZE + 1))
        self.spans = spans if len(spans) <= BATCH_SIZE else None
        self.features = contextual_features(self.note, spans) if self.spans else None
        self.hits = []

    def _batches(self):
        if self.spans is not None:
            if self.spans:
                yield self.spans, self.features
            return
        # Recompute for each resident page instead of retaining all windows.
        for spans in batched(self.note.proposals(LIMIT), BATCH_SIZE):
            yield spans, contextual_features(self.note, spans)

    def _rank_batch(self, group, page, spans, features):
        hidden = np.maximum(features @ page["w"] + page["b"], 0)
        logits = hidden @ page["u"] + page["c"]
        margin = logits[:, 1:].max(axis=1) - logits[:, 0]
        for i in np.argsort(-margin, kind="stable")[:KEEP]:
            values = logits[i]
            first, second = (np.argsort(-values[1:], kind="stable") + 1)[:2]
            field, value = LABELS[group][first].split(":", 1)
            a, b = self.note.byte_span(spans[i])
            yield (
                Hit(a, b, field, value, float(margin[i])),
                float(values[first] - values[second]),
            )

    def score_page(self, group, page):
        best = []
        for spans, features in self._batches():
            best.extend(self._rank_batch(group, page, spans, features))
            # Stable merge keeps earlier proposals first across batch ties.
            best.sort(key=lambda pair: -pair[0].score)
            del best[KEEP:]
            del features
        # Apply the label gap only after global selection, as in the frozen reader.
        self.hits.extend(hit for hit, gap in best if gap >= self.config["label_margin"])

    def combine(self, facts):
        threshold = self.config["threshold"]
        ordered = sorted(self.hits, key=lambda h: (h.end, h.start, h.field, h.value))
        eligible, suggestions = [], []
        for hit in ordered:
            if hit.score <= threshold:
                continue
            item = {
                "field": hit.field,
                "value": hit.value,
                "span": [hit.start, hit.end],
            }
            if item in facts or item not in repair(facts, [item]):
                continue
            eligible.append(hit)
            suggestions.append(item)

        # Singleton repair checks protect incumbent facts. Nonoverlap and
        # one proposal per field let those same changes coexist in the result.
        indices = _field_interval_path(eligible, threshold)
        return repair(facts, [suggestions[i] for i in indices])
