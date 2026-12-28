"""CPU-only complete-coverage update with safe exact optimizer continuation.

The old million-note cache is immutable input, independently bound to its run
report and schema. Target labels are regenerated and the combined corpus is
audited again. An inference checkpoint alone is a warm start: exact continuation
also needs the optimizer leaves, exact plan, source identities and draw position.
"""
import argparse
import importlib.metadata
import io
import json
import os
import platform
import resource
import sys
import tempfile
import time
import zipfile
from pathlib import Path

import numpy as np

import core
from runtime import read, write_files
from pointer.contract import ATTRIBUTES
from pointer.experiment import evaluate, load_student_bytes, save_student
from pointer.network import encode, loss
from source_synth import app as original
from source_synth.train import grounded_score, mapped_array
from synthetic_reader.evaluate import summarize
from . import app, schedule

KEYS = ("x", "bio", *ATTRIBUTES)


def identity():
    return {**app.check_code(), **{"source_curriculum/" + n: core.digest(read(app.HERE / n))
            for n in ("train.py", "schedule.py", "required_capabilities.json")},
            "pointer/requirements-train.txt": core.digest(read(app.HERE.parent / "pointer/requirements-train.txt"))}


LOADED = identity()


def check_code():
    if identity() != LOADED:
        raise core.Invalid("curriculum training implementation changed")
    return LOADED


def runtime_identity():
    return {"python": platform.python_version(), "system": platform.system(), "machine": platform.machine(),
            "packages": {n: importlib.metadata.version(n) for n in ("numpy", "jax", "jaxlib", "optax", "chex")},
            "numeric_environment": {n: os.environ.get(n) for n in
                ("JAX_PLATFORMS", "XLA_FLAGS", "JAX_ENABLE_X64", "JAX_DEFAULT_MATMUL_PRECISION",
                 "OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS")}}


def checked_map(path, shape, expected):
    if original.file_hash(path) != expected:
        raise core.Invalid("cache hash changed")
    # Validate the NPY header and exact fixed allocation before mapping it.
    with path.open("rb") as f:
        version = np.lib.format.read_magic(f)
        if version != (1, 0):
            raise core.Invalid("unsupported cache header version")
        actual, fortran, dtype = np.lib.format.read_array_header_1_0(f)
        if actual != shape or fortran or dtype != np.dtype(np.int16) or path.stat().st_size != f.tell() + shape[0] * shape[1] * 2:
            raise core.Invalid("cache shape/dtype/byte allocation differs")
    return np.lib.format.open_memmap(path, mode="r")


def original_cache(base_run, base_raw, base_manifest, config, vocabulary):
    report_raw = read(base_run / "report.json")
    report = json.loads(report_raw)
    selected = report["selected_checkpoint"]
    if (type(selected.get("step")) is not int or not 1 <= selected["step"] <= 200000
            or selected.get("path") != f"step-{selected['step']:09d}"):
        raise core.Invalid("invalid original selected checkpoint path")
    checkpoint = base_run / selected["path"]
    _, cached_config, cached_vocabulary, cached_model = load_student_bytes(
        read(checkpoint / "manifest.json"), read(checkpoint / "weights.npz"))
    count = base_manifest["counts"]["train"]
    if (report["dataset"]["manifest_sha256"] != core.digest(base_raw) or report["code"] != base_manifest["code"]
            or cached_model["weights_sha256"] != report["selected_checkpoint"]["weights_sha256"]
            or report["training_records"] != count or set(report["cache"]) != set(KEYS)
            or cached_config != config or cached_vocabulary != vocabulary):
        raise core.Invalid("original cache/run/schema provenance differs")
    arrays = {k: checked_map(base_run / "cache" / (k + ".npy"), (count, config.context), report["cache"][k]) for k in KEYS}
    return arrays, {"report_sha256": core.digest(report_raw), "files": report["cache"]}


def targeted_cache(base, targets, output, base_manifest, manifest, catalog, cues, config, vocabulary, *, dataset_adapter=app):
    count = manifest["counts"]["train"]
    output.mkdir(mode=0o700)
    arrays = {k: mapped_array(output / (k + ".npy"), (count, config.context)) for k in KEYS}
    written, scanned = 0, 0
    with tempfile.TemporaryDirectory(prefix="owned-audit-", dir=output) as temp:
        index = original.Unique(Path(temp) / "combined.sqlite3")
        try:
            for split in ("train", "dev", "test"):
                for row in original.rows(base, base_manifest, catalog, cues, split):
                    if not index.accept(row):
                        raise core.Invalid("duplicate original rows in curriculum audit")
                    scanned += 1
                    if scanned % 100000 == 0:
                        print(json.dumps({"audited_original_notes": scanned}), flush=True)
            exclusions = getattr(dataset_adapter, "exclusions", None)
            if exclusions is not None:
                for row in exclusions(targets, manifest, catalog, cues):
                    if not index.accept(row):
                        raise core.Invalid("retained heldout exclusions overlap original data")
            for split in ("train", "dev", "test"):
                for row in dataset_adapter.rows(targets, manifest, catalog, cues, split):
                    if not index.accept(row):
                        raise core.Invalid("target overlaps original/heldout text or conflicts")
                    if split == "train":
                        x, ys = encode(row, vocabulary, config)
                        arrays["x"][written] = x
                        for k, values in ys.items():
                            arrays[k][written] = values
                        written += 1
            if written != count or index.counts() != manifest["combined_uniqueness"]:
                raise core.Invalid("combined audit/count differs")
        finally:
            index.close()
    for a in arrays.values():
        a.flush()
    hashes = {k: original.file_hash(output / (k + ".npy")) for k in KEYS}
    return {k: checked_map(output / (k + ".npy"), (count, config.context), hashes[k]) for k in KEYS}, hashes


def batch(base_arrays, target_arrays, indices, base_count):
    left = indices < base_count
    arrays = {}
    for key in KEYS:
        result = np.empty((len(indices), base_arrays[key].shape[1]), dtype=np.int32)
        result[left] = base_arrays[key][indices[left]]
        result[~left] = target_arrays[key][indices[~left] - base_count]
        arrays[key] = result
    return arrays["x"], {k: arrays[k] for k in KEYS if k != "x"}


def state_bytes(state, jax):
    leaves, _ = jax.tree_util.tree_flatten(state)
    buffer = io.BytesIO()
    np.savez(buffer, **{f"s{i:04d}": np.asarray(x) for i, x in enumerate(leaves)})
    return buffer.getvalue()


def restore_state(raw, template, step, jax):
    leaves, structure = jax.tree_util.tree_flatten(template)
    expected = {f"s{i:04d}": np.asarray(x) for i, x in enumerate(leaves)}
    if not isinstance(raw, bytes) or len(raw) > 64 * 1024 * 1024:
        raise core.Invalid("optimizer archive byte budget exceeded")
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        names = z.namelist()
        if (len(names) != len(expected) or set(names) != {n + ".npy" for n in expected}
                or sum(i.file_size for i in z.infolist()) > 64 * 1024 * 1024):
            raise core.Invalid("optimizer archive members differ")
        for name, value in expected.items():
            with z.open(name + ".npy") as f:
                if np.lib.format.read_magic(f) != (1, 0):
                    raise core.Invalid("unsupported optimizer numeric header")
                shape, fortran, dtype = np.lib.format.read_array_header_1_0(f)
                if (shape != value.shape or dtype != value.dtype or fortran
                        or z.getinfo(name + ".npy").file_size != f.tell() + value.nbytes):
                    raise core.Invalid("optimizer leaf shape/dtype differs")
    with np.load(io.BytesIO(raw), allow_pickle=False) as z:
        values = [z[name].copy() for name in expected]
    for value in values:
        if not np.isfinite(value).all() or (value.ndim == 0 and np.issubdtype(value.dtype, np.integer) and int(value) != step):
            raise core.Invalid("optimizer nonfinite value or step counter differs")
    return jax.tree_util.tree_unflatten(structure, values)


def better(best_entry, candidate):
    """Preserve the earlier model on a strict-score tie, including across resume."""
    def key(e):
        return tuple(e["dev"][k] for k in ("f1", "exact_record_accuracy", "precision"))
    return candidate["exposure"]["eligible"] and (best_entry is None or key(candidate) > key(best_entry))


def train(base, targets, base_run, parent, output, *, batch_size=32, tail_count=100000, seed=7259,
          checkpoint_every=5000, allow_assistant_synthetic=False, resume=None, stop_after=None,
          dataset_adapter=app):
    if not allow_assistant_synthetic:
        raise core.Invalid("targeted synthetic supervision requires explicit opt-in")
    if (type(checkpoint_every) is not int or checkpoint_every < 1
            or (stop_after is not None and (type(stop_after) is not int or stop_after < 1))):
        raise core.Invalid("invalid checkpoint/stop interval")
    def current_code():
        # A caller-owned adapter supplies a different audited corpus without
        # changing an imported module's globals or silently changing defaults.
        return {**check_code(), **dataset_adapter.check_code()}
    code = current_code()
    base_raw, target_raw = read(base / "manifest.json"), read(targets / "manifest.json")
    base_manifest, _, _ = original.load(base, manifest_raw=base_raw)
    manifest, catalog, cues = dataset_adapter.load(targets, base, manifest_raw=target_raw, base_raw=base_raw)
    parent_raw, weights_raw = read(parent / "manifest.json"), read(parent / "weights.npz")
    p, config, vocabulary, parent_manifest = load_student_bytes(parent_raw, weights_raw)
    base_count, target_count = base_manifest["counts"]["train"], manifest["counts"]["train"]
    order, plan = schedule.plan(np, base_count, target_count, tail_count, batch_size, seed)
    versions = runtime_identity()
    base_arrays, base_cache = original_cache(base_run, base_raw, base_manifest, config, vocabulary)
    output.mkdir(parents=True, mode=0o700)
    target_arrays, target_hashes = targeted_cache(base, targets, output / "cache", base_manifest, manifest, catalog, cues, config, vocabulary,
                                                dataset_adapter=dataset_adapter)
    dev = list(dataset_adapter.rows(targets, manifest, catalog, cues, "dev"))
    run_config = {"format": "full_corpus_curriculum_v1", "plan": plan, "code": code, "runtime": versions,
                  "base_manifest_sha256": core.digest(base_raw), "target_manifest_sha256": core.digest(target_raw),
                  "parent_manifest_sha256": core.digest(parent_raw), "parent_weights_sha256": core.digest(weights_raw),
                  "base_cache": base_cache, "target_cache": target_hashes, "learning_rate": 1e-4,
                  "checkpoint_every": checkpoint_every,
                  "selection_policy": "complete_coverage_then_raw_f1_exact_precision_earliest_tie",
                  "optimizer": "AdamW cosine alpha=.1, clip=1, weight_decay=.01; reset on warm start"}
    import jax
    import jax.numpy as jnp
    import optax
    if any(d.platform != "cpu" for d in jax.devices()):
        raise core.Invalid("curriculum trainer requires CPU devices")
    p = {k: jnp.asarray(v) for k, v in p.items()}
    optimizer = optax.chain(optax.clip_by_global_norm(1),
        optax.adamw(optax.cosine_decay_schedule(1e-4, plan["steps"], alpha=.1), weight_decay=.01))
    state, first_step = optimizer.init(p), 0
    if resume is not None:
        state_raw, checkpoint_raw, checkpoint_weights = read(resume / "state.json"), read(resume / "manifest.json"), read(resume / "weights.npz")
        saved = json.loads(state_raw)
        first_step = saved["step"]
        if (saved.get("format") != "safe_optimizer_checkpoint_v1" or saved.get("run_config") != run_config
                or type(first_step) is not int or not 0 < first_step < plan["steps"]
                or saved["manifest_sha256"] != core.digest(checkpoint_raw)
                or saved["weights_sha256"] != core.digest(checkpoint_weights)
                or saved["prefix_sha256"] != core.digest(order[:first_step * batch_size].tobytes())):
            raise core.Invalid("resume identity/plan/position differs")
        restored, rc, rv, rm = load_student_bytes(checkpoint_raw, checkpoint_weights)
        if rc != config or rv != vocabulary or rm["training"]["steps"] != first_step or rm["training"]["run_config"] != run_config:
            raise core.Invalid("resume model differs from optimizer lineage")
        raw = read(resume / "optimizer.npz")
        if core.digest(raw) != saved["optimizer_sha256"]:
            raise core.Invalid("optimizer checkpoint changed")
        state = restore_state(raw, state, first_step, jax)
        p = {k: jnp.asarray(v) for k, v in restored.items()}
        run_parent = {"state_sha256": core.digest(state_raw), "step": first_step, "kind": "exact_optimizer_continuation"}
    else:
        run_parent = {"kind": "warm_start_new_optimizer", "step": 0}
    write_files(output, {"config.json": core.canonical(run_config), "lineage.json": core.canonical(run_parent),
                        "original-manifest.json": base_raw, "targets-manifest.json": target_raw})

    @jax.jit
    def update(parameters, optimizer_state, bx, by):
        value, gradients = jax.value_and_grad(lambda q: loss(q, bx, by, config, jnp))(parameters)
        updates, optimizer_state = optimizer.update(gradients, optimizer_state, parameters)
        return optax.apply_updates(parameters, updates), optimizer_state, value

    last_step = min(plan["steps"], stop_after) if stop_after is not None else plan["steps"]
    if last_step <= first_step:
        raise core.Invalid("resume stop must follow checkpoint")
    checkpoints, best = [], None
    if resume is not None:
        initial_exposure = schedule.exposure(np, order, first_step * batch_size, base_count, target_count)
        if initial_exposure != rm["training"]["exposure"]:
            raise core.Invalid("resume exposure differs from deterministic plan")
        remembered = saved["selection_best"]
        if remembered is not None:
            # The best eligible model may predate the optimizer checkpoint.
            model_raw, model_weights = read(resume / "selection-best/manifest.json"), read(resume / "selection-best/weights.npz")
            if (core.digest(model_raw) != remembered["manifest_sha256"]
                    or core.digest(model_weights) != remembered["weights_sha256"]
                    or type(remembered["step"]) is not int or not 0 < remembered["step"] <= first_step):
                raise core.Invalid("remembered selection identity differs")
            bp, bc, bv, bm = load_student_bytes(model_raw, model_weights)
            expected_exposure = schedule.exposure(np, order, remembered["step"] * batch_size, base_count, target_count)
            if (bc != config or bv != vocabulary or bm["training"]["run_config"] != run_config
                    or bm["training"]["steps"] != remembered["step"] or not expected_exposure["eligible"]
                    or bm["training"]["exposure"] != expected_exposure or remembered["exposure"] != expected_exposure):
                raise core.Invalid("remembered selection coverage/configuration differs")
            score = evaluate(bp, config, vocabulary, dev, bm["training"]["selected_threshold"])[0]
            if any(v != remembered["dev"][k] for k, v in score.items() if k != "seconds"):
                raise core.Invalid("remembered development score cannot be reproduced")
            dest = output / "resume-best"
            write_files(dest, {"manifest.json": model_raw, "weights.npz": model_weights})
            entry = {"step": remembered["step"], "path": dest.name, "dev": score, "exposure": expected_exposure,
                     "weights_sha256": bm["weights_sha256"], "manifest_sha256": core.digest(model_raw)}
            checkpoints.append(entry)
            best = (dest, entry)
        elif initial_exposure["eligible"]:
            raise core.Invalid("eligible resume checkpoint lost selection history")
    started = time.perf_counter()
    for step in range(first_step + 1, last_step + 1):
        selected = order[(step - 1) * batch_size:step * batch_size]
        bx, by = batch(base_arrays, target_arrays, selected, base_count)
        p, state, value = update(p, state, bx, by)
        if step % 500 == 0 or step == last_step:
            print(json.dumps({"step": step, "steps": plan["steps"], "loss": float(value),
                              "seconds": time.perf_counter() - started,
                              "exposure": schedule.exposure(np, order, step * batch_size, base_count, target_count)}), flush=True)
        if step % checkpoint_every == 0 or step in {plan["coverage_step"], last_step}:
            if current_code() != code:
                raise core.Invalid("dataset adapter implementation changed")
            numeric = {k: np.asarray(v) for k, v in p.items()}
            scores = [evaluate(numeric, config, vocabulary, dev, t)[0] for t in (0.0, .5, .7)]
            chosen = max(scores, key=lambda s: (s["f1"], s["exact_record_accuracy"], s["precision"], -s["threshold"]))
            exposure = schedule.exposure(np, order, step * batch_size, base_count, target_count)
            metadata = {"tier": "assistant_synthetic_unreviewed", "clinical_validation": False,
                        "steps": step, "selected_threshold": chosen["threshold"], "run_config": run_config,
                        "examples_seen": exposure["draws"], "distinct_examples_seen": exposure["original_unique"] + exposure["target_unique"],
                        "exposure": exposure, "continuation": run_parent}
            dest = output / f"step-{step:09d}"
            model = save_student(dest, numeric, config, vocabulary, metadata)
            raw = state_bytes(state, jax)
            entry = {"step": step, "path": dest.name, "dev": chosen, "exposure": exposure,
                     "weights_sha256": model["weights_sha256"], "optimizer_sha256": core.digest(raw),
                     "manifest_sha256": core.digest(read(dest / "manifest.json"))}
            checkpoints.append(entry)
            if better(best[1] if best else None, entry):
                best = (dest, entry)
            remembered = None
            if best is not None:
                best_root, best_entry = best
                best_raw, best_weights = read(best_root / "manifest.json"), read(best_root / "weights.npz")
                write_files(dest / "selection-best", {"manifest.json": best_raw, "weights.npz": best_weights})
                remembered = {k: best_entry[k] for k in ("step", "dev", "exposure", "manifest_sha256", "weights_sha256")}
            state_record = {"format": "safe_optimizer_checkpoint_v1", "step": step, "run_config": run_config,
                            "optimizer_sha256": core.digest(raw), "manifest_sha256": entry["manifest_sha256"],
                            "weights_sha256": model["weights_sha256"], "prefix_sha256": core.digest(order[:step * batch_size].tobytes()),
                            "selection_best": remembered}
            write_files(dest, {"optimizer.npz": raw, "state.json": core.canonical(state_record)})
            write_files(output, {f"dev-{step:09d}.json": core.canonical({"checkpoint": entry, "thresholds": scores})})
            print(json.dumps({"checkpoint": entry}), flush=True)
    def verify_inputs():
        if current_code() != code:
            raise core.Invalid("dataset adapter implementation changed")
        if read(base / "manifest.json") != base_raw or read(targets / "manifest.json") != target_raw:
            raise core.Invalid("corpus manifests changed during training")
        for root, hashes in ((base_run / "cache", base_cache["files"]), (output / "cache", target_hashes)):
            for k, digest in hashes.items():
                if original.file_hash(root / (k + ".npy")) != digest:
                    raise core.Invalid("encoded cache changed during training")
    verify_inputs()
    usage = resource.getrusage(resource.RUSAGE_SELF)
    report = {"run_config": run_config, "continuation": run_parent, "checkpoints": checkpoints,
              "exposure": schedule.exposure(np, order, last_step * batch_size, base_count, target_count),
              "last_step": last_step, "clinical_validation": False,
              "resources": {"seconds": time.perf_counter() - started,
                            "peak_rss_bytes": usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024)}}
    if last_step < plan["steps"]:
        report["stage"] = "paused_before_final_selection"
        write_files(output, {"report.json": core.canonical(report)})
        return report
    if best is None:
        raise core.Invalid("no complete-coverage checkpoint available")
    selected_raw, selected_weights = read(best[0] / "manifest.json"), read(best[0] / "weights.npz")
    params, selected_config, selected_vocabulary, selected_manifest = load_student_bytes(selected_raw, selected_weights)
    if (core.digest(selected_raw) != best[1]["manifest_sha256"] or core.digest(selected_weights) != best[1]["weights_sha256"]
            or selected_config != config or selected_vocabulary != vocabulary
            or selected_manifest["training"]["steps"] != best[1]["step"]
            or selected_manifest["training"]["selected_threshold"] != best[1]["dev"]["threshold"]
            or selected_manifest["training"]["run_config"] != run_config
            or selected_manifest["training"]["exposure"] != best[1]["exposure"]):
        raise core.Invalid("evaluated reader differs from selected checkpoint identity")
    threshold = selected_manifest["training"]["selected_threshold"]
    parent_params, _, _, _ = load_student_bytes(parent_raw, weights_raw)
    comparisons = {}
    endpoints = [("fresh_test", list(dataset_adapter.rows(targets, manifest, catalog, cues, "test"))),
                 ("exposed_old_test", list(original.rows(base, base_manifest, catalog, cues, "test")))]
    regressions = getattr(dataset_adapter, "regressions", None)
    if regressions is not None:
        endpoints.extend(regressions(targets, manifest, catalog, cues))
    if len({name for name, _ in endpoints}) != len(endpoints):
        raise core.Invalid("duplicate evaluation endpoint labels")
    for label, examples in endpoints:
        for name, parameters, t in (("new", params, threshold), ("parent", parent_params, parent_manifest["training"]["selected_threshold"])):
            raw_score, raw_predictions = evaluate(parameters, config, vocabulary, examples, t)
            grounded, predictions = grounded_score(parameters, config, vocabulary, examples, t, catalog)
            comparisons[label + ":" + name] = {"raw": raw_score, "grounded": grounded}
            if label == "fresh_test":
                comparisons[label + ":" + name]["strata"] = {
                    stratum: {"raw": summarize([r["score"] for r in raw_predictions if r["record"]["evaluation_stratum"] == stratum]),
                              "grounded": summarize([r["score"] for r in predictions if r["record"]["evaluation_stratum"] == stratum])}
                    for stratum in sorted({r["evaluation_stratum"] for r in examples})}
            write_files(output, {label + "-" + name + "-raw.json": core.canonical(raw_predictions),
                                 label + "-" + name + "-grounded.json": core.canonical(predictions)})
    report.update(stage="complete", selected_checkpoint=best[1], comparisons=comparisons,
                  selected_exposure=best[1]["exposure"], selected_threshold=threshold,
                  evaluated_reader={"path": "selected-reader", "manifest_sha256": core.digest(selected_raw),
                                    "weights_sha256": core.digest(selected_weights)})
    report["resources"] = {"seconds": time.perf_counter() - started,
                           "peak_rss_bytes": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss * (1 if sys.platform == "darwin" else 1024)}
    verify_inputs()
    if read(best[0] / "manifest.json") != selected_raw or read(best[0] / "weights.npz") != selected_weights:
        raise core.Invalid("selected checkpoint changed during evaluation")
    write_files(output / "selected-reader", {"manifest.json": selected_raw, "weights.npz": selected_weights})
    write_files(output, {"report.json": core.canonical(report)})
    print(json.dumps({"final_report": report}), flush=True)
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for n in ("base", "targets", "base_run", "parent", "output"):
        parser.add_argument(n, type=Path)
    parser.add_argument("--batch-size", type=int, default=32)
    parser.add_argument("--tail-count", type=int, default=100000)
    parser.add_argument("--seed", type=int, default=7259)
    parser.add_argument("--checkpoint-every", type=int, default=5000)
    parser.add_argument("--allow-assistant-synthetic", action="store_true")
    parser.add_argument("--resume", type=Path)
    parser.add_argument("--stop-after", type=int)
    train(**vars(parser.parse_args()))
