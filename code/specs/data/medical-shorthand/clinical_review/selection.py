"""Select preserved prose from the legacy TRAIN partition only.

This is a calibration packet. An old training source cannot become a blind test
case by changing its filename, annotation schema or paragraph boundaries.
"""
from __future__ import annotations

import re
from collections import Counter

from .contract import Invalid, canonical, digest

PMCID = re.compile(r"PMC[0-9]{1,10}\Z")
SHA = re.compile(r"[0-9a-f]{64}\Z")
LICENCE = re.compile(r"https?://creativecommons\.org/licenses/by/(?:2\.0|2\.5|3\.0|4\.0)(?:/|\b)", re.I)
BAD_LICENCE = re.compile(r"non.?commercial|no.?derivatives|licenses/by-n[cd]", re.I)
HEADING = re.compile(rb"^(#{2,6})[ \t]+(.+?)[\r\n]*$")
CASE = re.compile(r"^(?:detailed )?(?:case(?:\b)|clinical (?:case|presentation|history)\b|patient(?:'s|’s)? (?:information|history|presentation)\b)", re.I)
ORDER = "clinical-review-pilot-v1:"
ROLE = "calibration_training_only"


def legacy_split(pmcid: str) -> str:
    n = int(digest(("adj106-split:" + pmcid).encode())[:8], 16) % 100
    return "test" if n < 15 else "validation" if n < 30 else "train"


def section(source: bytes) -> tuple[str, int, int, list[tuple[int, int]]]:
    """Select whole paragraphs; byte offsets never come from normalized prose.

    A nested abstract's 'Case presentation' heading is not the body section.
    Heading text is normalized ONLY for selecting a block. Saved text is sliced
    from the original bytes, including its original trailing LF where present.
    """
    source.decode()
    lines, offset, stack = [], 0, []
    for raw in source.splitlines(keepends=True):
        lines.append((offset, raw))
        offset += len(raw)
    for i, (start, raw) in enumerate(lines):
        match = HEADING.fullmatch(raw)
        if not match:
            continue
        depth, label = len(match[1]), match[2].decode().strip()
        while stack and stack[-1][0] >= depth:
            stack.pop()
        title = re.sub(r"^\d+[\d.\s]*", "", label)
        is_abstract = title.casefold().startswith("abstract")
        under_abstract = is_abstract or any(x[1] for x in stack)
        stack.append((depth, is_abstract))
        if under_abstract or not CASE.match(title):
            continue
        beginning, end = start + len(raw), len(source)
        paragraphs = []
        # Canonical ADJ106 paragraphs occupy one line; do not split a line at
        # an arbitrary context limit, or treat table rows as prose.
        for at, paragraph in lines[i + 1:]:
            heading = HEADING.fullmatch(paragraph)
            if heading and len(heading[1]) <= depth:
                end = at
                break
            if heading or not paragraph.strip() or paragraph.startswith(b"Table:") or b" | " in paragraph:
                continue
            if len(paragraph) > 2500:
                # Consecutive eligibility ends here; later paragraphs are not
                # selected to hide an overlong context in the middle.
                break
            paragraphs.append((at, at + len(paragraph)))
            if len(paragraphs) == 3:
                break
        # Record the full section boundary even when the paragraph quota ends.
        for at, later in lines[i + 1:]:
            heading = HEADING.fullmatch(later)
            if heading and len(heading[1]) <= depth:
                end = at
                break
        if paragraphs:
            return label, beginning, end, paragraphs
    raise Invalid("no eligible case-section paragraphs")


def build(rows: list[dict], metadata: dict, exclusions: set[str], count=12):
    if type(count) is not int or not 1 <= count <= 100 or not isinstance(rows, list) or len(rows) > 10000:
        raise Invalid("bounded source collection and article count required")
    counts, candidates, seen = Counter(), [], set()
    for row in rows:
        pm = row.get("provenance", {}).get("pmcid")
        if not isinstance(pm, str) or not PMCID.fullmatch(pm) or row.get("id") != "real-" + pm or pm in seen:
            raise Invalid("invalid or duplicate original case ID")
        seen.add(pm)
        if row.get("split") != legacy_split(pm):
            raise Invalid("source partition differs from the original article-level split")
        if row["split"] != "train":
            counts["legacy_holdout_excluded"] += 1
            continue  # no text, licence, labels or per-case file is accessed
        if pm in exclusions:
            counts["benchmark_id_excluded"] += 1
            continue
        candidates.append(row)
    candidates.sort(key=lambda x: digest((ORDER + x["provenance"]["pmcid"]).encode()))
    articles, units, ledger, files, dois, texts = [], [], [], {}, set(), set()
    for row in candidates:
        pm, provenance = row["provenance"]["pmcid"], row["provenance"]
        # The upstream statistics pin SEARCH metadata (title, DOI, journal,
        # publication date and type), not the additional XML/licence/transform
        # fields in each record. Compare every pinned field without requiring
        # that a source-metadata map contain those derived fields as well.
        pin = metadata.get(pm)
        if not isinstance(pin, dict) or not pin or any(provenance.get(key) != value for key, value in pin.items()):
            raise Invalid("source attribution differs from its pinned metadata")
        notice = provenance.get("licence_text", "")
        licence = LICENCE.search(notice)
        if not licence or BAD_LICENCE.search(notice):
            counts["explicit_cc_by_url_missing_or_restricted"] += 1
            ledger.append({"pmcid": pm, "status": "licence_excluded"})
            continue
        raw = row["text"].encode()
        if (not 1 <= len(raw) <= 512 * 1024 or digest(raw) != row.get("text_sha256")
                or digest(raw) != provenance.get("canonical_text_sha256")
                or not isinstance(provenance.get("xml_sha256"), str) or not SHA.fullmatch(provenance["xml_sha256"])):
            raise Invalid("canonical source bytes or original XML identity differ")
        doi = (provenance.get("doi") or "").strip().casefold()
        if digest(raw) in texts or (doi and doi in dois):
            counts["duplicate_article_excluded"] += 1
            ledger.append({"pmcid": pm, "status": "duplicate_article"})
            continue
        try:
            heading, section_start, section_end, selected = section(raw)
        except Invalid:
            counts["no_eligible_case_section"] += 1
            ledger.append({"pmcid": pm, "status": "no_eligible_case_section"})
            continue
        path = f"articles/{pm}.txt"
        files[path] = raw
        article = {"pmcid": pm, "source_record_id": row["id"], "role": ROLE, "original_split": "train",
                   "exposure": "available_in_legacy_ADJ106_training_corpus", "source_file": path,
                   "canonical_text_sha256": digest(raw), "licence_url": licence[0].rstrip("/"),
                   "licence_evidence": "inherited_per_article_metadata_not_refetched",
                   "url": f"https://pmc.ncbi.nlm.nih.gov/articles/{pm}/", "provenance": provenance,
                   "case_section": {"heading": heading, "start": section_start, "end": section_end}}
        articles.append(article)
        for index, (start, end) in enumerate(selected):
            excerpt = raw[start:end]
            units.append({"unit_id": f"{pm}-p{index + 1:03d}", "pmcid": pm, "role": ROLE,
                          "article_start": start, "article_end": end, "text": excerpt.decode(), "text_sha256": digest(excerpt)})
        texts.add(digest(raw))
        if doi:
            dois.add(doi)
        ledger.append({"pmcid": pm, "status": "selected"})
        if len(articles) == count:
            break
    if len(articles) != count:
        raise Invalid(f"only {len(articles)} eligible articles; requested {count}")
    counts.update({"original_records": len(rows), "original_train_candidates_after_id_wall": len(candidates),
                   "selected_articles": len(articles), "selected_units": len(units), "reviewed_units": 0,
                   "model_calls": 0, "training_exports": 0, "confirmatory_test_articles": 0})
    files["units.jsonl"] = b"".join(canonical(x) for x in units)
    files["sources.json"] = canonical(articles)
    files["selection.json"] = canonical({"order_prefix": ORDER, "counts": dict(counts), "considered_train_sources": ledger,
                                          "scope": "legacy train calibration only; no near-duplicate or pretraining-contamination proof"})
    return files, units, dict(counts)
