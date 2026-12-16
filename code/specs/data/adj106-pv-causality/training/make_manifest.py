"""make_manifest.py -- count every committed data file and write data/manifest.json.

Counts are computed by reading the files (not copied from generator logs), so DATASET.md
numbers come from here.  Includes sha256 of every data file and of the canonical-text
helper copied from ADJ105.

``template_run`` pins the generator run the template tier came from (seed, n, noise profile, hard rate,
label-noise rate).  It is read off the records and must be one run with indexes ``0..n-1``; the verifier
then regenerates every template record with exactly these parameters (``verify_dataset.regeneration_problems``),
so no per-record number (seed, index, rate) is free.  ``phrasebank_sha256`` includes ``stats.json``;
``aux_sha256`` pins ``real_naranjo_stats.json`` (the real tier's per-PMCID hashes and search metadata) and
``phee_stats.json`` (the PHEE ingest's counts), and, when the phase-2c silver tier is built, its stats, the
pinned model outputs (``real_silver_llm.jsonl``) and the precision sample (``real_silver_precision.json``): with these, every file under ``data/`` is pinned, and the verifier
refuses any file there that is not (``verify_dataset.data_tree_problems``).
"""

from __future__ import annotations

import collections
import gzip
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE / "data"


def main() -> None:
    files = {}
    tiers: dict = {}
    runs: set[tuple] = set()
    indexes: list[int] = []
    for p in sorted(DATA.glob("*.jsonl.gz")):
        files[p.name] = hashlib.sha256(p.read_bytes()).hexdigest()
        with gzip.open(p, "rt", encoding="utf-8") as fh:
            for ln in fh:
                r = json.loads(ln)
                t = tiers.setdefault(r["tier"], {"records": collections.Counter(), "facts": collections.Counter(),
                                                 "predicates": collections.Counter()})
                t["records"][r["split"]] += 1
                if r["tier"] == "template":
                    prov = r["provenance"]
                    runs.add((prov["seed"], r["meta"]["noise"]["profile"], prov["hard_rate"], prov["label_noise"]["rate"]))
                    indexes.append(prov["index"])
                for f in r["facts"]:
                    key = f["predicate"] + (f"={f['value']}" if f.get("value") else "")
                    t["facts"][r["split"]] += 1
                    t["predicates"][key] += 1
    if len(runs) != 1 or indexes != list(range(len(indexes))):
        raise SystemExit(f"template tier is not one generator run with indexes 0..n-1: {sorted(runs)[:3]}")
    seed, noise, hard_rate, label_noise = runs.pop()
    template_run = {"seed": seed, "n": len(indexes), "noise": noise, "hard_rate": hard_rate, "label_noise": label_noise}
    pb = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted((DATA / "phrasebank").glob("*.jsonl.gz"))}
    pb["stats.json"] = hashlib.sha256((DATA / "phrasebank" / "stats.json").read_bytes()).hexdigest()
    excl = hashlib.sha256((HERE / "phrasebank" / "exclusions.json").read_bytes()).hexdigest()
    # the verifier's other trust anchors: per-PMCID canonical hashes and search metadata of the real tier
    # and the PHEE ingest's stats: every file under data/ is pinned (verify_dataset.data_tree_problems)
    aux_names = ["phee_stats.json", "real_naranjo_stats.json"]
    # the silver tier (README 12.6): its stats (ids, text hashes, search metadata) and the model outputs every label is
    # re-derived from; both are trust anchors of verify_dataset, so both are pinned
    aux_names += [n for n in ("real_silver_stats.json", "real_silver_llm.jsonl", "real_silver_precision.json") if (DATA / n).exists()]
    aux = {n: hashlib.sha256((DATA / n).read_bytes()).hexdigest() for n in aux_names}
    out = {"files_sha256": files, "phrasebank_sha256": pb, "template_run": template_run, "aux_sha256": aux, "exclusions_json_sha256": excl, "canon_py_sha256": hashlib.sha256((HERE / "canon.py").read_bytes()).hexdigest(),
           "tiers": {k: {"records": dict(v["records"]), "records_total": sum(v["records"].values()),
                         "facts_total": sum(v["facts"].values()), "facts_per_split": dict(v["facts"]),
                         "predicates": dict(sorted(v["predicates"].items()))} for k, v in sorted(tiers.items())}}
    (DATA / "manifest.json").write_text(json.dumps(out, indent=1, sort_keys=True) + "\n")
    for k, v in out["tiers"].items():
        print(k, v["records_total"], "records", v["facts_total"], "facts", v["records"])


if __name__ == "__main__":
    main()
