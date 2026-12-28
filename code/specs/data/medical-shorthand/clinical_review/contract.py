"""Pure review contracts: exact evidence is checked, clinical meaning is reviewed.

The caller supplies bytes, manifests and reviewer documents. No model, host
service or clinical dictionary participates here. Overlapping and discontinuous
evidence is allowed: the gold format must not inherit a tiny reader's limits.
"""
from __future__ import annotations

import hashlib
import json
import re


class Invalid(ValueError):
    """A record cannot satisfy the declared review/provenance contract."""


def canonical(value) -> bytes:
    return (json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")) + "\n").encode()


def digest(raw: bytes) -> str:
    return hashlib.sha256(raw).hexdigest()


ID = re.compile(r"[a-zA-Z0-9][a-zA-Z0-9_-]{0,79}\Z")
FIELDS = {"kind", "subject", "predicate", "value", "polarity", "certainty", "time", "quantity", "unit", "evidence"}
ATTESTATIONS = {"human_reviewed", "clinical_qualification_confirmed_by_owner", "independent_review", "annotation_rights_granted"}
ENUMS = {"kind": {"fact", "uncertainty", "query"}, "polarity": {"affirmed", "denied", "unknown"},
         "certainty": {"certain", "possible", "unknown"}, "time": {"current", "historical", "planned", "unknown"}}


def text(value, maximum=2000, *, empty=False):
    if not isinstance(value, str) or not (0 if empty else 1) <= len(value.encode()) <= maximum:
        raise Invalid("bounded UTF-8 string required")
    return value


def anchor(source: bytes, quote: str, occurrence: int) -> dict:
    """Count overlapping occurrences, using original UTF-8 bytes throughout."""
    source.decode()
    raw = text(quote, 2500).encode()
    if type(occurrence) is not int or not 0 <= occurrence <= len(source):
        raise Invalid("explicit nonnegative quote occurrence required")
    start, seen = -1, 0
    while (start := source.find(raw, start + 1)) >= 0:
        if seen == occurrence:
            return {"start": start, "end": start + len(raw), "quote": quote, "occurrence": occurrence}
        seen += 1
    raise Invalid("evidence quote is absent at its selected occurrence")


def frames(source: bytes, values: object) -> list[dict]:
    if not isinstance(values, list) or len(values) > 256:
        raise Invalid("bounded frame list required")
    result = []
    for frame in values:
        if not isinstance(frame, dict) or set(frame) != FIELDS:
            raise Invalid("frame fields differ from the clinical review schema")
        for name, allowed in ENUMS.items():
            if not isinstance(frame[name], str) or frame[name] not in allowed:
                raise Invalid("unsupported assertion qualifier")
        for name in ("subject", "predicate", "value"):
            text(frame[name], 256)
        if frame["kind"] == "query" and (frame["polarity"] != "unknown" or frame["certainty"] != "unknown"):
            raise Invalid("queries cannot assert an answer")
        if frame["kind"] == "fact" and (frame["polarity"] == "unknown" or frame["certainty"] != "certain"):
            raise Invalid("facts need explicit polarity and certainty")
        if frame["kind"] == "uncertainty" and frame["certainty"] == "certain":
            raise Invalid("uncertainty cannot become a certain fact")
        evidence = frame["evidence"]
        if not isinstance(evidence, list) or not 1 <= len(evidence) <= 16:
            raise Invalid("one or more evidence spans required")
        spans = []
        for item in evidence:
            if not isinstance(item, dict) or set(item) != {"quote", "occurrence"}:
                raise Invalid("evidence needs quote and explicit occurrence")
            spans.append(anchor(source, item["quote"], item["occurrence"]))
        spans.sort(key=lambda x: (x["start"], x["end"]))
        if len({(s["start"], s["end"]) for s in spans}) != len(spans):
            raise Invalid("duplicate evidence spans")
        for name in ("quantity", "unit"):
            if frame[name] is not None:
                text(frame[name], 64)
                if not any(frame[name] in s["quote"] for s in spans):
                    raise Invalid("quantity/unit must appear verbatim in evidence")
        if frame["unit"] is not None and frame["quantity"] is None:
            raise Invalid("unit requires its quantity")
        result.append({**frame, "evidence": spans})
    result.sort(key=canonical)
    if len({canonical(x) for x in result}) != len(result):
        raise Invalid("duplicate clinical frames")
    return result


def blank(packet_sha: str, unit_ids: list[str], assignment: str) -> dict:
    return {"format": 1, "packet_sha256": packet_sha, "assignment": assignment, "reviewer_id": None,
            "attestation": dict.fromkeys(sorted(ATTESTATIONS), False),
            "units": [{"unit_id": identity, "coverage": "not_started", "empty_reason": "", "notes": "", "frames": []}
                      for identity in unit_ids]}


def identity(document: dict, *, complete=False) -> bool:
    value = document.get("reviewer_id")
    if value is not None and (not isinstance(value, str) or not ID.fullmatch(value)):
        raise Invalid("invalid pseudonymous reviewer ID")
    attest = document.get("attestation")
    if not isinstance(attest, dict) or set(attest) != ATTESTATIONS or any(type(v) is not bool for v in attest.values()):
        raise Invalid("explicit human-review attestations required")
    ready = value is not None and all(attest.values())
    if complete and not ready:
        raise Invalid("completed human-review attestations are missing")
    return ready


def checked_unit(unit: dict, source: bytes) -> dict:
    if not isinstance(unit, dict) or set(unit) != {"unit_id", "coverage", "empty_reason", "notes", "frames"}:
        raise Invalid("unsupported review-unit fields")
    coverage = unit["coverage"]
    if not isinstance(coverage, str) or coverage not in {"not_started", "partial", "complete", "excluded"}:
        raise Invalid("explicit annotation coverage required")
    text(unit["notes"], empty=True)
    text(unit["empty_reason"], empty=True)
    normalized = frames(source, unit["frames"])
    if coverage in {"not_started", "excluded"} and normalized:
        raise Invalid("unstarted/excluded units cannot contain labelled frames")
    if coverage in {"complete", "excluded"} and not normalized and not unit["empty_reason"].strip():
        raise Invalid("empty complete/excluded annotations require a rationale")
    return {**unit, "frames": normalized}


def review(raw: bytes, packet_sha: str, units: dict[str, bytes]) -> tuple[dict, dict, bool]:
    if len(raw) > 8 * 1024 * 1024:
        raise Invalid("review file exceeds its byte budget")
    document = json.loads(raw)
    expected = {"format", "packet_sha256", "assignment", "reviewer_id", "attestation", "units"}
    if (not isinstance(document, dict) or set(document) != expected or type(document["format"]) is not int
            or document["format"] != 1 or document["packet_sha256"] != packet_sha):
        raise Invalid("review is not bound to this packet")
    text(document["assignment"], 80)
    ready = identity(document)
    rows = document["units"]
    if not isinstance(rows, list) or len(rows) != len(units):
        raise Invalid("review must retain every assigned unit, including incomplete ones")
    checked = {}
    for row in rows:
        if not isinstance(row, dict) or not isinstance(row.get("unit_id"), str) or row["unit_id"] not in units or row["unit_id"] in checked:
            raise Invalid("unknown or duplicate review unit")
        checked[row["unit_id"]] = checked_unit(row, units[row["unit_id"]])
    return document, checked, ready


def compare(packet_sha: str, units: dict[str, bytes], first: bytes, second: bytes, adjudication: bytes | None = None):
    """Consensus is a workflow state; it is not software-verified qualification.

    complete + complete + same frames -> attested consensus
    complete + complete + disagreement -> needs independent adjudication
    anything partial/unstarted        -> pending, never a negative example
    """
    a, left, ar = review(first, packet_sha, units)
    b, right, br = review(second, packet_sha, units)
    if a["reviewer_id"] is not None and a["reviewer_id"] == b["reviewer_id"]:
        raise Invalid("two distinct independent reviewer IDs required")
    resolutions, adjudicator = {}, None
    if adjudication is not None:
        if len(adjudication) > 8 * 1024 * 1024:
            raise Invalid("adjudication exceeds its byte budget")
        obj = json.loads(adjudication)
        expected = {"format", "packet_sha256", "review_sha256", "reviewer_id", "attestation", "resolutions"}
        if (not isinstance(obj, dict) or set(obj) != expected or type(obj["format"]) is not int or obj["format"] != 1 or obj["packet_sha256"] != packet_sha
                or obj["review_sha256"] != [digest(first), digest(second)]):
            raise Invalid("adjudication is not bound to both original reviews")
        identity(obj, complete=True)
        adjudicator = obj["reviewer_id"]
        if adjudicator in {a["reviewer_id"], b["reviewer_id"]}:
            raise Invalid("adjudicator must be distinct from the original reviewers")
        if not isinstance(obj["resolutions"], list) or len(obj["resolutions"]) > len(units):
            raise Invalid("invalid adjudication resolutions")
        for resolution in obj["resolutions"]:
            if not isinstance(resolution, dict) or set(resolution) != {"unit", "rationale"}:
                raise Invalid("resolution needs its reviewed unit and rationale")
            if not text(resolution["rationale"]).strip():
                raise Invalid("adjudication rationale cannot be blank")
            row = resolution["unit"]
            key = row.get("unit_id") if isinstance(row, dict) else None
            if key not in units or key in resolutions:
                raise Invalid("unknown or duplicate adjudication unit")
            checked = checked_unit(row, units[key])
            if checked["coverage"] not in {"complete", "excluded"}:
                raise Invalid("adjudication must explicitly complete or exclude the unit")
            resolutions[key] = checked
    statuses, output = [], []
    for key in units:
        left_unit, right_unit = left[key], right[key]
        if not ar or not br or left_unit["coverage"] not in {"complete", "excluded"} or right_unit["coverage"] not in {"complete", "excluded"}:
            status, selected = "pending", None
        elif (left_unit["coverage"], left_unit["frames"]) == (right_unit["coverage"], right_unit["frames"]):
            status, selected = "consensus", left_unit
        elif key in resolutions:
            status, selected = "adjudicated", resolutions.pop(key)
        else:
            status, selected = "disagreement", None
        if selected is not None and selected["coverage"] == "complete":
            output.append({"unit_id": key, "frames": selected["frames"], "empty_reason": selected["empty_reason"],
                           "label_status": "human_attested_" + status, "reviewers": [a["reviewer_id"], b["reviewer_id"]],
                           "adjudicator": adjudicator if status == "adjudicated" else None})
        statuses.append({"unit_id": key, "status": status, "left_coverage": left_unit["coverage"], "right_coverage": right_unit["coverage"],
                         **({"left_frames": left_unit["frames"], "right_frames": right_unit["frames"]} if status in {"disagreement", "adjudicated"} else {})})
    if resolutions:
        raise Invalid("adjudication targets a unit without a completed disagreement")
    return {"packet_sha256": packet_sha, "review_sha256": [digest(first), digest(second)],
            "adjudication_sha256": digest(adjudication) if adjudication is not None else None,
            "credential_verification": "human_attestation_only", "units": statuses, "exportable_units": len(output)}, output
