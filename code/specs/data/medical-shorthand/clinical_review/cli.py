"""Explicit filesystem boundary for preparing, checking and reviewing real text.

All semantic/selection operations live in pure modules. This application reads
only selected local files, writes exclusive private outputs and has no network,
model, shell execution or training capability. JSON and gzip reads are bounded.
"""
from __future__ import annotations

import argparse
import gzip
import io
import json
import os
import re
from pathlib import Path

from . import contract as c
from . import selection as s
from . import worksheet

INVENTORY_PATH = re.compile(r"(?:articles/PMC[0-9]{1,10}\.txt|sources\.json|units\.jsonl|selection\.json|review_units\.txt)\Z")


def read(path: Path, limit=8 * 1024 * 1024) -> bytes:
    with path.open("rb") as handle:
        raw = handle.read(limit + 1)
    if len(raw) > limit:
        raise c.Invalid("input file exceeds its byte budget")
    return raw


def write(root: Path, files: dict[str, bytes]):
    root.mkdir(parents=True, exist_ok=False, mode=0o700)
    for name, raw in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
        descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(descriptor, "wb") as handle:
            handle.write(raw)


def software():
    root = Path(__file__).parent
    return {name: c.digest(read(root / name)) for name in ("contract.py", "selection.py", "worksheet.py", "cli.py", "sources.lock.json", "approved_sources.json")}


def trusted_authority():
    """Installed, reviewed source index is the trust root, not packet claims.

    Its authority is the same as the installed program's. Digests authenticate
    source bytes relative to that trusted installation; they are not publisher
    signatures or protection against someone replacing the application itself.
    """
    root = Path(__file__).parent
    authority = json.loads(read(root / "approved_sources.json"))
    if authority["pins"] != json.loads(read(root / "sources.lock.json")):
        raise c.Invalid("installed source index differs from the approved corpus lock")
    if any(not item["source"].get("attribution", {}).get("creators") for item in authority["articles"].values()):
        raise c.Invalid("approved source attribution is incomplete")
    return authority


def prepare(dataset: Path, metadata: Path, exclusions: Path, output: Path, count=12, *, authority=None):
    code = software()
    compressed, stats_raw, wall_raw = read(dataset, 16 * 1024 * 1024), read(metadata), read(exclusions)
    # Production CLI accepts exactly the reviewed legacy corpus. Unit fixtures
    # inject their own pins through this explicit application function argument.
    authority = trusted_authority() if authority is None else authority
    pins = authority["pins"]
    observed = {name: c.digest(raw) for name, raw in (("dataset", compressed), ("metadata", stats_raw), ("exclusions", wall_raw))}
    if pins != observed:
        raise c.Invalid("source files differ from the approved corpus lock")
    with gzip.GzipFile(fileobj=io.BytesIO(compressed)) as handle:
        corpus = handle.read(32 * 1024 * 1024 + 1)
    if len(corpus) > 32 * 1024 * 1024:
        raise c.Invalid("expanded source corpus exceeds its byte budget")
    rows = [json.loads(line) for line in corpus.splitlines() if line.strip()]
    stats, wall = json.loads(stats_raw), json.loads(wall_raw)
    groups = wall.get("pmcids")
    if not isinstance(groups, dict) or not groups or any(not isinstance(v, list) for v in groups.values()):
        raise c.Invalid("original benchmark exclusion wall is missing")
    ids = set(x for values in groups.values() for x in values)
    if not ids or any(not isinstance(x, str) or not s.PMCID.fullmatch(x) for x in ids):
        raise c.Invalid("invalid original benchmark exclusion IDs")
    files, units, counts = s.build(rows, stats["provenance_metadata"], ids, count)
    selected = json.loads(files["sources.json"])
    if [a["pmcid"] for a in selected] != authority["order"][:count] or count > len(authority["order"]):
        raise c.Invalid("selection differs from the approved clinical calibration cohort")
    for article in selected:
        expected = authority["articles"][article["pmcid"]]["source"]
        if article != {k: v for k, v in expected.items() if k != "attribution"}:
            raise c.Invalid("selected source differs from the frozen article index")
    files["sources.json"] = c.canonical([authority["articles"][a["pmcid"]]["source"] for a in selected])
    # This reading copy is plain text, not an active spreadsheet or HTML view.
    # It is not an additional model input: units.jsonl retains exact source bytes.
    files["review_units.txt"] = "\n".join(f"=== {u['unit_id']} | {u['pmcid']} ===\n{u['text']}" for u in units).encode()
    manifest = {"format": 1, "role": s.ROLE, "annotation_schema": "clinical_open_frames_v1",
                "annotation_licence_if_granted": "CC-BY-4.0; original source licences remain per article",
                "source_dataset_sha256": c.digest(compressed), "source_metadata_sha256": c.digest(stats_raw),
                "exclusion_wall_sha256": c.digest(wall_raw), "producer_code": code, "counts": counts,
                "model_calls": 0, "predictions_supplied_to_reviewers": False,
                "files": {name: {"sha256": c.digest(raw), "bytes": len(raw)} for name, raw in sorted(files.items())}}
    raw_manifest = c.canonical(manifest)
    files["manifest.json"] = raw_manifest
    for assignment in ("reviewer_a", "reviewer_b"):
        files[assignment + ".json"] = c.canonical(c.blank(c.digest(raw_manifest), [u["unit_id"] for u in units], assignment))
        files.update(worksheet.templates([u["unit_id"] for u in units], assignment, c.digest(raw_manifest)))
    if software() != code:
        raise c.Invalid("packet preparation software changed during execution")
    write(output, files)
    return {"packet_sha256": c.digest(raw_manifest), **counts}


def load(root: Path, *, authority=None):
    authority = trusted_authority() if authority is None else authority
    raw_manifest = read(root / "manifest.json")
    manifest = json.loads(raw_manifest)
    if manifest.get("format") != 1 or manifest.get("role") != s.ROLE or manifest.get("annotation_schema") != "clinical_open_frames_v1":
        raise c.Invalid("unsupported packet format, role or annotation schema")
    for key, field in (("dataset", "source_dataset_sha256"), ("metadata", "source_metadata_sha256"), ("exclusions", "exclusion_wall_sha256")):
        if manifest.get(field) != authority["pins"][key]:
            raise c.Invalid("packet claims a different approved source corpus")
    inventory = manifest.get("files")
    required = {"sources.json", "units.jsonl", "selection.json", "review_units.txt"}
    if not isinstance(inventory, dict) or not required <= inventory.keys() or not 5 <= len(inventory) <= 104:
        raise c.Invalid("invalid packet inventory")
    contents = {}
    for name, expected in inventory.items():
        if not isinstance(name, str) or not INVENTORY_PATH.fullmatch(name):
            raise c.Invalid("packet inventory path is outside its fixed file interface")
        target = root / name
        if target.is_symlink() or target.parent.is_symlink():
            raise c.Invalid("packet entries cannot be symlinks")
        raw = read(target)
        if expected != {"sha256": c.digest(raw), "bytes": len(raw)}:
            raise c.Invalid("packet object differs from its inventoried bytes")
        contents[name] = raw
    sources = json.loads(contents["sources.json"])
    if not isinstance(sources, list) or not 1 <= len(sources) <= 100:
        raise c.Invalid("invalid article list")
    articles = {}
    for article in sources:
        pm = article.get("pmcid")
        if (not isinstance(pm, str) or not s.PMCID.fullmatch(pm) or pm in articles
                or article.get("role") != s.ROLE or article.get("original_split") != "train" or s.legacy_split(pm) != "train"):
            raise c.Invalid("source exposure/partition cannot be reclassified")
        if pm not in authority["articles"] or article != authority["articles"][pm]["source"]:
            raise c.Invalid("source or attribution differs from the installed approved article index")
        name = f"articles/{pm}.txt"
        if article.get("source_file") != name or name not in contents or article.get("canonical_text_sha256") != c.digest(contents[name]):
            raise c.Invalid("article snapshot differs from its metadata")
        articles[pm] = article
    if list(articles) != authority["order"][:len(articles)]:
        raise c.Invalid("packet changes the frozen article selection order")
    if set(inventory) != required | {f"articles/{pm}.txt" for pm in articles}:
        raise c.Invalid("packet inventory includes unassigned article objects")
    units, details = {}, {}
    for row in (json.loads(line) for line in contents["units.jsonl"].splitlines()):
        pm, key = row.get("pmcid"), row.get("unit_id")
        start, end = row.get("article_start"), row.get("article_end")
        if (pm not in articles or not isinstance(key, str) or not re.fullmatch(re.escape(pm) + r"-p[0-9]{3}", key)
                or key in units or row.get("role") != s.ROLE or type(start) is not int or type(end) is not int):
            raise c.Invalid("invalid article/unit byte mapping")
        article = contents[f"articles/{pm}.txt"]
        if not 0 <= start < end <= len(article) or not isinstance(row.get("text"), str):
            raise c.Invalid("invalid unit byte bounds")
        raw = row["text"].encode()
        if len(raw) > 2500 or article[start:end] != raw or c.digest(raw) != row.get("text_sha256"):
            raise c.Invalid("unit does not reproduce its exact canonical source span")
        expected = authority["articles"][pm]["units"].get(key)
        if {k: v for k, v in row.items() if k != "text"} != expected:
            raise c.Invalid("unit differs from the approved case-section selection")
        units[key], details[key] = raw, row
    expected_ids = [key for pm in articles for key in authority["articles"][pm]["units"]]
    if list(units) != expected_ids:
        raise c.Invalid("packet omits or reorders assigned paragraphs")
    if not units or len(units) != manifest["counts"]["selected_units"] or len(articles) != manifest["counts"]["selected_articles"]:
        raise c.Invalid("packet counts differ")
    return c.digest(raw_manifest), manifest, units, details, articles


def assessment(packet: Path, first: Path, second: Path, adjudication: Path | None = None, *, authority=None):
    identity, manifest, units, details, articles = load(packet, authority=authority)
    a, b = read(first), read(second)
    adjud = read(adjudication) if adjudication is not None else None
    report, records = c.compare(identity, units, a, b, adjud)
    return report, records, details, articles, {"reviewer_a.json": a, "reviewer_b.json": b,
                                               **({"adjudication.json": adjud} if adjud is not None else {})}


def import_worksheet(packet: Path, coverage: Path, frames: Path, identity: Path, output: Path, *, authority=None):
    packet_sha, _, units, _, _ = load(packet, authority=authority)
    inputs = {"coverage.csv": read(coverage), "frames.csv": read(frames), "identity.json": read(identity)}
    converted = worksheet.convert(packet_sha, units, inputs["coverage.csv"], inputs["frames.csv"], inputs["identity.json"])
    write(output, {**inputs, "review.json": converted,
                   "import.json": c.canonical({"packet_sha256": packet_sha, "review_sha256": c.digest(converted),
                                                "source_sha256": {name: c.digest(raw) for name, raw in inputs.items()}})})
    return {"review_sha256": c.digest(converted), "review": str(output / "review.json")}


def export(packet: Path, output: Path, first: Path, second: Path, adjudication: Path | None = None, *, authority=None):
    code = software()
    report, records, details, articles, originals = assessment(packet, first, second, adjudication, authority=authority)
    if not records:
        raise c.Invalid("no completed, independently human-reviewed units are exportable")
    complete = []
    for row in records:
        unit = details[row["unit_id"]]
        for frame in row["frames"]:
            for span in frame["evidence"]:
                span["article_start"] = unit["article_start"] + span["start"]
                span["article_end"] = unit["article_start"] + span["end"]
        complete.append({**row, "text": unit["text"], "text_sha256": unit["text_sha256"], "role": s.ROLE,
                         "packet_sha256": report["packet_sha256"], "source": articles[unit["pmcid"]]})
    files = {"records.jsonl": b"".join(c.canonical(x) for x in complete), "review_report.json": c.canonical(report),
             **{"reviews/" + name: raw for name, raw in originals.items()}}
    files["export.json"] = c.canonical({"role": s.ROLE, "records": len(complete), "producer_code": code,
                                        "credential_verification": "human_attestation_only", "clinical_accuracy": "not_measured",
                                        "files": {name: c.digest(raw) for name, raw in files.items()}})
    if software() != code:
        raise c.Invalid("export software changed during execution")
    write(output, files)
    return {"records": len(complete), "role": s.ROLE, "report": report}


def main(argv=None, *, authority=None):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("prepare")
    for name in ("dataset", "metadata", "exclusions", "output"):
        p.add_argument(name, type=Path)
    p.add_argument("--count", type=int, default=12)
    p = sub.add_parser("validate")
    p.add_argument("packet", type=Path)
    p = sub.add_parser("anchor")
    p.add_argument("packet", type=Path)
    p.add_argument("unit_id")
    p.add_argument("--quote", required=True)
    p.add_argument("--occurrence", type=int, required=True)
    p = sub.add_parser("import-worksheet")
    for name in ("packet", "coverage", "frames", "identity", "output"):
        p.add_argument(name, type=Path)
    for command in ("compare", "export"):
        p = sub.add_parser(command)
        p.add_argument("packet", type=Path)
        p.add_argument("first", type=Path)
        p.add_argument("second", type=Path)
        p.add_argument("--adjudication", type=Path)
        if command == "export":
            p.add_argument("output", type=Path)
    args = vars(parser.parse_args(argv))
    command = args.pop("command")
    if command == "prepare":
        return prepare(**args, authority=authority)
    if command == "export":
        return export(**args, authority=authority)
    if command == "import-worksheet":
        return import_worksheet(**args, authority=authority)
    if command == "compare":
        return assessment(**args, authority=authority)[0]
    packet_sha, manifest, units, details, _ = load(args["packet"], authority=authority)
    if command == "validate":
        return {"packet_sha256": packet_sha, "validated_units": len(units), "counts": manifest["counts"]}
    if args["unit_id"] not in units:
        raise c.Invalid("unknown unit ID")
    span = c.anchor(units[args["unit_id"]], args["quote"], args["occurrence"])
    origin = details[args["unit_id"]]["article_start"]
    return {**span, "article_start": origin + span["start"], "article_end": origin + span["end"]}


if __name__ == "__main__":
    print(json.dumps(main(), indent=2, ensure_ascii=False))
