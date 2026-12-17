"""train_silver2.py -- phase 2d: fine-tune extractor v2 on the silver tier from a warm start (README section 13).

    python train_silver2.py train CONFIG OUTPREFIX [--init W.npz] [--mix t=12,p=10,r=8,s=2] [--lr X] [--steps N]
                                  [--stop-at N]
    python train_silver2.py replay-check FULL.meta.json REPLAY.meta.json OUT.json

``CONFIG`` is one of the three pre-registered configurations (README 13.2):

    config   start         mix per batch of 32 (template / PHEE / real / silver)   silver layer-A ``O``
    C1       v2 weights    12 / 10 / 4 / 6   (phase 2c's mix)                      trained
    C2       v2 weights    12 / 10 / 8 / 2                                         trained
    C3       v2 weights    12 / 10 / 8 / 2                                         masked (ignored by the loss)

and all three share peak learning rate 2e-4, 1,500 steps and checkpoints every 250 steps (+ step 150 for the
replay).  The ``--init`` / ``--mix`` / ``--lr`` / ``--steps`` flags exist for experiments outside the
pre-registration; every value actually used goes into the training meta, and the phase-2d runs use none of them.

Why a second file and not new flags on ``train_silver.py``?  Phase 2c's committed meta records the sha256 of
``train_silver.py`` (``f04b12e8...``).  Editing that file would make 2c's trainer hash unreproducible, so this
module *imports* it -- its four pools, its covered-document rule for ``real_naranjo`` (README 12.8) and its
sampler -- and changes only three things:

1. **the start.**  ``C.init(PRNGKey(seed))`` becomes ``C.load_weights(v2)``.  The v2 checkpoint holds weights
   only, no AdamW moments, so the optimiser starts from zero moments and the schedule's 150-step warmup is what
   keeps its first (badly scaled) updates small.  The init file's sha256 and its weights sha256 are checked
   against the pinned values before step 1 and are written to the meta.
2. **the batch mix and the learning rate**, from the configuration table above.
3. **(C3 only) the silver ``O`` mask.**  Every layer-A label of a silver training window that is ``O`` becomes
   ``-1``, the label ``C.loss_fn`` already gives weight 0 (it is how a fact cut by a window edge is ignored).
   A silver window then trains only the ``B`` / ``I`` labels of the sentences the local model quoted; the
   unquoted remainder -- which holds evidence the model never pointed at -- is no longer taught as "not
   evidence" (FINDINGS, phase 2c, hypothesis 1).

``adj106_core.py`` (model, loss, decoding, hashing) is imported unchanged, so a phase-2d record carries v2's
``code_sha256``.  Like the other trainers: one process on one core under ``adj106_core``'s deterministic XLA flags,
and the three source files are hashed before the first step and after the last.  A fixed seed (0) and a fixed
data-stream seed (1000) make every run a pure function of (configuration, code, data, init weights), which is what
the 150-step replay checks.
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
import train_silver as TS

HERE = os.path.dirname(os.path.abspath(__file__))

#: The warm start: extractor v2 as committed (README 10, selected step 4000).  Both hashes are pinned in README 13.2;
#: ``file`` is the sha256 of the .npz bytes, ``weights`` is ``C.weights_sha256`` of the loaded parameters.
V2_INIT = os.path.join(HERE, "weights", "extractor_v2_step4000.npz")
V2_INIT_FILE_SHA256 = "62a5a139def373027507a278f98f89068d797d3400bcc294896ac1e47f1e7505"
V2_INIT_WEIGHTS_SHA256 = "eae897910d978f585797a7f0530faac5e0ca96b46f36f8130fecb8ecac1cd612"

#: Peak learning rate (README 13.2): one tenth of v2's from-scratch peak 2e-3.  v2's own cosine schedule had decayed
#: to about 1.6e-4 by step 4000, the checkpoint we start from, so the fine-tune's largest steps are about the size of
#: v2's last ones -- small enough not to undo the warm start, large enough to move the model in 1,500 steps.
PEAK_LR = 2e-4
STEPS = 1500
CKPT_EVERY = 250
REPLAY_STEP = TS.REPLAY_STEP          # 150, as phases 2b and 2c

MIX_2C = dict(template=12, phee=10, real_naranjo=4, real_silver=6)
MIX_LOW = dict(template=12, phee=10, real_naranjo=8, real_silver=2)
CONFIGS = {
    "C1": dict(mix=MIX_2C, mask_silver_o=False),
    "C2": dict(mix=MIX_LOW, mask_silver_o=False),
    "C3": dict(mix=MIX_LOW, mask_silver_o=True),
}
#: short keys accepted by ``--mix``
MIX_KEYS = {"t": "template", "p": "phee", "r": "real_naranjo", "s": TS.SILVER}


def this_sha256() -> str:
    return C.file_sha256(os.path.abspath(__file__))


def trainers_sha256() -> dict:
    """Both trainer files: this one and the phase-2c module it imports (its pools and sampler are part of the run)."""
    return {"train_silver2.py": this_sha256(), "train_silver.py": TS.this_sha256()}


def parse_mix(s: str) -> dict:
    """``t=12,p=10,r=8,s=2`` -> the four-pool mix.  All four pools must be named, each once, and the batch must stay
    32 windows: the loss normalisation and the comparison with phase 2c assume v2's batch size."""
    out = {}
    for part in s.split(","):
        k, _, v = part.partition("=")
        k = MIX_KEYS.get(k.strip(), k.strip())
        if k not in MIX_KEYS.values() or k in out:
            raise ValueError(f"--mix: bad or repeated pool {part!r}")
        n = int(v)
        if n < 0:
            raise ValueError(f"--mix: negative count {part!r}")
        out[k] = n
    if set(out) != set(MIX_KEYS.values()):
        raise ValueError("--mix: name all four pools (t, p, r, s)")
    if sum(out.values()) != C.HP["bs"]:
        raise ValueError(f"--mix: the counts must sum to {C.HP['bs']}")
    # keep the sampler's pool order (template, phee, real, silver): the batch stream depends on it
    return {k: out[k] for k in MIX_2C}


def run_config(name: str, mix: dict | None = None, lr: float | None = None, steps: int | None = None) -> dict:
    """The resolved run configuration: a pre-registered one, with any explicit overrides recorded as such."""
    if name not in CONFIGS:
        raise ValueError(f"unknown configuration {name!r}; one of {sorted(CONFIGS)}")
    base = CONFIGS[name]
    cfg = dict(name=name, mix=dict(mix or base["mix"]), mask_silver_o=base["mask_silver_o"],
               peak_lr=PEAK_LR if lr is None else float(lr), steps=STEPS if steps is None else int(steps),
               ckpt_every=CKPT_EVERY)
    cfg["overrides"] = sorted(k for k, v in (("mix", mix), ("lr", lr), ("steps", steps)) if v is not None)
    cfg["pre_registered"] = not cfg["overrides"]
    return cfg


def hparams(cfg: dict) -> dict:
    """v2 / phase 2c hyper-parameters with this configuration's mix and peak learning rate."""
    return dict(TS.HP, mix=cfg["mix"], lr=cfg["peak_lr"])


def mask_silver_o(w: dict) -> dict:
    """C3: layer-A ``O`` labels of silver windows -> -1 (ignored by ``C.loss_fn``).

    Only ``O`` (0) changes.  ``B`` / ``I`` labels (> 0), padding (-2) and straddling facts (-1) stay as they were,
    and layer B is left alone (the silver pool does not annotate it, so its loss is 0 anyway).  ``has_fact`` is
    unchanged, so the sampler draws exactly the windows it would draw in C2."""
    y = w["y"].copy()
    a = y[:, 0]                       # a view of layer A (layer order: C.LAYERS = ("item", "other"))
    n = int((a == C.O_LABEL).sum())
    a[a == C.O_LABEL] = -1
    return dict(w, y=y, masked_o_bytes=n)


def load_train_windows(cfg: dict) -> dict:
    tw = TS.load_train_windows()
    if cfg["mask_silver_o"]:
        tw[TS.SILVER] = mask_silver_o(tw[TS.SILVER])
    return tw


def load_init(path: str, expect_file: str | None, expect_weights: str | None):
    """Load the warm-start weights, refusing a file that is not the pinned one."""
    file_sha = C.file_sha256(path)
    if expect_file is not None and file_sha != expect_file:
        raise SystemExit(f"init: {path} is not the pinned file (sha256 {file_sha[:8]}...)")
    p = C.load_weights(path)
    w_sha = C.weights_sha256(p)
    if expect_weights is not None and w_sha != expect_weights:
        raise SystemExit(f"init: weights sha256 {w_sha[:8]}... is not the pinned one")
    return p, file_sha, w_sha


def train(cfg: dict, seed: int, outprefix: str, init_path: str = V2_INIT, stop_at: int | None = None, log=None):
    """``train_silver.train`` with a warm start, the configuration's mix / learning rate and (C3) the ``O`` mask."""
    log = log or sys.stderr
    code_at_start, trainers_at_start = C.code_sha256(), trainers_sha256()
    pinned = os.path.abspath(init_path) == os.path.abspath(V2_INIT)
    p, init_file_sha, init_w_sha = load_init(init_path, V2_INIT_FILE_SHA256 if pinned else None,
                                             V2_INIT_WEIGHTS_SHA256 if pinned else None)
    hp = hparams(cfg)
    steps = cfg["steps"]
    tw = load_train_windows(cfg)
    ckpt_steps = sorted(set(range(cfg["ckpt_every"], steps + 1, cfg["ckpt_every"]))
                        | ({REPLAY_STEP} if steps >= REPLAY_STEP else set()))
    sched = optax.warmup_cosine_decay_schedule(0.0, hp["lr"], min(hp["warmup"], steps // 5), steps,
                                               hp["lr"] * hp["final_frac"])
    opt = optax.chain(optax.clip_by_global_norm(hp["clip"]), optax.adamw(sched, weight_decay=hp["wd"]))
    st = opt.init(p)                  # zero moments: the v2 checkpoint stores no optimiser state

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
    loss = float("nan")
    for i in range(last):
        b = TS.sample_batch(rng, tw, hp)
        man.update(b["x"].tobytes() + b["y"].tobytes())
        p, st, loss = step(p, st, {k: jnp.asarray(v) for k, v in b.items()})
        n = i + 1
        if n % 100 == 0 or n == last:
            print(f"[{cfg['name']} s{seed}] step {n} loss {float(loss):.4f} ({time.time() - t0:.0f}s)", file=log, flush=True)
        if n in ckpt_steps or n == last:
            C.save_weights(p, f"{outprefix}.step{n}.npz")
            ck_hashes[n] = C.weights_sha256(p)
            ck_batches[n] = man.copy().hexdigest()
    with open(os.path.join(C.DATA_DIR, "manifest.json"), "rb") as fh:
        man_bytes = fh.read()
    pins = json.loads(man_bytes.decode("utf-8"))["files_sha256"]
    meta = dict(config=cfg, init_seed=seed, data_seed=1000 + seed, steps=steps, steps_run=last, hparams=hp,
                checkpoint_steps=ckpt_steps, optimizer="adamw+clip (fresh moments)", schedule="warmup_cosine_decay",
                trainer="train_silver2.py (README 13)",
                init=dict(path=os.path.relpath(os.path.abspath(init_path), HERE), file_sha256=init_file_sha,
                          weights_sha256=init_w_sha, pinned_v2=pinned),
                training_data_files_sha256={k: C.READ_SHA256[k] for k in sorted(C.READ_SHA256)},
                data_manifest_files_sha256=pins, data_manifest_json_sha256=C.sha_bytes(man_bytes),
                training_data_manifest_sha256=man.hexdigest(), checkpoint_batches_sha256=ck_batches,
                manifest_def="sha256 over x bytes then y bytes of every batch, in step order",
                final_loss=float(loss), checkpoint_weights_sha256=ck_hashes, weights_sha256=C.weights_sha256(p),
                code_sha256=code_at_start, code_sha256_at_end=C.code_sha256(),
                trainers_sha256=trainers_at_start, trainers_sha256_at_end=trainers_sha256(),
                numerics=C.numerics(), param_count=C.param_count(p), train_seconds=time.time() - t0,
                train_windows={t: int(len(w["x"])) for t, w in tw.items()},
                windows_with_fact={t: int(w["has_fact"].sum()) for t, w in tw.items()},
                real_narrative_windows_removed=tw["real_naranjo"]["narrative_windows_removed"],
                silver_o_bytes_masked=tw[TS.SILVER].get("masked_o_bytes", 0),
                gold_overlap_dropped={t: int(w["dropped"]) for t, w in tw.items()},
                facts_lost_to_window_cut={t: int(w["lost"]) for t, w in tw.items()},
                arch=dict(version=2, D=C.D, NL=C.NL, NH=C.NH, FF=C.FF, KCONV=C.KCONV, W=C.W, NC=C.NC,
                          layers=list(C.LAYERS), NLAB_per_layer=list(C.LAYER_NLAB)))
    return p, meta


def replay_check(full: dict, replay: dict) -> dict:
    """A separate run stopped at step N must equal the full run's step-N checkpoint: weights, batch stream, and
    everything the run is a function of (configuration, seed, schedule length, init, data, code, trainers)."""
    n = replay["steps_run"]
    res = dict(step=n, config=full["config"]["name"],
               full_weights=full["checkpoint_weights_sha256"].get(str(n)), replay_weights=replay["weights_sha256"],
               full_batches=full["checkpoint_batches_sha256"].get(str(n)),
               replay_batches=replay["checkpoint_batches_sha256"].get(str(n)))
    res["weights_equal"] = res["full_weights"] is not None and res["full_weights"] == res["replay_weights"]
    res["batches_equal"] = res["full_batches"] is not None and res["full_batches"] == res["replay_batches"]
    same = {k: full[k] == replay[k] for k in ("config", "init_seed", "steps", "init", "training_data_files_sha256",
                                              "hparams")}
    same["code"] = len({full["code_sha256"], full["code_sha256_at_end"], replay["code_sha256"],
                        replay["code_sha256_at_end"]}) == 1
    same["trainers"] = (full["trainers_sha256"] == full["trainers_sha256_at_end"] == replay["trainers_sha256"]
                        == replay["trainers_sha256_at_end"])
    res["same_inputs"] = same
    res["bit_identical"] = res["weights_equal"] and res["batches_equal"] and all(same.values())
    return res


def main(argv: list[str]) -> None:
    if not argv or argv[0] not in ("train", "replay-check"):
        raise SystemExit(__doc__)
    if argv[0] == "replay-check":
        full, rep = (json.load(open(p)) for p in argv[1:3])
        res = replay_check(full, rep)
        with open(argv[3], "w") as fh:
            json.dump(res, fh, indent=1, sort_keys=True)
        print(json.dumps(res, indent=1, sort_keys=True))
        if not res["bit_identical"]:
            raise SystemExit("replay: NOT bit-identical")
        return
    args = argv[1:]
    opts = {}
    for flag in ("--init", "--mix", "--lr", "--steps", "--stop-at"):
        if flag in args:
            i = args.index(flag)
            opts[flag] = args[i + 1]
            del args[i:i + 2]
    if len(args) != 2:
        raise SystemExit(__doc__)
    name, out = args
    cfg = run_config(name, mix=parse_mix(opts["--mix"]) if "--mix" in opts else None,
                     lr=float(opts["--lr"]) if "--lr" in opts else None,
                     steps=int(opts["--steps"]) if "--steps" in opts else None)
    stop_at = int(opts["--stop-at"]) if "--stop-at" in opts else None
    _, meta = train(cfg, 0, out, init_path=opts.get("--init", V2_INIT), stop_at=stop_at)
    with open(out + ".meta.json", "w") as fh:
        json.dump(meta, fh, indent=1, sort_keys=True)
    print("weights_sha256", meta["weights_sha256"])


if __name__ == "__main__":
    main(sys.argv[1:])
