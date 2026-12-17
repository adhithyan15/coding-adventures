"""fetch_silver.py -- candidate discovery and download for the silver tier (README 12.2).

    python3 silver/fetch_silver.py --out SCRATCH/xml --reuse raw/epmc --manifest ../benchmark/MANIFEST.json \\
        [--max-docs 3000]

Re-uses ``fetch_real``'s network code unchanged (``get``: one request start per 0.7 s across all
threads, 8 MB cap, retries; ``search``: the open-access, CC BY / CC BY-SA, pre-2026-07-01 query
clause) and ``common.xml_reject_reason`` (no entity declarations, no wide encodings), and adds:

* four more queries (``QUERIES``), unioned with the earlier fetch's candidates;
* documents already downloaded by the earlier fetch (``--reuse``, its ``index.json`` + XML) are
  copied, not fetched again, and only if their bytes still hash to that index's sha256;
* **benchmark PMCIDs are never fetched** (``leakage.manifest_keys``: every dev and test case of
  ``benchmark/MANIFEST.json``); they are recorded as ``benchmark_pmcid`` rejections.  DOI, title
  and near-duplicate tests need the text and run later (``plan_silver.py``).

Output: ``<out>/PMC<id>.xml`` and ``<out>/index.json`` in ``fetch_real``'s format (``docs``,
``candidates``, ``rejected``, ``queries``), so ``extract_real`` and ``verify_dataset`` read it as
they read the earlier fetch.  Downloads go to scratch, never into the repository.
"""

from __future__ import annotations

import argparse
import json
import sys
import urllib.parse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import fetch_real  # noqa: E402
import leakage  # noqa: E402
from common import PMCID_RE, sha256_hex, xml_reject_reason  # noqa: E402

QUERIES = [
    '"Naranjo" AND "case report"',
    '"Naranjo" AND ("case presentation" OR "case description")',
    '"Naranjo" AND "rechallenge"',
    '"Naranjo" AND "dechallenge"',
]


def patient_search(query: str, tries: int = 8) -> list[dict]:
    """``fetch_real.search`` with more patience: Europe PMC answers deep cursor pages of broad queries with HTTP 503
    under load (two queries failed outright with ``fetch_real``'s three tries).  Same query clause, same pages, same
    rate limiter; each page is retried up to ``tries`` times with ``fetch_real.get``'s growing back-off."""
    q = (f'({query}) AND OPEN_ACCESS:y AND FIRST_PDATE:[2000-01-01 TO 2026-06-30] '
         'AND (LICENSE:"cc by" OR LICENSE:"cc by-sa")')
    cursor, out = "*", []
    while True:
        url = fetch_real.BASE + "/search?" + urllib.parse.urlencode(
            {"query": q, "format": "json", "resultType": "lite", "pageSize": 100, "cursorMark": cursor})
        d = json.loads(fetch_real.get(url, 40 * 1024 * 1024, tries=tries))
        res = d["resultList"]["result"]
        out += res
        nxt = d.get("nextCursorMark")
        if not res or not nxt or nxt == cursor:
            return out
        cursor = nxt


def valid_entries(section: dict) -> dict:
    """Index entries whose key and ``pmcid`` are PMCIDs (validated before any key is used in a path or URL)."""
    return {k: v for k, v in section.items() if isinstance(k, str) and PMCID_RE.fullmatch(k) and isinstance(v, dict)
            and PMCID_RE.fullmatch(str(v.get("pmcid", k)))}


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--reuse", required=True, help="the earlier fetch's directory (index.json + XML)")
    ap.add_argument("--manifest", required=True, help="benchmark/MANIFEST.json (pmcid and doi fields only)")
    ap.add_argument("--max-docs", type=int, default=3000)
    a = ap.parse_args()
    out, reuse = Path(a.out), Path(a.reuse)
    out.mkdir(parents=True, exist_ok=True)
    bench_pmcids, _ = leakage.manifest_keys(Path(a.manifest).read_bytes())
    old = json.loads((reuse / "index.json").read_text())
    old_docs = valid_entries(old.get("docs", {}))
    idx_path = out / "index.json"
    index = json.loads(idx_path.read_text()) if idx_path.exists() else {}
    index.setdefault("queries", list(old.get("queries", [])) + QUERIES)
    index.setdefault("failed_queries", {})
    index["docs"] = valid_entries(index.get("docs", {}))
    index.setdefault("rejected", {})
    cands = valid_entries(index.get("candidates", {}))
    if not cands:
        cands = {k: dict(v) for k, v in valid_entries(old.get("candidates", {})).items()}
        for q in QUERIES:
            try:
                found = patient_search(q)
            except Exception as ex:  # a failed query is recorded, not fatal
                index["failed_queries"][q] = f"{ex.__class__.__name__}: {ex}"
                print("query failed:", q, ex, flush=True)
                continue
            for r in found:
                pm = r.get("pmcid")
                if not isinstance(pm, str) or not PMCID_RE.fullmatch(pm):
                    continue
                if not (r.get("firstPublicationDate") or "9999") < fetch_real.CUTOFF:
                    index["rejected"][pm] = "not_before_cutoff"
                    continue
                c = cands.setdefault(pm, {"pmcid": pm, "pmid": r.get("pmid"), "doi": r.get("doi"), "title": r.get("title"),
                                          "journal": r.get("journalTitle"),
                                          "firstPublicationDate": r["firstPublicationDate"],
                                          "license": "query:cc by|cc by-sa", "pubType": r.get("pubType"), "queries": []})
                if q not in c["queries"]:
                    c["queries"].append(q)
            print(q, "->", len(found), "hits; candidates so far:", len(cands), flush=True)
    index["candidates"] = cands
    idx_path.write_text(json.dumps(index, indent=1, sort_keys=True))
    order = sorted(cands, key=lambda pm: sha256_hex(pm.encode()))[: a.max_docs]
    todo = []
    for pm in order:
        if pm in bench_pmcids:
            index["rejected"][pm] = "benchmark_pmcid"       # never fetched
            index["docs"].pop(pm, None)
            continue
        if pm in index["docs"] and (out / f"{pm}.xml").exists():
            continue
        if pm in old_docs and (reuse / f"{pm}.xml").exists():
            xml = (reuse / f"{pm}.xml").read_bytes()
            if sha256_hex(xml) == old_docs[pm].get("xml_sha256") and not xml_reject_reason(xml):
                (out / f"{pm}.xml").write_bytes(xml)
                index["docs"][pm] = dict(cands[pm]) | {"xml_sha256": sha256_hex(xml), "xml_bytes": len(xml),
                                                       "reused_from_earlier_fetch": True}
                continue
        todo.append(pm)
    print("to download:", len(todo), flush=True)

    def one(pm: str) -> tuple[str, bytes | None, str | None]:
        try:
            xml = fetch_real.get(f"{fetch_real.BASE}/{pm}/fullTextXML")
        except Exception as ex:  # network or size: record and go on
            return pm, None, f"fetch:{ex.__class__.__name__}:{ex}"
        why = xml_reject_reason(xml)
        return (pm, None, why) if why else (pm, xml, None)

    with ThreadPoolExecutor(max_workers=6) as pool:
        for n, (pm, xml, why) in enumerate(pool.map(one, todo)):
            if why:
                index["rejected"][pm] = why
                continue
            (out / f"{pm}.xml").write_bytes(xml)
            index["rejected"].pop(pm, None)
            index["docs"][pm] = dict(cands[pm]) | {"xml_sha256": sha256_hex(xml), "xml_bytes": len(xml)}
            if n % 25 == 0:
                idx_path.write_text(json.dumps(index, indent=1, sort_keys=True))
                print(n, len(index["docs"]), flush=True)
    idx_path.write_text(json.dumps(index, indent=1, sort_keys=True))
    print("done", len(index["docs"]), "docs;", len(index["rejected"]), "rejected", flush=True)


if __name__ == "__main__":
    main()
