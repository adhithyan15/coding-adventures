"""Plain CSV entry forms; imported cells are data, never formulas or programs.

Templates contain safe unit IDs and empty cells, not article text or suggested
labels. Repeated frame IDs support multiple evidence rows. Keep the original
forms alongside the checked JSON review so conversion is inspectable.
"""
from __future__ import annotations

import csv
import io
import json

from . import contract as c

COVERAGE = ["unit_id", "coverage", "empty_reason", "notes"]
FRAMES = ["unit_id", "frame_id", "kind", "subject", "predicate", "value", "polarity", "certainty", "time",
          "quantity", "unit", "quote", "occurrence"]


def encode(header, rows):
    stream = io.StringIO(newline="")
    writer = csv.writer(stream, lineterminator="\n")
    writer.writerow(header)
    writer.writerows(rows)
    return stream.getvalue().encode()


def templates(unit_ids, assignment, packet_sha):
    identity = c.blank(packet_sha, [], assignment)
    identity.pop("units")
    return {assignment + "/coverage.csv": encode(COVERAGE, [[key, "not_started", "", ""] for key in unit_ids]),
            assignment + "/frames.csv": encode(FRAMES, []), assignment + "/identity.json": c.canonical(identity)}


def decode(raw: bytes, header):
    if len(raw) > 8 * 1024 * 1024:
        raise c.Invalid("worksheet exceeds its byte budget")
    reader = csv.DictReader(io.StringIO(raw.decode("utf-8-sig"), newline=""))
    if reader.fieldnames != header:
        raise c.Invalid("worksheet columns differ from the entry form")
    rows = []
    for row in reader:
        if len(rows) >= 10000 or any(k is None or v is None for k, v in row.items()):
            raise c.Invalid("worksheet row exceeds its shape or count budget")
        rows.append(row)
    return rows


def convert(packet_sha, units, coverage: bytes, frame_rows: bytes, identity: bytes):
    document = json.loads(identity)
    if not isinstance(document, dict) or "units" in document:
        raise c.Invalid("identity form must not supply annotation units")
    rows = {}
    for row in decode(coverage, COVERAGE):
        key = row["unit_id"]
        if key not in units or key in rows:
            raise c.Invalid("unknown or duplicate coverage unit")
        rows[key] = {**row, "frames": []}
    grouped = {}
    for row in decode(frame_rows, FRAMES):
        key, frame_id = row["unit_id"], row["frame_id"]
        if key not in rows or not c.ID.fullmatch(frame_id):
            raise c.Invalid("frame must identify an assigned unit and a frame ID")
        frame = {name: row[name] for name in (c.FIELDS - {"evidence"})}
        for name in ("quantity", "unit"):
            frame[name] = frame[name] or None
        if not row["occurrence"].isascii() or not row["occurrence"].isdecimal():
            raise c.Invalid("occurrence must be an explicit nonnegative integer")
        evidence = {"quote": row["quote"], "occurrence": int(row["occurrence"])}
        group = (key, frame_id)
        if group not in grouped:
            grouped[group] = {**frame, "evidence": []}
            rows[key]["frames"].append(grouped[group])
        elif frame != {name: grouped[group][name] for name in c.FIELDS - {"evidence"}}:
            raise c.Invalid("one frame ID has conflicting clinical attributes")
        grouped[group]["evidence"].append(evidence)
    raw = c.canonical({**document, "units": list(rows.values())})
    c.review(raw, packet_sha, units)
    return raw
