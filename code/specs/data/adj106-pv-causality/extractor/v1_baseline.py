"""v1_baseline.py -- run the v1 extractor (one label layer, git c18254ff7df) on the CURRENT test splits and write its
records, so ``evaluate.py score`` can put v1 and v2 on the same documents and the same layered gold (README 10.6).

    python v1_baseline.py V1_EXTRACTOR_DIR V1_WEIGHTS.npz V1_SELECT.json OUT.jsonl.gz

V1_EXTRACTOR_DIR is a checkout of v1's ``extractor/`` whose parent also holds (copies of, or links to) this
checkout's ``training/`` and ``rulebook/``: v1's own code reads the data, the vocabulary and the rulebook from there.
``reproduce.sh`` builds it with ``git archive``.  v1's code is imported from that directory, never from this one, and
its thresholds come from v1's own validation selection (``V1_SELECT.json``); nothing here is tuned on test.
"""
import gzip
import json
import sys

if __name__ == "__main__":
    v1dir, wpath, selp, outp = sys.argv[1:5]
    sys.path.insert(0, v1dir)
    import adj106_core as C1  # v1's modules (the first entry of sys.path)
    import evaluate as EV1
    import pipeline as P1

    assert C1.__file__.startswith(v1dir.rstrip("/")), C1.__file__
    assert not hasattr(C1, "LAYERS"), "this is not v1's adj106_core"
    thr = json.load(open(selp))["selected"]["thresholds"]
    ex = EV1.make_extractor(wpath, thr)
    tests = {t: C1.load_split(t, "test") for t in ("template", "phee", "real_naranjo")}
    tests["real_narrative_only"] = [dict(r, text=EV1.narrative_only(r["text"])) for r in tests["real_naranjo"]]
    n = 0
    with gzip.open(outp, "wt", encoding="utf-8") as fh:
        for tier, docs in tests.items():
            for r in docs:
                fh.write(json.dumps(dict(tier=tier, doc_id=r["id"], record=P1.run_case(ex, r["text"])), sort_keys=True) + "\n")
                n += 1
    print("v1 weights", ex.weights_sha256, "code", C1.code_sha256(), "thresholds", thr, "records", n)
