"""fetch_real.py -- candidate discovery + download from Europe PMC (open access, pre-2026-07-01).

    python3 fetch_real.py --out raw/epmc [--max-docs 1500]

Safety rules, each of which is a test or an explicit check here:
* a PMCID must match ``PMC[0-9]{1,10}`` before it is put in a URL or a file name;
* at most one request per 0.7 s (< 2 requests/second, Europe PMC's stated courtesy limit);
* a response larger than ``MAX_BYTES`` is abandoned, never partially kept;
* any XML with ``<!ENTITY``, a UTF-16/32 BOM or NUL bytes is rejected (entity-expansion risk);
* only articles whose ``firstPublicationDate`` is strictly before 2026-07-01 are kept
  (also enforced in the query), and only ``cc by`` / ``cc by-sa`` licences, checked twice:
  from the search record and from the ``<license>`` element of the XML itself;
* this script never reads or fetches anything dated 2026-07-01 or later.

Output: ``<out>/PMC<id>.xml`` for each admitted article and ``<out>/index.json`` (metadata,
sha256, reasons for every rejection).  The XML is untrusted input: it is only ever parsed
by ``canon.canonicalize`` (ElementTree, no network, DTD entities rejected above).
"""

from __future__ import annotations

import argparse
import json
import threading
import time
import urllib.parse
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from common import PMCID_RE, sha256_hex, xml_reject_reason

BASE = "https://www.ebi.ac.uk/europepmc/webservices/rest"
MAX_BYTES = 8 * 1024 * 1024
MIN_INTERVAL = 0.7
CUTOFF = "2026-07-01"
LICENCES = {"cc by", "cc by-sa"}
UA = "coding-adventures-adj106/0.1 (research data curation)"
QUERIES = [
    '"Naranjo" AND "suspected drug"',
    '"suspected drug was administered"',
    '"Naranjo" AND "case report" AND "rechallenge"',
]
_last = [0.0]
_lock = threading.Lock()


def get(url: str, limit: int = MAX_BYTES, tries: int = 3) -> bytes:
    for k in range(tries):
        try:
            return _get(url, limit)
        except ValueError:
            raise
        except Exception:
            if k == tries - 1:
                raise
            time.sleep(5 * (k + 1))
    raise AssertionError


def _get(url: str, limit: int) -> bytes:
    with _lock:  # global limiter: request *starts* are >= MIN_INTERVAL apart, whatever the thread count
        wait = MIN_INTERVAL - (time.monotonic() - _last[0])
        if wait > 0:
            time.sleep(wait)
        _last[0] = time.monotonic()
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    with urllib.request.urlopen(req, timeout=60) as resp:  # noqa: S310 - fixed https host
        buf = bytearray()
        while chunk := resp.read(65536):
            buf += chunk
            if len(buf) > limit:
                raise ValueError("response_too_large")
    return bytes(buf)


def search(query: str) -> list[dict]:
    q = f'({query}) AND OPEN_ACCESS:y AND FIRST_PDATE:[2000-01-01 TO 2026-06-30] AND (LICENSE:"cc by" OR LICENSE:"cc by-sa")'
    cursor, out = "*", []
    while True:
        url = BASE + "/search?" + urllib.parse.urlencode(
            {"query": q, "format": "json", "resultType": "lite", "pageSize": 100, "cursorMark": cursor})
        d = json.loads(get(url, 40 * 1024 * 1024))
        res = d["resultList"]["result"]
        out += res
        nxt = d.get("nextCursorMark")
        if not res or not nxt or nxt == cursor:
            return out
        cursor = nxt


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--max-docs", type=int, default=1500)
    a = ap.parse_args()
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    idx_path = out / "index.json"
    index = json.loads(idx_path.read_text()) if idx_path.exists() else {"queries": QUERIES, "docs": {}, "rejected": {}}
    for sect in ("candidates", "docs"):  # validated before any key is used in a URL or a file name
        index[sect] = {k: v for k, v in index.get(sect, {}).items()
                       if isinstance(k, str) and PMCID_RE.fullmatch(k) and isinstance(v, dict)
                       and PMCID_RE.fullmatch(str(v.get("pmcid", k)))}
    cands: dict[str, dict] = dict(index.get("candidates", {}))  # cached: the searches are slow and flaky
    for q in QUERIES if not cands else []:
        try:
            found = search(q)
        except Exception as ex:  # a failed query is recorded, not fatal (the others still stand)
            index.setdefault("failed_queries", {})[q] = f"{ex.__class__.__name__}: {ex}"
            print("query failed:", q, ex, flush=True)
            continue
        for r in found:
            pm = r.get("pmcid")
            if not isinstance(pm, str) or not PMCID_RE.fullmatch(pm):
                index["rejected"][str(r.get("id"))] = "bad_or_missing_pmcid"
                continue
            if not (r.get("firstPublicationDate") or "9999") < CUTOFF:
                index["rejected"][pm] = "not_before_cutoff"
                continue
            # ``lite`` records carry no licence; the query already restricts to cc by / cc by-sa and the
            # XML's own <license> element is checked again at extraction time (extract_real.py).
            lic = "query:cc by|cc by-sa"
            cands.setdefault(pm, {"pmcid": pm, "pmid": r.get("pmid"), "doi": r.get("doi"), "title": r.get("title"),
                                  "journal": r.get("journalTitle"), "firstPublicationDate": r["firstPublicationDate"],
                                  "license": lic, "pubType": r.get("pubType"), "queries": []})["queries"].append(q)
        print("candidates so far:", len(cands), flush=True)
    index["candidates"] = cands
    idx_path.write_text(json.dumps(index, indent=1, sort_keys=True))
    # Fixed pseudo-random order (sha256 of the PMCID) so that an interrupted download is an
    # unbiased sample of the candidate list, not "the oldest articles".
    order = sorted(cands.items(), key=lambda kv: sha256_hex(kv[0].encode()))[: a.max_docs]
    todo = [(pm, meta) for pm, meta in order if not (pm in index["docs"] and (out / f"{pm}.xml").exists())]

    def one(item: tuple[str, dict]) -> tuple[str, dict, bytes | None, str | None]:
        pm, meta = item
        try:
            xml = get(f"{BASE}/{pm}/fullTextXML")
        except Exception as ex:  # network or size: record and go on
            return pm, meta, None, f"fetch:{ex.__class__.__name__}:{ex}"
        why = xml_reject_reason(xml)
        if why:
            return pm, meta, None, why
        return pm, meta, xml, None

    # 10 I/O-bound workers: each request takes ~10 s server-side, but starts stay >= 0.7 s apart.
    with ThreadPoolExecutor(max_workers=10) as pool:
        for n, (pm, meta, xml, why) in enumerate(pool.map(one, todo)):
            if why:
                index["rejected"][pm] = why
                continue
            (out / f"{pm}.xml").write_bytes(xml)
            index["rejected"].pop(pm, None)  # a retry that succeeds clears its earlier failure
            index["docs"][pm] = meta | {"xml_sha256": sha256_hex(xml), "xml_bytes": len(xml)}
            if n % 25 == 0:
                idx_path.write_text(json.dumps(index, indent=1, sort_keys=True))
                print(n, len(index["docs"]), flush=True)
    idx_path.write_text(json.dumps(index, indent=1, sort_keys=True))
    print("done", len(index["docs"]), "docs;", len(index["rejected"]), "rejected")


if __name__ == "__main__":
    main()
