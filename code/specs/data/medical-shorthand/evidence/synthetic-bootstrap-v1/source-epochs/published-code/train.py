"""Actual CPU gradient training from the separately declared synthetic tier.

The pointer equations/checkpoint format remain unchanged. This adapter adds
explicit assistant-authored corpus ingestion, pre-encoded batches, a measured
untrained baseline and periodic dev-only checkpoint selection. Test predictions
are made after that selection and retained without editing.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import resource
import sys
import time
from pathlib import Path

import numpy as np

import core
from runtime import read, write_files
from pointer import contract as c
from pointer.experiment import evaluate, load_student, load_student_bytes, save_student
from pointer.network import Config, encode, initialize, loss
from pointer.warmstart import carry_forward
from .app import check_loaded_code, load_dataset


def train(dataset: Path, output: Path, *, allow_assistant_synthetic=False, steps=4000,
          batch_size=24, seed=4919, width=96, checkpoint_every=1000, initial_student: Path | None = None):
    if not allow_assistant_synthetic:
        raise core.Invalid("assistant-authored unreviewed supervision requires --allow-assistant-synthetic")
    if (type(steps) is not int or not 1 <= steps <= 100000
            or type(batch_size) is not int or not 1 <= batch_size <= 128
            or type(checkpoint_every) is not int or not 1 <= checkpoint_every <= 100000
            or type(seed) is not int or not 0 <= seed < 2**31):
        raise core.Invalid("invalid bootstrap training settings")
    code = check_loaded_code()
    records, identity = load_dataset(dataset)
    vocabulary = c.schema(records["train"])
    parent_manifest = read(initial_student / "manifest.json") if initial_student is not None else None
    previous = (load_student_bytes(parent_manifest, read(initial_student / "weights.npz"))
                if parent_manifest is not None else None)
    if previous is not None:
        vocabulary = {k: sorted(set(vocabulary[k]) | set(previous[2][k])) for k in c.ATTRIBUTES}
        c.check_schema(vocabulary)
    # Schema is built from train only. Reject unsupported held-out labels rather
    # than adding their vocabulary to the model after reading the test set.
    for split in ("dev", "test"):
        if any(item[k] not in vocabulary[k] for r in records[split] for item in r["items"] for k in c.ATTRIBUTES):
            raise core.Invalid("held-out label outside training schema")
    context = identity["context"]
    config = Config(width=width, heads=4, layers=2, feedforward=width * 3, context=context)
    config.validate()
    parameters = initialize(config, vocabulary, seed)
    baseline_dev, _ = evaluate(parameters, config, vocabulary, records["dev"])
    initialization = {"kind": "random", "seed": seed}
    if previous is not None:
        parameters = carry_forward(parameters, config, vocabulary, previous[0], previous[1], previous[2])
        initialization = {"kind": "local_student_update", "parent_weights_sha256": previous[3]["weights_sha256"],
                          "parent_manifest_sha256": core.digest(parent_manifest),
                          "parent_steps": previous[3]["training"].get("steps"),
                          "optimizer": "new AdamW state, not exact interrupted-run resume"}
    # Training arrays are bounded by the corpus limits and allocated before JAX.
    encoded = [encode(r, vocabulary, config) for r in records["train"]]
    xs = np.stack([x for x, _ in encoded])
    ys = {k: np.stack([y[k] for _, y in encoded]) for k in ("bio", *c.ATTRIBUTES)}
    del encoded
    starting_dev, _ = evaluate(parameters, config, vocabulary, records["dev"])
    output.mkdir(parents=True, exist_ok=False, mode=0o700)
    write_files(output, {"baseline-dev.json": core.canonical(baseline_dev), "dataset.json": core.canonical(identity)})
    import jax
    import jax.numpy as jnp
    import optax
    if any(d.platform != "cpu" for d in jax.devices()):
        raise core.Invalid("this measured bootstrap run requires CPU devices")
    parameters = {k: jnp.asarray(v) for k, v in parameters.items()}
    schedule = optax.cosine_decay_schedule(1e-3, steps, alpha=0.1)
    optimizer = optax.chain(optax.clip_by_global_norm(1.0), optax.adamw(schedule, weight_decay=0.01))
    state = optimizer.init(parameters)

    @jax.jit
    def update(p, state, bx, by):
        value, gradients = jax.value_and_grad(lambda q: loss(q, bx, by, config, jnp))(p)
        updates, state = optimizer.update(gradients, state, p)
        return optax.apply_updates(p, updates), state, value

    rng = np.random.default_rng(seed + 1000)
    batch_hash = hashlib.sha256()
    started = time.perf_counter()
    losses, checkpoints = [], []
    best = None
    for index in range(steps):
        selection = rng.integers(len(xs), size=batch_size)
        bx, by = xs[selection], {k: v[selection] for k, v in ys.items()}
        batch_hash.update(bx.tobytes())
        for key in sorted(by):
            batch_hash.update(key.encode() + by[key].tobytes())
        parameters, state, value = update(parameters, state, bx, by)
        step = index + 1
        if step % 100 == 0 or step == steps:
            log = {"step": step, "loss": float(value), "seconds": time.perf_counter() - started}
            losses.append(log)
            print(json.dumps(log), flush=True)
        if step % checkpoint_every == 0 or step == steps:
            if check_loaded_code() != code:
                raise core.Invalid("training implementation changed during run")
            numeric = {k: np.asarray(v) for k, v in parameters.items()}
            dev_results = [evaluate(numeric, config, vocabulary, records["dev"], t)[0] for t in (0.0, 0.5, 0.7)]
            chosen = max(dev_results, key=lambda r: (r["f1"], r["precision"], r["recall"], -r["threshold"]))
            checkpoint = output / f"step-{step:09d}"
            metadata = {"tier": "assistant_synthetic_unreviewed", "seed": seed, "steps": step,
                        "dataset": identity, "code": code, "batch_size": batch_size,
                        "batches_sha256": batch_hash.hexdigest(), "dev": dev_results,
                        "selected_threshold": chosen["threshold"], "clinical_validation": False,
                        "initialization": initialization,
                        "optimizer_state": "not saved; checkpoint is inference weights, not exact optimizer resume"}
            manifest = save_student(checkpoint, numeric, config, vocabulary, metadata)
            entry = {"step": step, "path": checkpoint.name, "weights_sha256": manifest["weights_sha256"],
                     "dev": chosen}
            checkpoints.append(entry)
            key = (chosen["f1"], chosen["exact_record_accuracy"], chosen["precision"])
            if best is None or key > best[0]:
                best = (key, checkpoint, entry)
            write_files(output, {f"dev-{step:09d}.json": core.canonical(entry)})
            print(json.dumps({"checkpoint": entry}), flush=True)
    if check_loaded_code() != code or load_dataset(dataset)[1] != identity:
        raise core.Invalid("training implementation or dataset changed before publication")
    chosen_p, _, _, checkpoint_manifest = load_student(best[1])
    threshold = checkpoint_manifest["training"]["selected_threshold"]
    test, predictions = evaluate(chosen_p, config, vocabulary, records["test"], threshold)
    baseline, baseline_predictions = evaluate(initialize(config, vocabulary, seed), config, vocabulary, records["test"])
    usage = resource.getrusage(resource.RUSAGE_SELF)
    report = {"tier": "assistant_synthetic_unreviewed", "dataset": identity, "code": code,
              "seed": seed, "steps": steps, "batch_size": batch_size, "losses": losses,
              "checkpoints": checkpoints, "selected_checkpoint": best[2], "test": test,
              "untrained_baseline_test": baseline, "baseline_dev": baseline_dev,
              "initialization": initialization, "starting_dev": starting_dev,
              "selected_threshold": threshold, "batches_sha256": batch_hash.hexdigest(),
              "training_records": len(records["train"]), "batch_records_seen": steps * batch_size,
              "devices": [str(d) for d in jax.devices()],
              "runtime": {"numpy": np.__version__, "jax": jax.__version__, "optax": optax.__version__, "python": sys.version.split()[0]},
              "resources": {"seconds": time.perf_counter() - started,
                            "peak_rss_bytes": usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024),
                            "cpu_seconds": usage.ru_utime + usage.ru_stime, "platform": sys.platform},
              "clinical_validation": False,
              "interpretation": "closed vocabulary, assistant-authored synthetic realization-family holdout; not real medical accuracy"}
    # Evaluation can outlast a software update; pin again at publication.
    if check_loaded_code() != code:
        raise core.Invalid("implementation changed during final evaluation")
    final = save_student(output / "student", chosen_p, config, vocabulary, report)
    write_files(output, {"report.json": core.canonical(report),
                         "test-predictions.json": core.canonical(predictions),
                         "baseline-test-predictions.json": core.canonical(baseline_predictions)})
    print(json.dumps({"parameter_count": final["parameter_count"], "test": test}), flush=True)
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dataset", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--allow-assistant-synthetic", action="store_true")
    parser.add_argument("--steps", type=int, default=4000)
    parser.add_argument("--batch-size", type=int, default=24)
    parser.add_argument("--seed", type=int, default=4919)
    parser.add_argument("--width", type=int, default=96)
    parser.add_argument("--checkpoint-every", type=int, default=1000)
    parser.add_argument("--initial-student", type=Path)
    train(**vars(parser.parse_args()))
