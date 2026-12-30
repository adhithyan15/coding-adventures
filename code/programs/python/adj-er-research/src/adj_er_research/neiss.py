"""Aggregate-only OOD stress check on the local CPSC NEISS 2024 TSV.

The script never writes sampled narratives, row numbers, case IDs, or model
citations to disk. Its report is restricted to cohort counts and diagnostics.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import random
import re
from collections import Counter
from pathlib import Path

from .pool import Pool

EXPECTED_TSV_SHA256 = "2583a8d6b1f65525109c0dff9bff1c9dba930697b7e5e10094eee390f1b50dde"
SAMPLE_SIZE = 512
# Literal byte substrings define a cue-enriched stress cohort. This is only a
# selection proxy; it is not a clinical label or a gold annotation.
BYTE_CUES = {
    "chest_pressure": (
        b"chest pain",
        b"chest pressure",
        b"chest tightness",
        b"chest discomfort",
        b"sternum",
        b"breastbone",
    ),
    "dyspnea": (
        b"shortness of breath",
        b"sob",
        b"difficulty breathing",
        b"trouble breathing",
        b"breath",
        b"breathing",
    ),
    "confusion": (
        b"confusion",
        b"confused",
        b"disoriented",
        b"dazed",
        b"altered mental",
        b"unresponsive",
        b"unconscious",
        b"fainted",
        b"passed out",
    ),
    "sweating": (
        b"sweating",
        b"sweat",
        b"perspiration",
        b"clammy",
        b"diaphoresis",
        b"diaphoretic",
    ),
}


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def _header_index(path: Path) -> int:
    with path.open(encoding="utf-8-sig", newline="") as stream:
        reader = csv.reader(stream, delimiter="\t", quotechar='"')
        header = next(reader)
    names = [field.strip() for field in header]
    if names.count("Narrative_1") != 1:
        raise ValueError("expected exactly one Narrative_1 column in quoted TSV header")
    return names.index("Narrative_1")


def _reservoir(
    path: Path,
    column: int,
    *,
    seed: int,
    size: int,
    exclude_rows=frozenset(),
    cue_field=None,
):
    rng = random.Random(seed)
    picked, eligible, total_rows = [], 0, 0
    with path.open(encoding="utf-8-sig", newline="") as stream:
        reader = csv.reader(stream, delimiter="\t", quotechar='"')
        next(reader)
        for row_number, row in enumerate(reader):
            total_rows += 1
            if row_number in exclude_rows or column >= len(row):
                continue
            narrative = row[column]
            if not narrative.strip():
                continue
            raw = narrative.encode("utf-8").lower()
            if cue_field is not None and not any(
                raw.find(cue) >= 0 for cue in BYTE_CUES[cue_field]
            ):
                continue
            eligible += 1
            item = (row_number, narrative)
            if len(picked) < size:
                picked.append(item)
            else:
                slot = rng.randrange(eligible)
                if slot < size:
                    picked[slot] = item
    if len(picked) != size:
        raise ValueError(f"need {size} eligible records, found {len(picked)}")
    return picked, eligible, total_rows


def _cue_counts(sample):
    counts = Counter()
    for _, narrative in sample:
        raw = narrative.encode("utf-8").lower()
        for field, cues in BYTE_CUES.items():
            if any(raw.find(cue) >= 0 for cue in cues):
                counts[field] += 1
    return dict(sorted(counts.items()))


def _check_citations(text: str, facts: list[dict]) -> tuple[int, int]:
    raw = text.encode("utf-8")
    valid_bounds, valid_utf8 = 0, 0
    for fact in facts:
        start, end = fact["span"]
        if (
            isinstance(start, int)
            and isinstance(end, int)
            and 0 <= start < end <= len(raw)
        ):
            valid_bounds += 1
            try:
                raw[start:end].decode("utf-8")
                valid_utf8 += 1
            except UnicodeDecodeError:
                pass
    return valid_bounds, valid_utf8


def _run_cohort(sample, pool):
    expert_routes = Counter()
    field_emissions = Counter()
    total_facts = notes_with_facts = valid_bounds = valid_utf8 = 0
    cache_events = Counter()
    max_resident = 0
    for _, narrative in sample:
        result = pool.read(narrative)
        for expert in result["routes"]:
            expert_routes[expert] += 1
        facts = result["facts"]
        total_facts += len(facts)
        notes_with_facts += bool(facts)
        valid, utf8 = _check_citations(narrative, facts)
        valid_bounds += valid
        valid_utf8 += utf8
        for fact in facts:
            field_emissions[fact["field"]] += 1
        for event in result.get("cache_events", []):
            cache_events[event["event"]] += 1
        max_resident = max(max_resident, len(pool.resident))
    return {
        "notes": len(sample),
        "notes_with_findings": notes_with_facts,
        "finding_emissions": total_facts,
        "finding_emissions_by_field": dict(sorted(field_emissions.items())),
        "expert_activation_notes": dict(sorted(expert_routes.items())),
        "cache_events": dict(sorted(cache_events.items())),
        "max_resident_expert_pages": max_resident,
        "citation_spans_with_valid_bounds": valid_bounds,
        "citation_spans_utf8_decodable": valid_utf8,
        "citation_integrity_rate": valid_utf8 / total_facts if total_facts else None,
    }


def run(tsv: Path, models: dict[str, Path], seed: int = 20260417):
    if not models:
        raise ValueError("at least one model snapshot is required")
    actual_sha = sha256(tsv)
    if actual_sha != EXPECTED_TSV_SHA256:
        raise ValueError(
            "local CPSC NEISS TSV digest differs from the frozen expected digest"
        )
    column = _header_index(tsv)
    random_sample, eligible_rows, total_rows = _reservoir(
        tsv, column, seed=seed, size=SAMPLE_SIZE
    )
    random_indices = frozenset(index for index, _ in random_sample)
    cue_sample, cue_eligible_by_field = [], {}
    cue_used = set(random_indices)
    quota = SAMPLE_SIZE // len(BYTE_CUES)
    for index, field in enumerate(sorted(BYTE_CUES)):
        chosen, eligible, _ = _reservoir(
            tsv,
            column,
            seed=seed ^ (0x5EEDBEEF + index),
            size=quota,
            exclude_rows=frozenset(cue_used),
            cue_field=field,
        )
        cue_sample.extend(chosen)
        cue_used.update(row_number for row_number, _ in chosen)
        cue_eligible_by_field[field] = eligible
    if len({index for index, _ in cue_sample}) != SAMPLE_SIZE:
        raise ValueError("cue cohort contains duplicate TSV rows")
    if random_indices.intersection(index for index, _ in cue_sample):
        raise ValueError("random and cue cohorts are not disjoint")

    cohorts = {}
    for name, sample in (
        ("random_ood", random_sample),
        ("literal_cue_proxy", cue_sample),
    ):
        cohorts[name] = {
            "selection": {
                "notes": len(sample),
                "cue_proxy_record_counts": _cue_counts(sample)
                if name == "literal_cue_proxy"
                else None,
            },
            "models": {
                label: _run_cohort(sample, Pool(path.resolve(), limit=1))
                for label, path in sorted(models.items())
            },
        }
    report = {
        "format": "cpsc-neiss-reader-stress-aggregate-v1",
        "source": {
            "catalog": "CPSC NEISS 2024 public TSV",
            "source_sha256": actual_sha,
            "column": "Narrative_1",
            "rows_with_nonempty_narratives": eligible_rows,
            "total_data_rows": total_rows,
        },
        "sampling": {
            "algorithm": "reservoir sampling without replacement by TSV row index",
            "seed": seed,
            "size_per_cohort": SAMPLE_SIZE,
            "random_sample_rows": SAMPLE_SIZE,
            "cue_stratum_quota": quota,
            "cue_eligible_nonrandom_rows_by_field": cue_eligible_by_field,
            "cue_match_normalization": "ASCII lowercase bytes, then exact byte substring match",
            "cohorts_disjoint_by_record": True,
        },
        "literal_cue_proxy_fields": sorted(BYTE_CUES),
        "cohorts": cohorts,
        "interpretation": "OOD activation, page/cache behavior, and byte-span citation integrity only. Literal cue presence is a selection proxy, not a clinical gold label. Finding emissions are not classified as true or false positives.",
        "catalog_limitations": [
            "NEISS narratives are brief coded injury-surveillance narrative comments, not complete clinical notes.",
            "NEISS is a probability sample of hospital emergency-department injury cases tied to consumer products; it is not a representative sample of all ED encounters.",
            "The cohort has no labels for the reader's evidence fields, so this report makes no accuracy or false-positive claims.",
        ],
    }
    return report


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tsv", type=Path, required=True)
    parser.add_argument(
        "--model",
        action="append",
        required=True,
        metavar="LABEL=PATH",
        help="repeatable reader snapshot; report contains only aggregate diagnostics",
    )
    parser.add_argument(
        "--output",
        type=Path,
        help="optional aggregate JSON path; stdout always contains the same aggregate JSON",
    )
    parser.add_argument("--seed", type=int, default=20260417)
    args = parser.parse_args(argv)
    models = {}
    for item in args.model:
        if "=" not in item:
            parser.error("--model must be LABEL=PATH")
        label, path = item.split("=", 1)
        if (
            not re.fullmatch(r"[a-z][a-z0-9_-]{0,39}", label)
            or not path
            or label in models
        ):
            parser.error("expected unique short model labels and nonempty paths")
        models[label] = Path(path)
    if args.output is not None and (
        args.output.resolve() == args.tsv.resolve()
        or any(
            args.output.resolve().is_relative_to(root.resolve())
            for root in models.values()
        )
    ):
        parser.error("output must be outside model directories and differ from the TSV")
    report = run(args.tsv, models, args.seed)
    rendered = json.dumps(report, sort_keys=True, indent=2) + "\n"
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(rendered, encoding="utf-8")
    print(rendered, end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
