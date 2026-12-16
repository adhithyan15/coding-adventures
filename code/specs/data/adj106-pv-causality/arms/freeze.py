"""freeze.py -- write and VERIFY ``phase4_freeze.json``: everything phase 4 (the one-shot TEST run)
must reuse unchanged, by sha256.  Reads no benchmark case.

    python freeze.py write  OUT.json --dev-results results/phase3_dev.json [--force-new-freeze]
    python freeze.py verify phase4_freeze.json [--model-dir MODELS] [--v1-dir V1_EXTRACTOR_DIR]
                            [--allow-partial] [--expect-selector SHA256]

Why a verifier, not just a writer
---------------------------------
A freeze file that nobody re-checks is a note, not a freeze.  ``verify_freeze`` recomputes every
value the freeze records from the files and modules as they are NOW and raises ``FreezeMismatch``
listing every difference.  Phase 4 calls it before it loads a model or opens a case.  What is
recomputed, and from what::

    recorded field                    recomputed from
    --------------------------------  ---------------------------------------------------------
    prompts (per file + bundle)       arms/prompts/*.txt, schema_b, chat formats, A prefix;
                                      and must equal arms/prompts/FROZEN.json
    chat_formats, mode_a_prefix,      the imported llm_arms / parse modules, whose source files
    schema_b, parse_limits, decoding  must themselves hash to the recorded code_sha256
    models (repo, revision, sha256)   llm_arms.MODELS; with --model-dir also the GGUF bytes
                                      (hashed in 1 MiB chunks)
    code_sha256, selector_sha256      the bytes of every listed file
    v2 / v1 weights, meta, thresholds weights / train_meta / thresholds.json bytes; parameter
                                      digest from the .npz arrays (numpy); thresholds also from
                                      score_dev.V2_THRESHOLDS / v1_dev.V1_THRESHOLDS (read with ast)
    v1 code_sha256                    with --v1-dir: v1's adj106_core.py bytes
    runtime                           the dev results; with llama_cpp importable also its version
    dev_reference                     results/phase3_dev.json and phase3_dev_decisions.jsonl bytes
    freeze_sha256                     the freeze file's own content

A check that could not run (no --model-dir, no --v1-dir, no llama_cpp) is listed in
``not_checked``; it is never reported as passed.  The CLI prints ``VERIFIED`` only when nothing is
left unchecked, and otherwise exits 3 unless ``--allow-partial`` is given.  Called as a function,
``verify_freeze`` RAISES on a partial check unless ``allow_partial=True`` is passed, so a phase-4
runner that ignores the returned dict cannot proceed on a partial verification.  The CLI always checks
the files next to this script (there is no ``--root``: an alternate root would let a pristine copy
vouch for a tampered checkout); tests call ``verify_freeze(root=...)`` on scratch copies directly.

Writing a freeze is deliberate: ``write`` refuses to replace an existing file unless
``--force-new-freeze`` is given, and it verifies what it wrote.  The one change phase 4 may make is
the case-selection predicate (``devset.is_dev`` -> a reviewed test loader); its file is listed
separately (``selector_sha256``) so the reviewer sees exactly what moved, and ``verify`` reports a
change there as an error unless the new selector's exact sha256 is given with ``--expect-selector``
(a pre-reviewed value, so the one permitted change cannot be swapped for another).
"""

from __future__ import annotations

import argparse
import ast
import hashlib
import json
import os
import sys

import llm_arms as L
import parse as PA

HERE = os.path.dirname(os.path.realpath(__file__))
ROOT = os.path.dirname(HERE)

SCHEMA = "adj106.phase4_freeze/1"
V2_ROLE = "primary (ours)"
V1_ROLE = "reference row (v1's own code at git c18254ff7df, run by arms/v1_dev.py)"


class FreezeMismatch(RuntimeError):
    """Raised by ``verify_freeze``; ``problems`` lists every difference found."""

    def __init__(self, problems: list[str]):
        super().__init__("phase-4 freeze does not verify:\n  " + "\n  ".join(problems))
        self.problems = problems


def layout(root: str = ROOT) -> dict:
    """Every file the freeze pins, under one ADJ106 directory ``root`` (tests use a copy)."""
    j = os.path.join
    arms = j(root, "arms")
    return {
        "code": {
            "arms/freeze.py": j(arms, "freeze.py"),
            "arms/llm_arms.py": j(arms, "llm_arms.py"),
            "arms/parse.py": j(arms, "parse.py"),
            "arms/run_arms.py": j(arms, "run_arms.py"),
            "arms/score_dev.py": j(arms, "score_dev.py"),
            "arms/v1_dev.py": j(arms, "v1_dev.py"),
            "extractor/pipeline.py": j(root, "extractor", "pipeline.py"),
            "extractor/adj106_core.py": j(root, "extractor", "adj106_core.py"),
            "rulebook/naranjo.py": j(root, "rulebook", "naranjo.py"),
            "training/common.py": j(root, "training", "common.py"),
            "benchmark/canon.py": j(root, "benchmark", "canon.py"),
        },
        "selector": {"arms/devset.py": j(arms, "devset.py")},
        "v2": {"weights": j(root, "extractor", "weights", "extractor_v2_step4000.npz"),
               "train_meta": j(root, "extractor", "results", "train_meta.json"),
               "thresholds": j(root, "extractor", "results", "thresholds.json")},
        "v1": {"weights": j(root, "extractor", "weights", "v1", "extractor_step4000.npz"),
               "train_meta": j(root, "extractor", "results", "v1", "train_meta.json")},
        "prompt_dir": j(arms, "prompts"),
        "frozen_prompts": j(arms, "prompts", "FROZEN.json"),
        "dev_results": j(arms, "results", "phase3_dev.json"),
        "decisions": j(arms, "results", "phase3_dev_decisions.jsonl"),
    }


def module_literal(path: str, name: str):
    """The literal value of a top-level ``NAME = <literal>`` in a source file, read with ``ast``
    (the file is parsed, never imported or executed)."""
    with open(path, "rb") as fh:
        tree = ast.parse(fh.read(), path)
    for node in tree.body:
        if isinstance(node, ast.Assign) and [getattr(t, "id", None) for t in node.targets] == [name]:
            return ast.literal_eval(node.value)
        if isinstance(node, ast.AnnAssign) and getattr(node.target, "id", None) == name and node.value:
            return ast.literal_eval(node.value)
    raise ValueError(f"{path}: no top-level literal {name}")


def npz_params_sha256(path: str) -> str:
    """``adj106_core.weights_sha256`` recomputed from the .npz arrays with numpy only (no jax):
    sorted parameter names, each name + shape + contiguous bytes."""
    import numpy as np

    h = hashlib.sha256()
    with np.load(path, allow_pickle=False) as z:
        for k in sorted(z.files):
            v = z[k]
            h.update(k.encode() + str(v.shape).encode())
            h.update(np.ascontiguousarray(v).tobytes())
    return h.hexdigest()


def thresholds_of(lay: dict) -> tuple[dict, dict]:
    """(v2, v1) gate thresholds, read from the files that decide them.  v2's must agree between
    ``extractor/results/thresholds.json`` and ``score_dev.V2_THRESHOLDS``."""
    with open(lay["v2"]["thresholds"], encoding="utf-8") as fh:
        v2 = json.load(fh)
    in_code = module_literal(lay["code"]["arms/score_dev.py"], "V2_THRESHOLDS")
    if v2 != in_code:
        raise ValueError("extractor/results/thresholds.json differs from score_dev.V2_THRESHOLDS")
    return v2, module_literal(lay["code"]["arms/v1_dev.py"], "V1_THRESHOLDS")


def build_freeze(dev_results: str, root: str = ROOT) -> dict:
    """The freeze record for the code, prompts and weights as they are now (with ``freeze_sha256``)."""
    lay = layout(root)
    with open(dev_results, encoding="utf-8") as fh:
        dev = json.load(fh)
    prov = dev.get("run_provenance", {})
    cost = dev.get("cost", {})
    v2_thr, v1_thr = thresholds_of(lay)
    freeze = {
        "schema": SCHEMA,
        "statement": "Frozen after the phase-3 dev run. Phase 4 runs each arm ONCE on the test split with "
                     "exactly these prompts, decoding, gate thresholds, models and code. The only permitted "
                     "change is the case-selection predicate (the 'selector' file). No test case was run, "
                     "read or scored in phase 3. Phase 4 must run 'freeze.py verify' first.",
        "prompts": L.prompt_shas(lay["prompt_dir"]),
        "chat_formats": L.CHAT_FORMATS,
        "mode_a_prefix": L.A_PREFIX,
        "schema_b": PA.schema_b(),
        "parse_limits": {"max_raw_chars": PA.MAX_RAW_CHARS, "max_quote_chars": PA.MAX_QUOTE_CHARS},
        "decoding": L.decoding_params(),
        "models": {k: {"repo": s.repo, "revision": s.revision, "file": s.filename, "sha256": s.sha256,
                       "license": s.license, "chat": s.chat} for k, s in L.MODELS.items()},
        "runtime": {m: p.get("runtime") for m, p in prov.items()},
        "execution": {"affinity": "taskset -c 1-3", "nice": 10, "n_threads": L.N_THREADS},
        "v2": {"role": V2_ROLE, "weights_file_sha256": L.sha256_file(lay["v2"]["weights"]),
               "train_meta_sha256": L.sha256_file(lay["v2"]["train_meta"]),
               "thresholds_file_sha256": L.sha256_file(lay["v2"]["thresholds"]),
               "weights_sha256_params": cost.get("v2", {}).get("weights_sha256"),
               "thresholds": v2_thr, "min_conf": 0.0},
        "v1": {"role": V1_ROLE,
               "weights_file_sha256": L.sha256_file(lay["v1"]["weights"]),
               "train_meta_sha256": L.sha256_file(lay["v1"]["train_meta"]),
               "weights_sha256_params": cost.get("v1", {}).get("weights_sha256"),
               "code_sha256": cost.get("v1", {}).get("code_sha256"),
               "thresholds": v1_thr, "min_conf": 0.0},
        "gate": {"quote_locator": "pipeline.QuoteJsonExtractor (absent or ambiguous quote rejected)",
                 "span_check": "training/common.verify_span (strict, README 5)",
                 "abstention": "rulebook/naranjo.assess_naranjo (README 6.2) + malformed_output"},
        "arms_frozen": ["v2", "v1", "qwen-A", "qwen-B", "phi-A", "phi-B", "majority"],
        "not_frozen": ["*-B-firstocc (secondary sensitivity analysis)"],
        "code_sha256": {k: L.sha256_file(p) for k, p in lay["code"].items()},
        "selector_sha256": {k: L.sha256_file(p) for k, p in lay["selector"].items()},
        "dev_reference": {"decisions_sha256": dev.get("decisions_sha256"),
                          "phase3_dev_json_sha256": L.sha256_file(dev_results)},
    }
    freeze["freeze_sha256"] = self_sha(freeze)
    return freeze


def self_sha(freeze: dict) -> str:
    return L.sha256_hex(L.canon_json({k: v for k, v in freeze.items() if k != "freeze_sha256"}).encode())


def _diff(path: str, want, got, out: list[str]) -> None:
    """Every leaf where the recorded value ``want`` and the recomputed ``got`` differ."""
    if isinstance(want, dict) and isinstance(got, dict):
        for k in sorted(set(want) | set(got), key=str):
            if k not in got:
                out.append(f"{path}.{k}: recorded but not recomputed")
            elif k not in want:
                out.append(f"{path}.{k}: recomputed but not recorded")
            else:
                _diff(f"{path}.{k}", want[k], got[k], out)
    elif type(want) is not type(got) or want != got:
        out.append(f"{path}: recorded {json.dumps(want)[:120]} != now {json.dumps(got)[:120]}")


def verify_freeze(path: str, *, root: str = ROOT, dev_results: str | None = None, model_dir: str | None = None,
                  v1_dir: str | None = None, expect_selector: str | None = None,
                  allow_partial: bool = False) -> dict:
    """Recompute everything ``path`` records; raise ``FreezeMismatch`` on any difference.

    Returns ``{"freeze_sha256", "checked", "not_checked", "selector_changed"}``.  ``not_checked`` names
    the checks that could not run with the arguments given; they are NOT passes, and unless
    ``allow_partial`` is true a non-empty ``not_checked`` raises ``FreezeMismatch``.  A changed selector
    is accepted only when every changed selector file now hashes to ``expect_selector``."""
    lay = layout(root)
    problems: list[str] = []
    checked: list[str] = []
    not_checked: list[str] = []
    with open(path, encoding="utf-8") as fh:
        rec = json.load(fh)
    if not isinstance(rec, dict) or rec.get("schema") != SCHEMA:
        raise FreezeMismatch([f"not a {SCHEMA} record"])

    # 1. the record is intact
    if rec.get("freeze_sha256") != self_sha(rec):
        problems.append("freeze_sha256: the freeze file was edited after it was written")
    checked.append("freeze_sha256")

    # 2. the dev results it was built from are the committed ones
    dev_results = dev_results or lay["dev_results"]
    if L.sha256_file(dev_results) != rec.get("dev_reference", {}).get("phase3_dev_json_sha256"):
        problems.append("dev_reference.phase3_dev_json_sha256: results/phase3_dev.json changed")
    with open(dev_results, encoding="utf-8") as fh:
        dev = json.load(fh)
    if L.sha256_file(lay["decisions"]) != dev.get("decisions_sha256"):
        problems.append("dev_reference.decisions_sha256: results/phase3_dev_decisions.jsonl changed")
    checked.append("dev_reference")

    # 3. rebuild the whole record from the live files and modules and compare every leaf
    try:
        now = build_freeze(dev_results, root)
    except (OSError, ValueError) as e:
        raise FreezeMismatch(problems + [f"cannot recompute the freeze: {e}"]) from e
    diffs: list[str] = []
    _diff("freeze", {k: v for k, v in rec.items() if k != "freeze_sha256"},
          {k: v for k, v in now.items() if k != "freeze_sha256"}, diffs)
    selector_changed = [d for d in diffs if d.startswith("freeze.selector_sha256")]
    if selector_changed and expect_selector is not None:
        live = {rel: L.sha256_file(fp) for rel, fp in lay["selector"].items()}
        changed_files = {rel for rel in live if any(d.startswith(f"freeze.selector_sha256.{rel}") for d in diffs)}
        if changed_files and all(live[rel] == expect_selector for rel in changed_files):
            diffs = [d for d in diffs if d not in selector_changed]
        else:
            problems.append(f"selector: changed, but not to the expected sha256 {expect_selector}")
    problems += diffs
    checked += ["prompts", "chat_formats", "mode_a_prefix", "schema_b", "parse_limits", "decoding", "models (pins)",
                "code_sha256", "selector_sha256", "v2", "v1", "runtime (vs dev results)", "statement"]

    # 4. the prompt freeze record agrees
    with open(lay["frozen_prompts"], encoding="utf-8") as fh:
        frozen_prompts = json.load(fh).get("shas")
    if frozen_prompts != rec.get("prompts"):
        problems.append("prompts: arms/prompts/FROZEN.json disagrees with the freeze")
    checked.append("prompts/FROZEN.json")

    # 5. the modules whose constants were compared are the files whose bytes were hashed
    for key, mod in (("arms/llm_arms.py", L), ("arms/parse.py", PA)):
        if L.sha256_file(mod.__file__) != rec.get("code_sha256", {}).get(key):
            problems.append(f"{key}: the imported module ({mod.__file__}) is not the frozen file")
    checked.append("imported modules == frozen files")

    # 6. independent recomputation of values the freeze took from the dev results
    cost = dev.get("cost", {})
    for arm in ("v2", "v1"):
        want = rec.get(arm, {})
        try:
            got = npz_params_sha256(lay[arm]["weights"])
        except ImportError:
            not_checked.append(f"{arm}.weights_sha256_params (numpy not importable)")
        else:
            if got != want.get("weights_sha256_params"):
                problems.append(f"{arm}.weights_sha256_params: the .npz arrays hash to {got}")
            checked.append(f"{arm}.weights_sha256_params (from the .npz arrays)")
        if cost.get(arm, {}).get("weights_file_sha256") != want.get("weights_file_sha256"):
            problems.append(f"{arm}: the dev run used weights {cost.get(arm, {}).get('weights_file_sha256')}")
        if cost.get(arm, {}).get("thresholds") != want.get("thresholds"):
            problems.append(f"{arm}: the dev run used thresholds {cost.get(arm, {}).get('thresholds')}")
    if cost.get("v2", {}).get("code_sha256") != rec.get("code_sha256", {}).get("extractor/adj106_core.py"):
        problems.append("v2: the dev run's extractor code is not the frozen extractor/adj106_core.py")
    checked.append("dev run used the frozen weights, thresholds and v2 code")
    if v1_dir is None:
        not_checked.append("v1.code_sha256 (pass --v1-dir)")
    else:
        if L.sha256_file(os.path.join(v1_dir, "adj106_core.py")) != rec.get("v1", {}).get("code_sha256"):
            problems.append("v1.code_sha256: v1's adj106_core.py differs")
        checked.append("v1.code_sha256")

    # 7. the model files themselves (several GB each; hashed in chunks)
    if model_dir is None:
        not_checked.append("model file bytes (pass --model-dir)")
    else:
        for k, m in sorted(rec.get("models", {}).items()):
            p = os.path.join(model_dir, m["file"])
            if not os.path.isfile(p):
                problems.append(f"models.{k}: {m['file']} not found in --model-dir")
            elif L.sha256_file(p) != m["sha256"]:
                problems.append(f"models.{k}: {m['file']} does not hash to the frozen sha256")
        checked.append("model file bytes")

    # 8. the llama.cpp runtime, where it is importable
    try:
        import llama_cpp
    except ImportError:
        not_checked.append("llama_cpp_python version (llama_cpp not importable)")
    else:
        for m, r in sorted(rec.get("runtime", {}).items()):
            if (r or {}).get("llama_cpp_python") != llama_cpp.__version__:
                problems.append(f"runtime.{m}: llama_cpp_python {llama_cpp.__version__} != frozen")
        checked.append("llama_cpp_python version")

    if problems:
        raise FreezeMismatch(problems)
    if not_checked and not allow_partial:
        raise FreezeMismatch([f"partial verification, not checked: {c}" for c in not_checked])
    return {"freeze_sha256": rec["freeze_sha256"], "checked": checked, "not_checked": not_checked,
            "selector_changed": selector_changed}


def write_freeze(out: str, dev_results: str, *, root: str = ROOT, force_new_freeze: bool = False) -> dict:
    """Write a new freeze; refuses to replace an existing file unless ``force_new_freeze``."""
    freeze = build_freeze(dev_results, root)
    text = json.dumps(freeze, indent=1, sort_keys=True, ensure_ascii=False) + "\n"
    try:
        with open(out, "w" if force_new_freeze else "x", encoding="utf-8") as fh:
            fh.write(text)
    except FileExistsError:
        raise SystemExit(f"{out} exists: a freeze is never overwritten silently "
                         "(pass --force-new-freeze to replace it deliberately)") from None
    verify_freeze(out, root=root, dev_results=dev_results, allow_partial=True)
    return freeze


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    w = sub.add_parser("write", help="write a new freeze (refuses to overwrite)")
    w.add_argument("out")
    w.add_argument("--dev-results", required=True)
    w.add_argument("--force-new-freeze", action="store_true", help="replace an existing freeze file")
    v = sub.add_parser("verify", help="recompute everything a freeze records; non-zero exit on any mismatch")
    v.add_argument("freeze")
    v.add_argument("--dev-results", default=None)
    v.add_argument("--model-dir", default=None, help="also hash the pinned GGUF files")
    v.add_argument("--v1-dir", default=None, help="v1's extractor directory (git archive of c18254ff7df)")
    v.add_argument("--allow-partial", action="store_true", help="exit 0 even if some checks could not run")
    v.add_argument("--expect-selector", default=None, metavar="SHA256",
                   help="accept a changed case-selection file only if it now hashes to exactly this (pre-reviewed) value")
    a = ap.parse_args(argv)
    if a.cmd == "write":
        f = write_freeze(a.out, a.dev_results, force_new_freeze=a.force_new_freeze)
        print(a.out, f["freeze_sha256"])
        return 0
    try:
        r = verify_freeze(a.freeze, dev_results=a.dev_results, model_dir=a.model_dir, v1_dir=a.v1_dir,
                          expect_selector=a.expect_selector, allow_partial=True)
    except FreezeMismatch as e:
        print(e, file=sys.stderr)
        return 1
    print("root        ", os.path.realpath(ROOT))
    print("freeze      ", os.path.realpath(a.freeze))
    for c in r["checked"]:
        print("checked     ", c)
    for c in r["not_checked"]:
        print("NOT CHECKED ", c)
    for c in r["selector_changed"]:
        print("SELECTOR    ", c)
    if r["not_checked"]:
        print("VERIFIED-PARTIAL", r["freeze_sha256"])
        return 0 if a.allow_partial else 3
    print("VERIFIED", r["freeze_sha256"])
    return 0


if __name__ == "__main__":
    sys.exit(main())
