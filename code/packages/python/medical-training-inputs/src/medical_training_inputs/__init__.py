"""Bind TRAIN bytes before numerical encoding, with no ambient host authority.

The caller pins the manifest independently and supplies already-read payloads.
This parser establishes byte correspondence and structural label validity, not
medical truth, independent authoring, split isolation or access confinement.
"""

import json
import math
import re
from dataclasses import dataclass
from hashlib import sha256

_HASH = re.compile("[0-9a-f]{64}")
_NAMES = ("original-train.jsonl", "train.jsonl")
_ATTRS = {"kind", "subject", "predicate", "value", "polarity", "certainty", "time"}


def _object(pairs):
    result = {}
    for name, value in pairs:
        if name in result:
            raise ValueError("duplicate JSON key")
        result[name] = value
    return result


def _constant(value):
    raise ValueError("nonfinite JSON constant")


def _float(value):
    result = float(value)
    if not math.isfinite(result):
        raise ValueError("nonfinite JSON number")
    return result


def _loads(raw):
    try:
        return json.loads(
            raw.decode("utf-8"),
            object_pairs_hook=_object,
            parse_constant=_constant,
            parse_float=_float,
        )
    except (UnicodeError, RecursionError, json.JSONDecodeError) as error:
        raise ValueError("invalid corpus JSON") from error


def _integer(value, low, high):
    return type(value) is int and low <= value <= high


def _row(row, context):
    if (
        type(row) is not dict
        or row.get("split") != "train"
        or type(row.get("id")) is not str
        or not 1 <= len(row["id"]) <= 256
        or type(row.get("text")) is not str
        or type(row.get("items")) is not list
        or len(row["items"]) > 128
    ):
        raise ValueError("invalid TRAIN row")
    try:
        source = row["text"].encode("utf-8")
    except UnicodeError as error:
        raise ValueError("invalid source UTF-8") from error
    if not 1 <= len(source) <= context:
        raise ValueError("source outside model context")
    occupied = bytearray(len(source))
    for item in row["items"]:
        if (
            type(item) is not dict
            or set(item) != _ATTRS | {"start", "end"}
            or any(type(item[k]) is not str or not 1 <= len(item[k]) <= 256 for k in _ATTRS)
            or not _integer(item["start"], 0, len(source) - 1)
            or not _integer(item["end"], item["start"] + 1, len(source))
        ):
            raise ValueError("invalid TRAIN source frame")
        start, end = item["start"], item["end"]
        try:
            source[:start].decode("utf-8")
            source[start:end].decode("utf-8")
        except UnicodeError as error:
            raise ValueError("frame splits a UTF-8 character") from error
        if any(occupied[start:end]):
            raise ValueError("overlapping TRAIN frames")
        occupied[start:end] = b"\1" * (end - start)
    return len(source)


@dataclass(frozen=True)
class BoundTraining:
    """Immutable original JSON lines; each records() call yields new objects."""

    manifest_sha256: str
    payload_sha256: tuple[str, str]
    counts: tuple[int, int]
    maximum_source_bytes: int
    _lines: tuple[bytes, ...]

    def records(self):
        return tuple(_loads(line) for line in self._lines)


def bind_training(manifest_raw, expected_sha256, payloads, *, context=128):
    """Check both exact TRAIN payloads, every row, and each evidence byte span.

    Heldout digests may occur in the manifest but their contents are never
    requested. The application must still check the accepted encoder vocabulary.
    """
    if (
        type(expected_sha256) is not str
        or not _HASH.fullmatch(expected_sha256)
        or type(manifest_raw) is not bytes
        or not 1 <= len(manifest_raw) <= 1048576
        or sha256(manifest_raw).hexdigest() != expected_sha256
        or type(payloads) is not dict
        or len(payloads) != 2
        or set(payloads) != set(_NAMES)
        or not _integer(context, 1, 65536)
    ):
        raise ValueError("invalid manifest pin, payload names or context")
    manifest = _loads(manifest_raw)
    if (
        type(manifest) is not dict
        or manifest.get("format") != "recursive_repair_corpus_v4"
        or manifest.get("frozen_before_gradients") is not True
        or type(manifest.get("counts")) is not dict
        or type(manifest.get("files")) is not dict
        or not _integer(manifest.get("accepted_rehearsal_notes"), 1, 2000000)
        or not _integer(manifest["counts"].get("train"), 1, 2000000)
        or not _integer(manifest.get("combined_training_notes"), 1, 2000000)
        or manifest["combined_training_notes"]
        != manifest["accepted_rehearsal_notes"] + manifest["counts"]["train"]
    ):
        raise ValueError("invalid frozen TRAIN counts or manifest")
    counts = (manifest["accepted_rehearsal_notes"], manifest["counts"]["train"])
    lines, identifiers, maximum, hashes = [], set(), 0, []
    for name, count in zip(_NAMES, counts, strict=True):
        raw, receipt = payloads[name], manifest["files"].get(name)
        if (
            type(raw) is not bytes
            or not 1 <= len(raw) <= 256 * 1024 * 1024
            or type(receipt) is not dict
            or set(receipt) != {"bytes", "sha256"}
            or type(receipt["bytes"]) is not int
            or len(raw) != receipt["bytes"]
            or type(receipt["sha256"]) is not str
            or sha256(raw).hexdigest() != receipt["sha256"]
            or not raw.endswith(b"\n")
        ):
            raise ValueError("TRAIN payload hash, size or final newline differs")
        # Count before splitting: adversarial newlines must not allocate a huge
        # list merely to discover that the independently declared count differs.
        if raw.count(b"\n") != count:
            raise ValueError("TRAIN payload row count differs")
        rows = raw.split(b"\n")
        rows.pop()  # The final newline was checked above; this is its empty tail.
        for line in rows:
            if len(line) > 256 * 1024:
                raise ValueError("TRAIN JSON line byte budget exceeded")
            row = _loads(line)
            maximum = max(maximum, _row(row, context))
            if row["id"] in identifiers:
                raise ValueError("repeated TRAIN identifier")
            identifiers.add(row["id"])
        lines.extend(rows)
        hashes.append(receipt["sha256"])
    return BoundTraining(expected_sha256, tuple(hashes), counts, maximum, tuple(lines))
