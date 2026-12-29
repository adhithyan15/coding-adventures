"""Explicit file/training adapter for the byte-pointer student.

The pure network takes arrays and a schema. This boundary alone loads numeric
weights, reads the local silver ledger, trains, and writes a versioned model.
Training is opt-in for silver; no code labels it reviewed clinical gold.
"""
from __future__ import annotations

import argparse
import io
import json
import time
import zipfile
from dataclasses import asdict
from pathlib import Path

import numpy as np

import core
from model import teachers
from runtime import read, write_files
from . import contract as c
from . import dataset as data
from .clinical_specs import screen, specification
from .network import Config, encode, forward, initialize, loss, parameter_count

PINNED_CODE = ("contract.py", "dataset.py", "clinical_specs.py", "network.py", "experiment.py", "warmstart.py", "repair.py", "model_assets.py")


def code_identity():
    here = Path(__file__).parent
    return {name: core.digest(read(here / name)) for name in PINNED_CODE}


LOADED_CODE = code_identity()


def check_loaded_code():
    if code_identity() != LOADED_CODE:
        raise core.Invalid("loaded reader/training implementation changed")
    return dict(LOADED_CODE)


def load_bank(root: Path, _depth=0) -> tuple[list[dict], dict]:
    if type(_depth) is not int or not 0 <= _depth <= 8:
        raise core.Invalid("source repair lineage exceeds the supported depth")
    header = json.loads(read(root / "collection.json"))
    teacher = teachers()["B"]
    if (header["producer"]["weights_sha256"] != teacher.sha256 or header["producer"].get("kind") != "local_open_weights"
            or header["producer"].get("licence") != teacher.licence or header["producer"].get("model") != teacher.renderer_id):
        raise core.Invalid("unrecognized source teacher")
    repair = header.get("repair")
    if repair is not None and core.digest(read(root / "parent/collection.json")) != repair["parent_collection_sha256"]:
        raise core.Invalid("repair parent collection differs")
    if repair is not None:
        _, parent_identity = load_bank(root / "parent", _depth + 1)
        if parent_identity["files"] != repair["parent_cases"]:
            raise core.Invalid("repair parent case set differs")
    rows, pins, rejected = [], {}, 0
    for path in sorted(root.glob("case-*.json")):
        raw = read(path)
        if len(raw) > 65536:
            raise core.Invalid("source clause ledger exceeds the bounded record size")
        saved = json.loads(raw)
        index = int(path.stem.removeprefix("case-"))
        spec = specification(index, header["seed"])
        if saved["specification"] != spec:
            raise core.Invalid("source specification mismatch")
        text = core.text(json.loads(saved["raw_completion"])["text"], "source clause", 1024)
        reasons = screen(text, spec["items"][0])
        if repair is not None:
            parent_raw = read(root / "parent" / path.name)
            original = json.loads(parent_raw)
            attempts = saved.get("attempts")
            if (core.digest(parent_raw) != repair["parent_cases"][path.name]
                    or saved.get("parent_sha256") != core.digest(parent_raw)
                    or not isinstance(attempts, list) or not 1 <= len(attempts) <= 3
                    or attempts[0]["raw_completion"] != original["raw_completion"]
                    or attempts[-1]["raw_completion"] != saved["raw_completion"]):
                raise core.Invalid("repair lineage differs")
            for number, attempt in enumerate(attempts):
                expected_collection = repair["parent_collection_sha256"] if number == 0 else core.digest(read(root / "collection.json"))
                if (attempt["rejection_reasons"] != screen(json.loads(attempt["raw_completion"])["text"], spec["items"][0])
                        or attempt["producer_collection"] != expected_collection):
                    raise core.Invalid("repair attempt validation differs")
        row = {"id": spec["id"], "text": text,
               "items": [{**spec["items"][0], "start": 0, "end": len(text.encode())}],
               "split": spec["split"], "tier": "exploratory_silver",
               "origins": [{"id": spec["id"], "family": spec["family"]}]}
        if (row != saved["record"] or reasons != saved["rejection_reasons"]
                or saved["status"] != ("rejected" if reasons else "accepted_silver")):
            raise core.Invalid("source ledger labels or acceptance status changed")
        c.checked_record(row)
        if reasons:
            rejected += 1
        else:
            rows.append(row)
        pins[path.name] = core.digest(raw)
    data.check_isolation(rows)
    return rows, {"collection_sha256": core.digest(read(root / "collection.json")), "files": pins,
                  "accepted_silver": len(rows), "rejected": rejected,
                  "families": {s: len({o["family"] for r in rows if r["split"] == s for o in r["origins"]})
                               for s in ("train", "dev", "test")}}


def save_student(root: Path, parameters: dict, config: Config, vocabulary: dict, metadata: dict):
    root.mkdir(parents=True, exist_ok=False, mode=0o700)
    buffer = io.BytesIO()
    np.savez(buffer, **{k: np.ascontiguousarray(v, np.float32) for k, v in parameters.items()})
    weights = buffer.getvalue()
    manifest = {"version": 1, "architecture": "byte-transformer-factorized-bio",
                "config": asdict(config), "schema": vocabulary, "weights_sha256": core.digest(weights),
                "parameter_count": sum(v.size for v in parameters.values()), "training": metadata}
    write_files(root, {"weights.npz": weights, "manifest.json": core.canonical(manifest)})
    return manifest


def load_student(root: Path) -> tuple[dict, Config, dict, dict]:
    return load_student_bytes(read(root / "manifest.json"), read(root / "weights.npz"))


def load_student_bytes(manifest_raw: bytes, raw: bytes) -> tuple[dict, Config, dict, dict]:
    check_loaded_code()
    manifest = json.loads(manifest_raw)
    if (manifest.get("version") != 1 or manifest.get("architecture") != "byte-transformer-factorized-bio"
            or set(manifest) != {"version", "architecture", "config", "schema", "weights_sha256", "parameter_count", "training"}):
        raise core.Invalid("unsupported student manifest")
    config = Config(**manifest["config"])
    config.validate()
    vocabulary = manifest["schema"]
    c.check_schema(vocabulary)
    if parameter_count(config, vocabulary) * 4 > 32 * 1024 * 1024:
        raise core.Invalid("architecture exceeds the numeric allocation budget")
    if core.digest(raw) != manifest["weights_sha256"]:
        raise core.Invalid("student weights changed")
    # Inspect archive sizes BEFORE NumPy allocates arrays from untrusted headers.
    expected = initialize(config, vocabulary, 0)
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        if sum(x.file_size for x in archive.infolist()) > 32 * 1024 * 1024:
            raise core.Invalid("expanded numeric archive exceeds limit")
        names = [entry.filename for entry in archive.infolist()]
        if len(names) != len(expected) or set(names) != {name + ".npy" for name in expected}:
            raise core.Invalid("numeric archive entries differ from architecture")
        for name, template in expected.items():
            with archive.open(name + ".npy") as stream:
                version = np.lib.format.read_magic(stream)
                if version == (1, 0):
                    shape, fortran, dtype = np.lib.format.read_array_header_1_0(stream)
                elif version == (2, 0):
                    shape, fortran, dtype = np.lib.format.read_array_header_2_0(stream)
                else:
                    raise core.Invalid("unsupported numeric header version")
                if (shape != template.shape or dtype != np.float32 or fortran
                        or archive.getinfo(name + ".npy").file_size != stream.tell() + template.size * 4):
                    raise core.Invalid("numeric header differs from bounded architecture")
    with np.load(io.BytesIO(raw), allow_pickle=False) as archive:
        if set(archive.files) != set(expected):
            raise core.Invalid("student parameter keys differ")
        result = {}
        for name, template in expected.items():
            value = archive[name]
            if value.shape != template.shape or value.dtype != np.float32 or not np.isfinite(value).all():
                raise core.Invalid("student parameter shape/type/value differs")
            result[name] = value
    if sum(v.size for v in result.values()) != manifest["parameter_count"]:
        raise core.Invalid("student parameter count differs")
    return result, config, vocabulary, manifest


def extract(parameters: dict, config: Config, vocabulary: dict, source: bytes, threshold: float):
    check_loaded_code()
    if not 1 <= len(source) <= config.context:
        raise core.Invalid("source exceeds student context; no silent truncation")
    source.decode()
    x = np.full((1, config.context), 256, np.int32)
    x[0, :len(source)] = np.frombuffer(source, np.uint8)
    logits = {k: v[0, :len(source)].tolist() for k, v in forward(parameters, x, config).items()}
    return c.decode(source, logits, vocabulary, threshold)


def evaluate(parameters, config, vocabulary, records, threshold=0.0):
    totals = {"gold": 0, "predicted": 0, "correct": 0, "exact": 0, "complete": 0, "byte_valid": 0}
    examples = []
    span_correct = 0
    attribute_correct = {name: 0 for name in c.ATTRIBUTES}
    started = time.perf_counter()
    for row in records:
        prediction, withheld = extract(parameters, config, vocabulary, row["text"].encode(), threshold)
        score = c.scores(row["text"].encode(), row["items"], prediction)
        interpreted = core.validate(row["text"].encode(), prediction)
        expected_spans = {(item["start"], item["end"]): item for item in row["items"]}
        for item in interpreted["items"]:
            matched = expected_spans.get((item["span"]["start"], item["span"]["end"]))
            if matched is not None:
                span_correct += 1
                for name in c.ATTRIBUTES:
                    attribute_correct[name] += item[name] == matched[name]
        for key in totals:
            totals[key] += score[key]
        examples.append({"record": row, "prediction": prediction, "withheld": withheld, "score": score})
    precision = totals["correct"] / max(1, totals["predicted"])
    recall = totals["correct"] / max(1, totals["gold"])
    return {**totals, "records": len(records), "precision": precision, "recall": recall,
            "f1": 2 * precision * recall / max(1e-12, precision + recall),
            "exact_record_accuracy": totals["exact"] / max(1, len(records)), "threshold": threshold,
            "exact_spans": span_correct, "attribute_correct_at_exact_spans": attribute_correct,
            "seconds": time.perf_counter() - started}, examples


def train(bank_root: Path, output: Path, *, allow_silver=False, steps=1000, batch_size=12,
          seed=117, train_examples=4096, eval_examples=128, config=Config(), adj106_encoder: Path | None = None,
          initial_student: Path | None = None, encoder_update_scale: float | None = None,
          checkpoint_dir: Path | None = None, checkpoint_every=500):
    code = check_loaded_code()
    if not allow_silver:
        raise core.Invalid("exploratory silver requires explicit --allow-silver; this is not reviewed gold")
    if (not 1 <= steps <= 1000000 or not 1 <= batch_size <= 256 or not 1 <= train_examples <= 100000000
            or not 1 <= eval_examples <= 2048):
        raise core.Invalid("training settings exceed limits")
    config.validate()
    if adj106_encoder is not None and initial_student is not None:
        raise core.Invalid("choose either a legacy encoder or an existing student")
    if encoder_update_scale is not None and not 0 <= encoder_update_scale <= 1:
        raise core.Invalid("encoder update scale must be in [0,1]")
    if not 1 <= checkpoint_every <= 1000000:
        raise core.Invalid("invalid checkpoint cadence")
    if checkpoint_dir is not None and (checkpoint_dir.resolve().is_relative_to(output.resolve())
                                       or output.resolve().is_relative_to(checkpoint_dir.resolve())):
        raise core.Invalid("checkpoint directory and final model must be separate")
    rows, bank_identity = load_bank(bank_root)
    vocabulary = c.schema([r for r in rows if r["split"] == "train"])
    previous = None
    if initial_student is not None:
        previous = load_student(initial_student)
        vocabulary = {name: sorted(set(vocabulary[name]) | set(previous[2][name])) for name in c.ATTRIBUTES}
        c.check_schema(vocabulary)
    # A virtual composition pool can contain millions of records while only one
    # batch is materialized. Its size is not a count of independent sources.
    dev = [data.compose(rows, "dev", i, seed, config.context) for i in range(eval_examples)]
    test = [data.compose(rows, "test", i, seed, config.context) for i in range(eval_examples)]
    data.check_isolation(dev + test)
    heldout_texts = {" ".join(r["text"].casefold().split()) for r in dev + test}
    import jax
    import jax.numpy as jnp
    import optax
    parameters = initialize(config, vocabulary, seed)
    encoder = None
    if adj106_encoder is not None:
        from .warmstart import transfer
        parameters, encoder = transfer(parameters, config, adj106_encoder)
    if previous is not None:
        from .warmstart import carry_forward
        parameters = carry_forward(parameters, config, vocabulary, previous[0], previous[1], previous[2])
        encoder = {"kind": "student_update", "parent_weights_sha256": previous[3]["weights_sha256"],
                   "parent_manifest_sha256": core.digest(read(initial_student / "manifest.json")),
                   "optimizer_state": "new AdamW state; not an exact interrupted-run resume", "encoder_update_scale": 1.0}
    if encoder is not None and encoder_update_scale is not None:
        encoder["encoder_update_scale"] = encoder_update_scale
    parameters = {k: jnp.asarray(v) for k, v in parameters.items()}
    optimizer = optax.chain(optax.clip_by_global_norm(1.0), optax.adamw(4e-4, weight_decay=0.01))
    state = optimizer.init(parameters)
    @jax.jit
    def update(parameters, state, bx, by):
        value, gradients = jax.value_and_grad(lambda p: loss(p, bx, by, config, jnp))(parameters)
        updates, state = optimizer.update(gradients, state, parameters)
        if encoder is not None:
            heads = {name + suffix for name in ("bio", *c.ATTRIBUTES) for suffix in ("_w", "_b")}
            updates = {k: update * (1.0 if k in heads else encoder["encoder_update_scale"]) for k, update in updates.items()}
        return optax.apply_updates(parameters, updates), state, value
    rng = np.random.default_rng(seed + 1000)
    import hashlib
    batch_hash = hashlib.sha256()
    started = time.perf_counter()
    losses = []
    for index in range(steps):
        selection = rng.integers(train_examples, size=batch_size)
        batch = [data.compose(rows, "train", int(i), seed, config.context) for i in selection]
        if any(" ".join(r["text"].casefold().split()) in heldout_texts for r in batch):
            raise core.Invalid("composition text overlaps a held-out record")
        encoded = [encode(r, vocabulary, config) for r in batch]
        bx = np.stack([r[0] for r in encoded])
        by = {k: np.stack([r[1][k] for r in encoded]) for k in ("bio", *c.ATTRIBUTES)}
        batch_hash.update(bx.tobytes())
        for key in sorted(by):
            batch_hash.update(key.encode() + by[key].tobytes())
        parameters, state, value = update(parameters, state, bx, by)
        if (index + 1) % 100 == 0 or index + 1 == steps:
            log = {"step": index + 1, "loss": float(value), "seconds": time.perf_counter() - started}
            losses.append(log)
            print(json.dumps(log), flush=True)
        if checkpoint_dir is not None and (index + 1) % checkpoint_every == 0:
            if code_identity() != code or load_bank(bank_root)[1] != bank_identity:
                raise core.Invalid("training source changed before checkpoint publication")
            save_student(checkpoint_dir / f"step-{index + 1:09d}", parameters, config, vocabulary,
                         {"tier": "exploratory_silver", "seed": seed, "steps": index + 1, "bank": bank_identity,
                          "code": code, "batches_sha256": batch_hash.hexdigest(), "initialization": encoder,
                          "optimizer_state": "not saved; --initial-student starts a new optimizer", "evaluation": "not yet evaluated"})
    parameters = {k: np.asarray(v) for k, v in parameters.items()}
    # Pick abstention on dev only, then evaluate the test set once at that choice.
    dev_results = [evaluate(parameters, config, vocabulary, dev, t)[0] for t in (0.0, 0.5, 0.7)]
    chosen = max(dev_results, key=lambda r: (r["f1"], r["precision"], r["recall"], -r["threshold"]))["threshold"]
    test_result, examples = evaluate(parameters, config, vocabulary, test, chosen)
    if code_identity() != code or load_bank(bank_root)[1] != bank_identity:
        raise core.Invalid("training software or source ledger changed during run")
    metadata = {"tier": "exploratory_silver", "seed": seed, "steps": steps, "batch_size": batch_size,
                "virtual_train_compositions": train_examples, "batch_records_seen": steps * batch_size,
                "distinct_training_texts": "not measured; compositions are not independent sources",
                "bank": bank_identity, "code": code, "batches_sha256": batch_hash.hexdigest(),
                "losses": losses, "runtime": {"numpy": np.__version__, "jax": jax.__version__, "optax": optax.__version__},
                "devices": [str(d) for d in jax.devices()], "dev": dev_results, "test": test_result,
                "interpretation": "synthetic grouped holdout; not real clinical accuracy"}
    metadata["encoder_initialization"] = encoder or {"kind": "random"}
    metadata["selected_threshold"] = chosen
    import resource
    import sys
    usage = resource.getrusage(resource.RUSAGE_SELF)
    metadata["resources"] = {"peak_rss_bytes": usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024),
                             "process_cpu_seconds": usage.ru_utime + usage.ru_stime,
                             "platform": sys.platform, "python": sys.version.split()[0]}
    manifest = save_student(output, parameters, config, vocabulary, metadata)
    write_files(output, {"test-predictions.json": core.canonical(examples)})
    print(json.dumps({"parameter_count": manifest["parameter_count"], "test": test_result}), flush=True)
    return manifest


if __name__ == "__main__":
    from .limits import disable_core_dumps
    disable_core_dumps()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bank", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--allow-silver", action="store_true")
    parser.add_argument("--steps", type=int, default=1000)
    parser.add_argument("--train-examples", type=int, default=4096)
    parser.add_argument("--eval-examples", type=int, default=128)
    parser.add_argument("--batch-size", type=int, default=12)
    parser.add_argument("--seed", type=int, default=117)
    parser.add_argument("--width", type=int)
    parser.add_argument("--context", type=int)
    initialization = parser.add_mutually_exclusive_group()
    initialization.add_argument("--adj106-encoder", type=Path)
    initialization.add_argument("--initial-student", type=Path)
    parser.add_argument("--encoder-update-scale", type=float)
    parser.add_argument("--checkpoint-dir", type=Path)
    parser.add_argument("--checkpoint-every", type=int, default=500)
    args = vars(parser.parse_args())
    args["bank_root"] = args.pop("bank")
    width, context = args.pop("width"), args.pop("context")
    if args.get("initial_student"):
        existing = load_student(args["initial_student"])[1]
        if (width is not None and width != existing.width) or (context is not None and context != existing.context):
            raise core.Invalid("requested dimensions differ from the initial student")
        args["config"] = existing
    elif args.get("adj106_encoder"):
        if width is not None and width != 128:
            raise core.Invalid("ADJ106 encoder width must be 128")
        args["config"] = Config(width=128, layers=3, heads=4, feedforward=512, context=context or 256, feedforward_bias=True)
    else:
        width = width or 96
        args["config"] = Config(width=width, context=context or 256, feedforward=width * 3)
    train(**args)
