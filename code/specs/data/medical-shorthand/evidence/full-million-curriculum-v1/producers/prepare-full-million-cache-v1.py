"""Portable application: rebuild the published original cache without retraining.

Run with the frozen runtime on PYTHONPATH. This writes a fresh private wrapper
containing the exact old report/checkpoint and a regenerated signed cache. All
nine cache hashes must match the original report before it is usable by the new
trainer. Original inputs are never rewritten. No model inference is performed.
"""

import argparse
import json
from pathlib import Path

import core
from runtime import read, write_files
from pointer.contract import ATTRIBUTES
from pointer.experiment import load_student_bytes
from source_synth import app
from source_synth.train import cache


def prepare(base, report_path, reader, output):
    producer = read(Path(__file__))
    implementation = app.check_code()
    base_raw, report_raw = read(base / "manifest.json"), read(report_path)
    manifest, catalog, cues = app.load(base, manifest_raw=base_raw)
    report = json.loads(report_raw)
    model_raw, weights = read(reader / "manifest.json"), read(reader / "weights.npz")
    _, config, vocabulary, model = load_student_bytes(model_raw, weights)
    selected = report["selected_checkpoint"]
    if (
        report["dataset"]["manifest_sha256"] != core.digest(base_raw)
        or report["code"] != implementation
        or report["training_records"] != manifest["counts"]["train"]
        or set(report["cache"]) != {"x", "bio", *ATTRIBUTES}
        or type(selected.get("step")) is not int
        or not 1 <= selected["step"] <= 200000
        or selected.get("path") != f"step-{selected['step']:09d}"
        or model["weights_sha256"] != selected["weights_sha256"]
        or model["training"]["steps"] != selected["step"]
        or config.context != manifest["context"]
    ):
        raise core.Invalid("cache preparation authority/model identity differs")
    output.mkdir(parents=True, mode=0o700)
    arrays, hashes = cache(
        base, output / "cache", manifest, catalog, cues, vocabulary, config
    )
    if hashes != report["cache"]:
        raise core.Invalid(
            "regenerated original cache does not match its published hashes"
        )
    if (
        read(Path(__file__)) != producer
        or app.check_code() != implementation
        or read(base / "manifest.json") != base_raw
        or read(report_path) != report_raw
        or read(reader / "manifest.json") != model_raw
        or read(reader / "weights.npz") != weights
    ):
        raise core.Invalid("cache preparation inputs changed")
    record = {
        "format": "reconstructed_original_cache_v1",
        "producer_sha256": core.digest(producer),
        "base_manifest_sha256": core.digest(base_raw),
        "report_sha256": core.digest(report_raw),
        "model_manifest_sha256": core.digest(model_raw),
        "weights_sha256": core.digest(weights),
        "cache": hashes,
        "rows": len(arrays["x"]),
        "code": implementation,
        "model_calls": 0,
        "clinical_validation": False,
    }
    write_files(
        output / selected["path"], {"manifest.json": model_raw, "weights.npz": weights}
    )
    write_files(
        output,
        {
            "dataset.json": base_raw,
            "report.json": report_raw,
            "cache-preparation.json": core.canonical(record),
        },
    )
    return record


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("base", "report_path", "reader", "output"):
        parser.add_argument(name, type=Path)
    print(json.dumps(prepare(**vars(parser.parse_args()))), flush=True)
