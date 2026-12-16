"""v1_dev.py -- the v1 extractor (one label layer, git c18254ff7df) on the DEV cases, as a reference row.

    python v1_dev.py V1_EXTRACTOR_DIR V1_WEIGHTS.npz V1_TRAIN_META.json BENCH_XML OUT.json

Since extractor v2 merged (README section 10), ``extractor/`` holds v2's code, which cannot load v1's
weights.  v1's code is therefore imported from a separate directory, built exactly as
``extractor/reproduce.sh`` builds it for ``v1_baseline.py``: ``git archive`` of v1's ``extractor/`` next to
(copies of) this checkout's ``training/`` and ``rulebook/``.  v1 runs in its own process so its modules
(``adj106_core``, ``pipeline``) never mix with v2's.  Thresholds are v1's own validation choice
(item 0.9 / other 0.2); nothing here is tuned on the benchmark.  Only dev cases are loaded (devset.py).

OUT.json: per-case decisions (category, abstention, confidence, forced category, rulebook total and
answers, record sha256) plus cost and provenance; ``score_dev.py --v1 OUT.json`` adds it as arm ``v1``.
"""

from __future__ import annotations

import json
import os
import resource
import sys
import time

V1_THRESHOLDS = {"item": 0.9, "other": 0.2}


HERE = os.path.dirname(os.path.realpath(__file__))


def _inside(path: str, directory: str) -> bool:
    """True when ``path`` resolves to a file inside ``directory`` (a component-wise test, so
    ``/x/v1extra`` is not inside ``/x/v1``)."""
    p, d = os.path.realpath(path), os.path.realpath(directory)
    return os.path.commonpath([p, d]) == d


def main(argv: list[str]) -> None:
    v1dir, wpath, metap, xml_dir, outp = argv[1:6]
    # The split guard is imported FIRST, from arms/ only, before v1's directory is on sys.path: a
    # ``devset.py`` placed in the CLI-supplied v1 directory must not be able to shadow it.
    sys.path.insert(0, HERE)
    import devset as D
    if os.path.realpath(D.__file__) != os.path.join(HERE, "devset.py"):
        raise SystemExit(f"devset imported from {D.__file__}, not from arms/")
    sys.path.insert(0, os.path.abspath(v1dir))                         # v1's extractor modules next
    import adj106_core as C1
    import pipeline as P1

    if not _inside(C1.__file__, v1dir) or hasattr(C1, "LAYERS"):
        raise SystemExit("not v1's adj106_core")
    if not _inside(P1.__file__, v1dir):
        raise SystemExit(f"pipeline imported from {P1.__file__}, not from the v1 directory")
    with open(metap, encoding="utf-8") as fh:
        meta = json.load(fh)
    cases = D.load_dev_cases(D.xml_dir_reader(xml_dir))
    p = C1.load_weights(wpath)
    ex = P1.PointerExtractor(p, C1.weights_sha256(p), V1_THRESHOLDS, meta)
    ex.extract("warm-up text.")
    ex._cache.clear()
    out, times = {}, []
    for c in cases:
        t0, w0 = time.process_time(), time.time()
        r = P1.run_case(ex, c.text)
        times.append((time.process_time() - t0, time.time() - w0))
        d = r["decision"]
        out[c.pmcid] = dict(category=d["category"], abstain=d["abstain"], confidence=d["confidence"],
                            forced=d["category_if_forced"], score=r["rulebook"]["naranjo"]["score"],
                            answers=r["rulebook"]["naranjo"]["answers"], record_sha256=r["record_sha256"],
                            input_sha256=r["input"]["sha256"])
    res = dict(schema="adj106.phase3.v1_dev/1", decisions=out,
               cost=dict(param_count=C1.param_count(p), weights_sha256=C1.weights_sha256(p),
                         weights_file_sha256=C1.file_sha256(wpath), code_sha256=C1.code_sha256(),
                         pipeline_sha256=P1.pipeline_sha256(), thresholds=V1_THRESHOLDS,
                         cpu_s_per_doc_mean=round(sum(t for t, _ in times) / len(times), 3),
                         wall_s_per_doc_mean=round(sum(w for _, w in times) / len(times), 3),
                         peak_rss_mb=round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024, 1)))
    with open(outp, "w", encoding="utf-8") as fh:
        json.dump(res, fh, indent=1, sort_keys=True)
        fh.write("\n")
    print("v1 dev", len(out), "cases; weights", res["cost"]["weights_sha256"])


if __name__ == "__main__":
    main(sys.argv)
