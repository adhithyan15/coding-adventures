"""train_silver.py -- train extractor v2 with the real-narrative silver tier added (README section 12.8).

    python train_silver.py SEED STEPS CKPT_EVERY OUTPREFIX [--stop-at N]

Everything that defines the model -- architecture, labels, loss, decoding, hashing -- is
``adj106_core.py``, imported and NOT modified, so a v2+silver record carries the same ``code_sha256``
as a v2 record and the comparison isolates the data.  This file only changes what goes into a batch:

    pool          records                         layer A (items)   layer B (other)   windows per batch
    template      template train                  annotated         annotated         12
    phee          PHEE train                      --                annotated         10
    real_naranjo  real train (table rows)         annotated         --                 4  (2 with a table fact)
    real_silver   silver train (narrative spans)  annotated         --                 6  (4 with a silver fact)

The silver pool annotates exactly what the real tier annotates (layer A only), so it reuses the real
tier's annotation row (``C.TIER_ID["real_naranjo"]``) and ``C.loss_fn`` is unchanged.

One rule couples the two real pools.  A ``real_naranjo`` document that also has a silver train record
keeps only its windows that contain a table fact: its narrative belongs to the silver record, and the
same sentence must not be layer-A ``O`` in one pool and ``dechallenge=positive`` in the other.

Like ``train.py``: one process, one core, the deterministic XLA flags of ``adj106_core``; the data files
are read through ``C.load_tier`` (sha256 of the bytes read must equal ``data/manifest.json``); both this
file and ``adj106_core.py`` are hashed before the first step and after the last.
"""

from __future__ import annotations

import hashlib
import json
import os
import sys
import time

import adj106_core as C
import jax
import jax.numpy as jnp
import numpy as np
import optax

REPLAY_STEP = 150
SILVER = "real_silver"
HP = dict(C.HP, mix=dict(template=12, phee=10, real_naranjo=4, real_silver=6), real_pos_frac=0.5, silver_pos_frac=0.75)


def this_sha256() -> str:
    return C.file_sha256(os.path.abspath(__file__))


def real_windows(real: list[dict], silver_pm: set[str]) -> dict:
    """The real pool: every window of a document without a silver record, and only the table-fact windows of a
    document with one (module docstring)."""
    w = C.build_windows(real)
    keep = []
    for r in real:
        covered = r["provenance"]["pmcid"] in silver_pm
        keep += [not covered] * len(C.windows(r["text"].encode("utf-8")))
    keep = np.array(keep, bool) | w["has_fact"]
    return dict(w, x=w["x"][keep], y=w["y"][keep], has_fact=w["has_fact"][keep],
                narrative_windows_removed=int((~keep).sum()))


def load_train_windows() -> dict:
    """The four training pools (train splits only)."""
    silver = C.load_split(SILVER, "train")
    silver_pm = {r["provenance"]["pmcid"] for r in silver}
    out = {}
    for tier in ("template", "phee"):
        w = C.build_windows(C.load_split(tier, "train"))
        w["tier"] = C.TIER_ID[tier]
        out[tier] = w
    w = real_windows(C.load_split("real_naranjo", "train"), silver_pm)
    w["tier"] = C.TIER_ID["real_naranjo"]
    out["real_naranjo"] = w
    ws = C.build_windows(silver)
    ws["tier"] = C.TIER_ID["real_naranjo"]          # same annotation: layer A only
    out[SILVER] = ws
    return out


def sample_batch(rng, tw: dict, hp: dict = HP):
    xs, ys, ts = [], [], []
    for tier, n in hp["mix"].items():
        w = tw[tier]
        frac = hp["real_pos_frac"] if tier == "real_naranjo" else hp["silver_pos_frac"] if tier == SILVER else None
        if frac is not None:
            npos = int(round(n * frac))
            pos = np.flatnonzero(w["has_fact"])
            idx = np.concatenate([rng.choice(pos, npos), rng.integers(0, len(w["x"]), n - npos)])
        else:
            idx = rng.integers(0, len(w["x"]), n)
        xs.append(w["x"][idx])
        ys.append(w["y"][idx])
        ts.append(np.full(n, w["tier"], np.int32))
    return dict(x=np.concatenate(xs), y=np.concatenate(ys).astype(np.int32), tier=np.concatenate(ts))


def train(seed: int, steps: int, ckpt_steps: list[int], outprefix: str, stop_at: int | None = None, log=None):
    """``C.train`` with the four-pool sampler; same optimiser, schedule, seeds, hashing and meta fields."""
    log = log or sys.stderr
    code_at_start, this_at_start = C.code_sha256(), this_sha256()
    tw = load_train_windows()
    p = C.init(jax.random.PRNGKey(seed))
    sched = optax.warmup_cosine_decay_schedule(0.0, HP["lr"], min(HP["warmup"], steps // 5), steps,
                                               HP["lr"] * HP["final_frac"])
    opt = optax.chain(optax.clip_by_global_norm(HP["clip"]), optax.adamw(sched, weight_decay=HP["wd"]))
    st = opt.init(p)

    @jax.jit
    def step(p, st, b):
        loss, g = jax.value_and_grad(C.loss_fn)(p, b)
        u, st = opt.update(g, st, p)
        return optax.apply_updates(p, u), st, loss

    rng = np.random.default_rng(1000 + seed)
    man = hashlib.sha256()
    ck_hashes, ck_batches = {}, {}
    t0 = time.time()
    last = steps if stop_at is None else min(stop_at, steps)
    for i in range(last):
        b = sample_batch(rng, tw)
        man.update(b["x"].tobytes() + b["y"].tobytes())
        p, st, loss = step(p, st, {k: jnp.asarray(v) for k, v in b.items()})
        n = i + 1
        if n % 100 == 0 or n == last:
            print(f"[s{seed}] step {n} loss {float(loss):.4f} ({time.time() - t0:.0f}s)", file=log, flush=True)
        if n in ckpt_steps or n == last:
            C.save_weights(p, f"{outprefix}.step{n}.npz")
            ck_hashes[n] = C.weights_sha256(p)
            ck_batches[n] = man.copy().hexdigest()
    with open(os.path.join(C.DATA_DIR, "manifest.json"), "rb") as fh:
        man_bytes = fh.read()
    pins = json.loads(man_bytes.decode("utf-8"))["files_sha256"]
    meta = dict(init_seed=seed, data_seed=1000 + seed, steps=steps, steps_run=last, hparams=HP, optimizer="adamw+clip",
                schedule="warmup_cosine_decay", trainer="train_silver.py (README 12.8)",
                training_data_files_sha256={k: C.READ_SHA256[k] for k in sorted(C.READ_SHA256)},
                data_manifest_files_sha256=pins, data_manifest_json_sha256=C.sha_bytes(man_bytes),
                training_data_manifest_sha256=man.hexdigest(), checkpoint_batches_sha256=ck_batches,
                manifest_def="sha256 over x bytes then y bytes of every batch, in step order",
                final_loss=float(loss), checkpoint_weights_sha256=ck_hashes, weights_sha256=C.weights_sha256(p),
                code_sha256=code_at_start, code_sha256_at_end=C.code_sha256(),
                trainer_sha256=this_at_start, trainer_sha256_at_end=this_sha256(),
                numerics=C.numerics(), param_count=C.param_count(p), train_seconds=time.time() - t0,
                train_windows={t: int(len(w["x"])) for t, w in tw.items()},
                windows_with_fact={t: int(w["has_fact"].sum()) for t, w in tw.items()},
                real_narrative_windows_removed=tw["real_naranjo"]["narrative_windows_removed"],
                gold_overlap_dropped={t: int(w["dropped"]) for t, w in tw.items()},
                facts_lost_to_window_cut={t: int(w["lost"]) for t, w in tw.items()},
                arch=dict(version=2, D=C.D, NL=C.NL, NH=C.NH, FF=C.FF, KCONV=C.KCONV, W=C.W, NC=C.NC,
                          layers=list(C.LAYERS), NLAB_per_layer=list(C.LAYER_NLAB)))
    return p, meta


if __name__ == "__main__":
    args = sys.argv[1:]
    stop_at = None
    if "--stop-at" in args:
        i = args.index("--stop-at")
        stop_at = int(args[i + 1])
        del args[i:i + 2]
    seed, steps, every, out = int(args[0]), int(args[1]), int(args[2]), args[3]
    ckpts = sorted(set(range(every, steps + 1, every)) | ({REPLAY_STEP} if steps >= REPLAY_STEP else set()))
    _, meta = train(seed, steps, ckpts, out, stop_at=stop_at)
    with open(out + ".meta.json", "w") as fh:
        json.dump(meta, fh, indent=1, sort_keys=True)
    print("weights_sha256", meta["weights_sha256"])
