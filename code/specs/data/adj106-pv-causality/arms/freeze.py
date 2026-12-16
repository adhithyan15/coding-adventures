"""freeze.py -- write ``phase4_freeze.json``: everything phase 4 (the one-shot TEST run) must reuse
unchanged, by sha256.  Stdlib only; reads no benchmark case.

    python freeze.py OUT.json --dev-results results/phase3_dev.json

Phase 4 is valid only if, at its start, every hash below recomputes identically.  The one allowed
change is the case-selection predicate (``devset.is_dev`` -> a reviewed test loader); its file is
listed separately so the reviewer sees exactly what moved.
"""

from __future__ import annotations

import argparse
import json
import os
import sys

import llm_arms as L
import parse as PA

HERE = L.HERE
ROOT = os.path.dirname(HERE)

CODE = {
    "arms/llm_arms.py": os.path.join(HERE, "llm_arms.py"),
    "arms/parse.py": os.path.join(HERE, "parse.py"),
    "arms/run_arms.py": os.path.join(HERE, "run_arms.py"),
    "arms/score_dev.py": os.path.join(HERE, "score_dev.py"),
    "arms/v1_dev.py": os.path.join(HERE, "v1_dev.py"),
    "extractor/pipeline.py": os.path.join(ROOT, "extractor", "pipeline.py"),
    "extractor/adj106_core.py": os.path.join(ROOT, "extractor", "adj106_core.py"),
    "rulebook/naranjo.py": os.path.join(ROOT, "rulebook", "naranjo.py"),
    "training/common.py": os.path.join(ROOT, "training", "common.py"),
    "benchmark/canon.py": os.path.join(ROOT, "benchmark", "canon.py"),
}
SELECTOR = {"arms/devset.py": os.path.join(HERE, "devset.py")}
V2 = {"weights": os.path.join(ROOT, "extractor", "weights", "extractor_v2_step4000.npz"),
      "train_meta": os.path.join(ROOT, "extractor", "results", "train_meta.json"),
      "thresholds": os.path.join(ROOT, "extractor", "results", "thresholds.json")}
V1 = {"weights": os.path.join(ROOT, "extractor", "weights", "v1", "extractor_step4000.npz"),
      "train_meta": os.path.join(ROOT, "extractor", "results", "v1", "train_meta.json")}


def main(argv=None) -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("--dev-results", required=True)
    a = ap.parse_args(argv)
    with open(a.dev_results, encoding="utf-8") as fh:
        dev = json.load(fh)
    prov = dev.get("run_provenance", {})
    freeze = {
        "schema": "adj106.phase4_freeze/1",
        "statement": "Frozen after the phase-3 dev run. Phase 4 runs each arm ONCE on the test split with "
                     "exactly these prompts, decoding, gate thresholds, models and code. The only permitted "
                     "change is the case-selection predicate (the 'selector' file). No test case was run, "
                     "read or scored in phase 3.",
        "prompts": L.prompt_shas(),
        "chat_formats": L.CHAT_FORMATS,
        "mode_a_prefix": L.A_PREFIX,
        "schema_b": PA.schema_b(),
        "parse_limits": {"max_raw_chars": PA.MAX_RAW_CHARS, "max_quote_chars": PA.MAX_QUOTE_CHARS},
        "decoding": L.decoding_params(),
        "models": {k: {"repo": s.repo, "revision": s.revision, "file": s.filename, "sha256": s.sha256,
                       "license": s.license, "chat": s.chat} for k, s in L.MODELS.items()},
        "runtime": {m: p.get("runtime") for m, p in prov.items()},
        "execution": {"affinity": "taskset -c 1-3", "nice": 10, "n_threads": L.N_THREADS},
        "v2": {"role": "primary (ours)", "weights_file_sha256": L.sha256_file(V2["weights"]),
               "train_meta_sha256": L.sha256_file(V2["train_meta"]),
               "thresholds_file_sha256": L.sha256_file(V2["thresholds"]),
               "weights_sha256_params": dev.get("cost", {}).get("v2", {}).get("weights_sha256"),
               "thresholds": {"item": 0.9, "other": 0.5}, "min_conf": 0.0},
        "v1": {"role": "reference row (v1's own code at git c18254ff7df, run by arms/v1_dev.py)",
               "weights_file_sha256": L.sha256_file(V1["weights"]), "train_meta_sha256": L.sha256_file(V1["train_meta"]),
               "weights_sha256_params": dev.get("cost", {}).get("v1", {}).get("weights_sha256"),
               "code_sha256": dev.get("cost", {}).get("v1", {}).get("code_sha256"),
               "thresholds": {"item": 0.9, "other": 0.2}, "min_conf": 0.0},
        "gate": {"quote_locator": "pipeline.QuoteJsonExtractor (absent or ambiguous quote rejected)",
                 "span_check": "training/common.verify_span (strict, README 5)",
                 "abstention": "rulebook/naranjo.assess_naranjo (README 6.2) + malformed_output"},
        "arms_frozen": ["v2", "v1", "qwen-A", "qwen-B", "phi-A", "phi-B", "majority"],
        "not_frozen": ["*-B-firstocc (secondary sensitivity analysis)"],
        "code_sha256": {k: L.sha256_file(p) for k, p in CODE.items()},
        "selector_sha256": {k: L.sha256_file(p) for k, p in SELECTOR.items()},
        "dev_reference": {"decisions_sha256": dev.get("decisions_sha256"),
                          "phase3_dev_json_sha256": L.sha256_file(a.dev_results)},
    }
    freeze["freeze_sha256"] = L.sha256_hex(L.canon_json(freeze).encode())
    with open(a.out, "w", encoding="utf-8") as fh:
        json.dump(freeze, fh, indent=1, sort_keys=True, ensure_ascii=False)
        fh.write("\n")
    print(a.out, freeze["freeze_sha256"])


if __name__ == "__main__":
    sys.exit(main())
