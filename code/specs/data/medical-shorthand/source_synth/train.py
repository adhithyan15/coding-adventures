"""CPU adaptation over verified shards and a bounded signed-int16 disk cache.

The existing byte transformer, loss and inference format are reused unchanged.
Only minibatches enter JAX. Cache labels must be signed: -1 masks padding and
non-frame bytes, and converting it to an unsigned value would corrupt the loss.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import resource
import sys
import tempfile
import time
from pathlib import Path

import numpy as np

import core
from runtime import read, write_files
from pointer import contract as contract
from pointer.experiment import evaluate, load_student, load_student_bytes, save_student
from pointer.network import Config, encode, initialize, loss
from pointer.warmstart import carry_forward
from synthetic_reader.normalization import make_table, normalize
from .app import Unique, check_code, file_hash, load, open_new, rows


def mapped_array(path, shape):
    # The exclusive file is created under a fresh private cache root. NumPy
    # opens it only after its fixed header and exact byte length are written.
    with open_new(path) as f:
        np.lib.format.write_array_header_1_0(f, {"descr": np.dtype(np.int16).str, "fortran_order": False, "shape": shape})
        f.truncate(f.tell() + int(np.prod(shape)) * 2)
    return np.lib.format.open_memmap(path, mode="r+")


def cache(dataset, destination, manifest, catalog, cues, vocabulary, config):
    count = sum(e["rows"] for e in manifest["files"].values() if e["split"] == "train")
    if not 128 <= count <= 2000000:
        raise core.Invalid("training row allocation budget exceeded")
    destination.mkdir(mode=0o700)
    arrays = {k: mapped_array(destination / (k + ".npy"), (count, config.context))
              for k in ("x", "bio", *contract.ATTRIBUTES)}
    observed = {k: set() for k in contract.ATTRIBUTES}
    n = 0
    with tempfile.TemporaryDirectory(prefix="owned-audit-", dir=destination) as temp:
        index = Unique(Path(temp) / "audit.sqlite3")
        try:
            for row in rows(dataset, manifest, catalog, cues, "train"):
                if not index.accept(row):
                    raise core.Invalid("duplicate/conflicting training rows")
                x, ys = encode(row, vocabulary, config)
                arrays["x"][n] = x
                for k, y in ys.items():
                    arrays[k][n] = y
                for item in row["items"]:
                    for k in observed:
                        observed[k].add(item[k])
                n += 1
                if n % 50000 == 0:
                    print(json.dumps({"cache_rows": n, "total": count}), flush=True)
            for split in ("dev", "test"):
                for row in rows(dataset, manifest, catalog, cues, split):
                    if not index.accept(row):
                        raise core.Invalid("held-out text crossed partitions or is duplicated")
            if index.counts() != manifest["uniqueness"]:
                raise core.Invalid("corpus global uniqueness audit differs")
        finally:
            index.close()
    if n != count or {k: sorted(v) for k, v in observed.items()} != manifest["train_schema"]:
        raise core.Invalid("training schema/count differs from audited rows")
    for value in arrays.values():
        value.flush()
    identities = {k: file_hash(destination / (k + ".npy")) for k in arrays}
    return {k: np.lib.format.open_memmap(destination / (k + ".npy"), mode="r") for k in arrays}, identities


def grounded_score(parameters, config, vocabulary, examples, threshold, catalog):
    from pointer.experiment import extract
    from synthetic_reader.evaluate import summarize
    table = make_table(catalog)
    scores, predictions = [], []
    for row in examples:
        source = row["text"].encode()
        raw, withheld = extract(parameters, config, vocabulary, source, threshold)
        grounded, resolution = normalize(source, raw, table)
        score = contract.scores(source, row["items"], grounded)
        scores.append(score)
        predictions.append({"record": row, "raw": raw, "grounded": grounded, "normalization": resolution,
                            "withheld": withheld, "score": score})
    return summarize(scores), predictions


def train(dataset, output, initial_student, *, steps=12000, batch_size=32, checkpoint_every=2000,
          seed=7241, allow_assistant_synthetic=False):
    if not allow_assistant_synthetic:
        raise core.Invalid("assistant synthetic training requires explicit opt-in")
    if (any(type(v) is not int for v in (steps, batch_size, checkpoint_every, seed))
            or not 1 <= steps <= 200000 or not 1 <= batch_size <= 128
            or not 1 <= checkpoint_every <= steps or not 0 <= seed < 2**31):
        raise core.Invalid("invalid source-informed training settings")
    code = check_code()
    manifest_raw = read(dataset / "manifest.json")
    manifest, catalog, cues = load(dataset, manifest_raw=manifest_raw)
    parent_raw, weights_raw = read(initial_student / "manifest.json"), read(initial_student / "weights.npz")
    old_p, old_c, old_v, old_m = load_student_bytes(parent_raw, weights_raw)
    vocabulary = {k: sorted(set(manifest["train_schema"][k]) | set(old_v[k])) for k in contract.ATTRIBUTES}
    contract.check_schema(vocabulary)
    config = Config(**old_c.__dict__)
    if config.context != manifest["context"]:
        raise core.Invalid("warm-start context differs")
    dev = list(rows(dataset, manifest, catalog, cues, "dev"))
    if not 16 <= len(dev) <= 4096:
        raise core.Invalid("development budget exceeded")
    output.mkdir(parents=True, exist_ok=False, mode=0o700)
    arrays, cache_ids = cache(dataset, output / "cache", manifest, catalog, cues, vocabulary, config)
    count = len(arrays["x"])
    parameters = carry_forward(initialize(config, vocabulary, seed), config, vocabulary, old_p, old_c, old_v)
    starting, _ = evaluate(parameters, config, vocabulary, dev, old_m["training"]["selected_threshold"])
    initialization = {"kind": "local_student_update", "weights_sha256": core.digest(weights_raw),
                      "manifest_sha256": core.digest(parent_raw), "optimizer": "new AdamW; not exact resume"}
    write_files(output, {"starting-dev.json": core.canonical(starting), "initialization.json": core.canonical(initialization),
                        "dataset.json": manifest_raw, "cache-hashes.json": core.canonical(cache_ids)})
    import jax
    import jax.numpy as jnp
    import optax
    if any(d.platform != "cpu" for d in jax.devices()):
        raise core.Invalid("this adapter is explicitly CPU-only")
    parameters = {k: jnp.asarray(v) for k, v in parameters.items()}
    schedule = optax.cosine_decay_schedule(3e-4, steps, alpha=.1)
    optimizer = optax.chain(optax.clip_by_global_norm(1), optax.adamw(schedule, weight_decay=.01))
    state = optimizer.init(parameters)

    @jax.jit
    def update(p, state, bx, by):
        value, gradients = jax.value_and_grad(lambda q: loss(q, bx, by, config, jnp))(p)
        updates, state = optimizer.update(gradients, state, p)
        return optax.apply_updates(p, updates), state, value

    rng = np.random.default_rng(seed)
    order, at, epochs = rng.permutation(count), 0, 0
    seen = np.zeros(count, dtype=bool)
    batch_hash, checkpoints, logs, best = hashlib.sha256(), [], [], None
    started = time.perf_counter()
    for step in range(1, steps + 1):
        if at + batch_size > count:
            order, at, epochs = rng.permutation(count), 0, epochs + 1
        selected = order[at:at + batch_size]
        at += batch_size
        seen[selected] = True
        bx = np.asarray(arrays["x"][selected], dtype=np.int32)
        by = {k: np.asarray(arrays[k][selected], dtype=np.int32) for k in ("bio", *contract.ATTRIBUTES)}
        batch_hash.update(selected.astype("<u8").tobytes())
        parameters, state, value = update(parameters, state, bx, by)
        if step % 100 == 0 or step == steps:
            log = {"step": step, "loss": float(value), "seconds": time.perf_counter() - started,
                   "examples_seen": step * batch_size, "distinct_examples_seen": int(seen.sum())}
            logs.append(log)
            print(json.dumps(log), flush=True)
        if step % checkpoint_every == 0 or step == steps:
            if check_code() != code:
                raise core.Invalid("training code changed")
            numeric = {k: np.asarray(v) for k, v in parameters.items()}
            scores = [evaluate(numeric, config, vocabulary, dev, t)[0] for t in (0.0, .5, .7)]
            chosen = max(scores, key=lambda s: (s["f1"], s["exact_record_accuracy"], s["precision"], -s["threshold"]))
            metadata = {"tier": "assistant_synthetic_unreviewed", "steps": step, "dataset": {"manifest_sha256": core.digest(manifest_raw)},
                        "code": code, "selected_threshold": chosen["threshold"], "initialization": initialization,
                        "batch_size": batch_size, "examples_seen": step * batch_size, "distinct_examples_seen": int(seen.sum()),
                        "clinical_validation": False, "optimizer_state": "inference checkpoint only"}
            destination = output / f"step-{step:09d}"
            saved = save_student(destination, numeric, config, vocabulary, metadata)
            entry = {"step": step, "path": destination.name, "dev": chosen, "weights_sha256": saved["weights_sha256"]}
            checkpoints.append(entry)
            key = (chosen["f1"], chosen["exact_record_accuracy"], chosen["precision"])
            if best is None or key > best[0]:
                best = (key, destination, entry)
            write_files(output, {f"dev-{step:09d}.json": core.canonical({"selected": entry, "thresholds": scores})})
            print(json.dumps({"checkpoint": entry}), flush=True)
    check_code()
    if read(dataset / "manifest.json") != manifest_raw:
        raise core.Invalid("dataset manifest changed during training")
    for k, digest in cache_ids.items():
        if file_hash(output / "cache" / (k + ".npy")) != digest:
            raise core.Invalid("encoded cache changed during training")
    p, _, _, selected_manifest = load_student(best[1])
    threshold = selected_manifest["training"]["selected_threshold"]
    test = list(rows(dataset, manifest, catalog, cues, "test"))
    if not 16 <= len(test) <= 4096:
        raise core.Invalid("test budget exceeded")
    measured, raw_predictions = evaluate(p, config, vocabulary, test, threshold)
    grounded, predictions = grounded_score(p, config, vocabulary, test, threshold, catalog)
    baseline, _ = evaluate(old_p, old_c, old_v, test, old_m["training"]["selected_threshold"])
    baseline_grounded, _ = grounded_score(old_p, old_c, old_v, test, old_m["training"]["selected_threshold"], catalog)
    random_baseline, _ = evaluate(initialize(config, vocabulary, seed), config, vocabulary, test)
    usage = resource.getrusage(resource.RUSAGE_SELF)
    report = {"dataset": {"manifest_sha256": core.digest(manifest_raw), "counts": manifest["counts"]}, "code": code,
              "initialization": initialization, "steps": steps, "batch_size": batch_size, "seed": seed,
              "training_records": count, "examples_seen": steps * batch_size, "distinct_examples_seen": int(seen.sum()),
              "completed_sampler_epochs": epochs, "sampler_sha256": batch_hash.hexdigest(), "cache": cache_ids,
              "starting_dev": starting, "checkpoints": checkpoints, "selected_checkpoint": best[2],
              "selected_threshold": threshold, "raw_test": measured, "cpu_grounded_test": grounded,
              "parent_raw_test": baseline, "parent_cpu_grounded_test": baseline_grounded,
              "random_raw_test": random_baseline,
              "logs": logs, "resources": {"seconds": time.perf_counter() - started,
                  "peak_rss_bytes": usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024)},
              "clinical_validation": False, "scope": "source-informed synthetic cases; not real-text/frontier medical validation"}
    check_code()
    save_student(output / "student", p, config, vocabulary, {**report, "tier": "assistant_synthetic_unreviewed"})
    write_files(output, {"report.json": core.canonical(report), "test-predictions.json": core.canonical(predictions),
                        "raw-test-predictions.json": core.canonical(raw_predictions)})
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("dataset", "output", "initial_student"):
        parser.add_argument(key, type=Path)
    parser.add_argument("--steps", type=int, default=12000)
    parser.add_argument("--batch-size", type=int, default=32)
    parser.add_argument("--checkpoint-every", type=int, default=2000)
    parser.add_argument("--seed", type=int, default=7241)
    parser.add_argument("--allow-assistant-synthetic", action="store_true")
    print(json.dumps(train(**vars(parser.parse_args()))))
