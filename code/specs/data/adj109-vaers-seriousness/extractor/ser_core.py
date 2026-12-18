"""ser_core.py -- arm A: the provenance-aware criterion tagger (README 7, 15).

THE IDEA
--------
The model never writes anything and never decides seriousness. It reads the bytes of the
shown narrative (the same 2,000-byte cut every arm reads) and puts one label on every byte:

    O       not a criterion statement
    B-c     a statement of criterion c begins here       (c = one of the six criteria)
    I-c     it continues here

    "... she was hospitalized for 3 days ..."
             B I I I I I I I I I I                 (B-hospitalised, I-hospitalised)
             [byte_start, byte_end) -> quote = shown[byte_start:byte_end]   (by construction)

The tagged spans then go through the SAME deterministic steps as arm A0: the cue rules
(facts/cues.py) give each span its polarity, subject, timing and setting, and the rulebook
(rulebook/seriousness.py, proven equal to seriousness.adj) decides. So arm A differs
from A0 in exactly one place: which byte ranges are criterion mentions. A0 takes every
lexicon match; A learns, from the reporters' flags, which mentions are criterion
statements the reporter also ticked. That is ADJ107's comparison (a learned filter
against a hand-written one), on a different task.

Training labels (README 6.2, 15.1), train split only:

    a criterion mention (lexicon + cues) in a report ...                label
    whose flag for that criterion is Y, passing every gate, no claim    B/I-c   (verified span)
    whose flag for that criterion is N                                  O       (negative span)
    anything else (flag Y but a gate fails, or a claim-list mention)    ignored (-1): unknown

The encoder is ADJ107's (itself ADJ106's extractor-v2) unchanged in shape: byte
embedding, learned positions, a width-5 depthwise convolution, 3 bidirectional
transformer layers, D = 128, 4 heads, FF = 512, windows of W = 320 bytes, with a 13-label
head. CPU only, single-threaded XLA, float32: the replayable-numerics recipe.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import re
import sys
import time

os.environ.setdefault("JAX_PLATFORMS", "cpu")
os.environ.setdefault("XLA_FLAGS", "--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=1")
os.environ.setdefault("OMP_NUM_THREADS", "1")

import jax  # noqa: E402
import jax.numpy as jnp  # noqa: E402
import numpy as np  # noqa: E402
import optax  # noqa: E402

jax.config.update("jax_platforms", "cpu")

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
for _sub in ("builder", "facts", "rulebook"):
    sys.path.insert(0, os.path.join(ROOT, _sub))

import cues as CU  # noqa: E402
import extract as X  # noqa: E402
import lexicon as LX  # noqa: E402
import paths  # noqa: E402
import seriousness as R  # noqa: E402

# ---------------------------------------------------------------------------------------
# Bytes and windows.
# ---------------------------------------------------------------------------------------
W = 320
PAD = 256
VOCAB = 257
O_LABEL = 0
KINDS = R.CRITERIA                       # the six criteria, in a fixed order
NLAB = 1 + 2 * len(KINDS)                # O, then (B-c, I-c) for each criterion: 13


def b_label(kind: str) -> int:
    return 1 + 2 * KINDS.index(kind)


def i_label(kind: str) -> int:
    return 2 + 2 * KINDS.index(kind)


def kind_of(label: int) -> str | None:
    """The criterion of a B or I label; None for O."""
    return None if label == O_LABEL else KINDS[(label - 1) // 2]
_SENT_END = re.compile(rb"\n|(?<=[.!?;])[ \t]+(?=[A-Z0-9(\[])")


def _char_boundary_back(raw: bytes, i: int, lo: int) -> int:
    """Largest j <= i, j > lo, such that raw[j] is not a UTF-8 continuation byte."""
    while i > lo + 1 and 0x80 <= raw[i] < 0xC0:
        i -= 1
    return i


def segments(raw: bytes) -> list[tuple[int, int]]:
    """Sentence-ish segments covering raw; a segment longer than W is split at the last space."""
    cuts, pos = [], 0
    for m in _SENT_END.finditer(raw):
        cuts.append((pos, m.end()))
        pos = m.end()
    if pos < len(raw):
        cuts.append((pos, len(raw)))
    out: list[tuple[int, int]] = []
    for s, e in cuts:
        while e - s > W:
            cut = raw.rfind(b" ", s + W // 2, s + W)
            cut = cut + 1 if cut != -1 else _char_boundary_back(raw, s + W, s)
            out.append((s, cut))
            s = cut
        if e > s:
            out.append((s, e))
    return out


def windows(raw: bytes) -> list[tuple[int, int]]:
    """Greedy packing of segments into windows of at most W bytes."""
    out: list[tuple[int, int]] = []
    cur_s = cur_e = None
    for s, e in segments(raw):
        if cur_s is None:
            cur_s, cur_e = s, e
        elif e - cur_s <= W:
            cur_e = e
        else:
            out.append((cur_s, cur_e))
            cur_s, cur_e = s, e
    if cur_s is not None:
        out.append((cur_s, cur_e))
    return out


def encode_window(raw: bytes, s: int, e: int) -> np.ndarray:
    x = np.full(W, PAD, np.int32)
    x[: e - s] = np.frombuffer(raw[s:e], np.uint8)
    return x


def label_window(spans: list[tuple[int, int, int]], s: int, e: int) -> np.ndarray:
    """Per-byte labels of window [s, e) from ``spans`` = [(byte_start, byte_end, kind_or_-1)].

    A kind index k labels its span B/I; -1 marks bytes to ignore (unknown status). A span
    that straddles the window cut is ignored in this window rather than cut in two.
    Padding is -2."""
    y = np.full(W, -2, np.int16)
    y[: e - s] = O_LABEL
    for fs, fe, k in spans:
        if fs < e and fe > s:
            if k >= 0 and fs >= s and fe <= e:
                y[fs - s] = 1 + 2 * k
                y[fs - s + 1: fe - s] = 2 + 2 * k
            else:
                y[max(fs, s) - s: min(fe, e) - s] = -1
    return y


# ---------------------------------------------------------------------------------------
# Training rows (README 15.1). Only the train split is ever passed in.
#
#   pool    reports                                                 target
#   pos     at least one verified span                              B/I on verified spans
#   neg     criterion mentions, but no verified span                O (unknown spans ignored)
#   bg      no criterion mention at all                             all O
#
# A mention whose status is unknown (the flag is ticked but a gate rejects it, or it sits
# in a legal-claim list, README 13.5) is ignored in the loss: an O there could be a wrong
# negative and a B there a wrong positive.
#
# A criterion mention in a report whose flag is N is O for arm A (``flag_n="O"``). Phase 2c
# (README 17) ignores it instead (``flag_n="ignore"``): reporters often leave a box
# unticked even when the narrative says "hospitalized", so O there teaches the tagger to
# guess the tick rather than to find the mention (README 16.4).
# ---------------------------------------------------------------------------------------

FLAG_N = ("O", "ignore")


def span_labels(r: dict, flag_n: str = "O") -> tuple[str, list[tuple[int, int, int]]]:
    """(pool, [(byte_start, byte_end, kind index or -1)]) for one train report, over the
    shown cut. Non-criterion mentions (ER, office) are plain O.

    ``flag_n`` says what a criterion mention in a report whose flag is N becomes: ``"O"``
    (arm A, README 15.1: a negative span) or ``"ignore"`` (phase 2c, README 17: its status
    is treated as unknown, so the loss neither rewards nor punishes tagging it)."""
    if flag_n not in FLAG_N:
        raise ValueError(f"flag_n must be one of {FLAG_N}")
    out = []
    for f in X.facts(r["text"], r["vax_year"]):
        if f["kind"] not in KINDS:
            continue
        s, e = f["span"]
        if not r["flags"][LX.FLAG_OF[f["kind"]]]:
            if flag_n == "ignore":
                out.append((s, e, -1))                          # 2c: unknown, ignored
            continue                                            # arm A: negative span, O
        if R.gate_of(f) is None and "claim" not in f["cues"]:
            out.append((s, e, KINDS.index(f["kind"])))           # verified span
        else:
            out.append((s, e, -1))                              # unknown: ignored
    has_mention = any(k in KINDS for k, _, _ in LX.mentions(X.shown(r["text"])))
    pool = "pos" if any(k >= 0 for _, _, k in out) else ("neg" if has_mention else "bg")
    return pool, out


def build_windows(records: list[dict], flag_n: str = "O") -> dict:
    """Windows per pool: x (n, W) int32, y (n, W) int16, and ``focus``: whether the window
    holds a verified span (pos) or a criterion mention (neg), which the batch mix samples."""
    acc = {k: dict(x=[], y=[], focus=[]) for k in ("pos", "neg", "bg")}
    counts = dict(verified=0, unknown=0, lost=0)
    for r in records:
        if r["split"] != "train":
            raise ValueError("build_windows is for the train split only")
        pool, spans = span_labels(r, flag_n)
        raw = X.shown(r["text"]).encode("utf-8")
        wins = windows(raw)
        for fs, fe, k in spans:
            counts["verified" if k >= 0 else "unknown"] += 1
            if k >= 0 and not any(s <= fs and fe <= e for s, e in wins):
                counts["lost"] += 1
        for s, e in wins:
            y = label_window(spans, s, e)
            if pool == "pos":
                focus = bool(((y > 0) & (y % 2 == 1)).any())
            elif pool == "neg":
                seg = raw[s:e].decode("utf-8", "ignore")
                focus = any(k in KINDS for k, _, _ in LX.mentions(seg))
            else:
                focus = True
            acc[pool]["x"].append(encode_window(raw, s, e))
            acc[pool]["y"].append(y)
            acc[pool]["focus"].append(focus)
    out = {}
    for k, v in acc.items():
        out[k] = dict(x=np.stack(v["x"]) if v["x"] else np.zeros((0, W), np.int32),
                      y=np.stack(v["y"]) if v["y"] else np.zeros((0, W), np.int16),
                      focus=np.array(v["focus"], bool))
    out["counts"] = counts
    return out


# ---------------------------------------------------------------------------------------
# The model.
# ---------------------------------------------------------------------------------------
D, NL, NH, FF, KCONV = 128, 3, 4, 512, 5
DH = D // NH


def init(key):
    ks = iter(jax.random.split(key, 64))

    def n(shape, s=0.02):
        return jax.random.normal(next(ks), shape) * s

    one, zero = jnp.ones(D), jnp.zeros(D)
    p = dict(tok=n((VOCAB, D)), pos=n((W, D)), conv=n((KCONV, D), 0.1), lnf=(one, zero), layers=[],
             head=dict(w=n((D, NLAB)), b=jnp.zeros(NLAB)))
    for _ in range(NL):
        p["layers"].append(dict(
            ln1=(one, zero), qkv=n((D, 3 * D)), o=n((D, D)),
            ln2=(one, zero), w1=n((D, FF)), b1=jnp.zeros(FF), w2=n((FF, D)), b2=zero))
    return p


def ln(h, g, b):
    m = h.mean(-1, keepdims=True)
    v = ((h - m) ** 2).mean(-1, keepdims=True)
    return (h - m) / jnp.sqrt(v + 1e-5) * g + b


def forward(p, x):
    """x: (B, T) byte ids -> (B, T, 3) logits. Bidirectional; padding masked out of attention."""
    B, T = x.shape
    key_ok = (x != PAD)[:, None, None, :]
    h = p["tok"][x] + p["pos"][:T]
    hp = jnp.pad(h, ((0, 0), (KCONV // 2, KCONV // 2), (0, 0)))
    h = h + sum(hp[:, k: k + T] * p["conv"][k] for k in range(KCONV))
    for lp in p["layers"]:
        a = ln(h, *lp["ln1"])
        q, k, v = jnp.split(a @ lp["qkv"], 3, -1)

        def sh(z):
            return z.reshape(B, T, NH, DH).transpose(0, 2, 1, 3)
        q, k, v = sh(q), sh(k), sh(v)
        s = q @ k.transpose(0, 1, 3, 2) / np.sqrt(DH)
        w = jax.nn.softmax(jnp.where(key_ok, s, -1e9), -1)
        h = h + (w @ v).transpose(0, 2, 1, 3).reshape(B, T, D) @ lp["o"]
        a = ln(h, *lp["ln2"])
        h = h + jax.nn.gelu(a @ lp["w1"] + lp["b1"]) @ lp["w2"] + lp["b2"]
    h = ln(h, *p["lnf"])
    return h @ p["head"]["w"] + p["head"]["b"]


ENTITY_WEIGHT = 3.0


def loss_fn(p, b):
    """Cross entropy; span bytes weigh ENTITY_WEIGHT, O bytes 1, ignore (-1) and padding (-2) 0."""
    lg = forward(p, b["x"])
    y = b["y"]
    picked = jnp.take_along_axis(lg, jnp.clip(y, 0, NLAB - 1)[..., None], -1)[..., 0]
    ce = jax.scipy.special.logsumexp(lg, -1) - picked
    wgt = jnp.where(y > 0, ENTITY_WEIGHT, 1.0) * (y >= 0)
    return (ce * wgt).sum() / jnp.maximum(wgt.sum(), 1.0)


# ---------------------------------------------------------------------------------------
# Weights and hashing.
# ---------------------------------------------------------------------------------------

def flat_params(p):
    leaves = jax.tree_util.tree_flatten_with_path(p)[0]
    return {jax.tree_util.keystr(k): np.asarray(v, np.float32) for k, v in leaves}


def weights_sha256(p) -> str:
    h = hashlib.sha256()
    for k, v in sorted(flat_params(p).items()):
        h.update(k.encode() + str(v.shape).encode())
        h.update(np.ascontiguousarray(v).tobytes())
    return h.hexdigest()


def save_weights(p, path: str) -> None:
    """Weights are learned from narratives (README 6.6): written through ``open_private``
    (outside any git tree, no symlink or hard link at the path, mode 0600)."""
    with paths.open_private(path, "checkpoint", "wb") as fh:
        np.savez(fh, **flat_params(p))


def load_weights(path: str):
    tmpl = init(jax.random.PRNGKey(0))
    z = np.load(path, allow_pickle=False)
    leaves, treedef = jax.tree_util.tree_flatten_with_path(tmpl)
    return jax.tree_util.tree_unflatten(treedef, [jnp.asarray(z[jax.tree_util.keystr(k)]) for k, _ in leaves])


def param_count(p) -> int:
    return int(sum(v.size for v in flat_params(p).values()))


def code_sha256() -> str:
    """sha256 of this file and the lexicon, cue rules, fact extraction and rulebook it
    labels and decides with: a change to any of them changes the training labels."""
    h = hashlib.sha256()
    for path in (os.path.join(HERE, "ser_core.py"), LX.__file__, CU.__file__, X.__file__, R.__file__):
        with open(path, "rb") as fh:
            h.update(hashlib.sha256(fh.read()).digest())
    return h.hexdigest()


def numerics() -> dict:
    return dict(dtype="float32", backend=jax.default_backend(), xla_flags=os.environ.get("XLA_FLAGS", ""),
                jax=jax.__version__, optax=optax.__version__, numpy=np.__version__)


# ---------------------------------------------------------------------------------------
# Training (README 12.1).
# ---------------------------------------------------------------------------------------
HP = dict(lr=2e-3, wd=0.01, warmup=150, final_frac=0.05, clip=1.0, steps=3000,
          mix=dict(pos=16, neg=10, any=6), ckpt=(1000, 2000, 3000), flag_n="O")


def sample_batch(rng: np.random.Generator, tw: dict, hp: dict = HP) -> dict:
    """16 windows holding a verified span, 10 'neg' windows holding a criterion mention, 6 drawn
    from all pools (weighted by size). Fixed composition, so every step sees all three."""
    xs, ys = [], []
    for pool, n in (("pos", hp["mix"]["pos"]), ("neg", hp["mix"]["neg"])):
        idx = np.flatnonzero(tw[pool]["focus"])
        pick = rng.choice(idx, n)
        xs.append(tw[pool]["x"][pick])
        ys.append(tw[pool]["y"][pick])
    sizes = np.array([len(tw[k]["x"]) for k in ("pos", "neg", "bg")], float)
    which = rng.choice(3, hp["mix"]["any"], p=sizes / sizes.sum())
    for k, pool in enumerate(("pos", "neg", "bg")):
        m = int((which == k).sum())
        if m:
            pick = rng.integers(0, len(tw[pool]["x"]), m)
            xs.append(tw[pool]["x"][pick])
            ys.append(tw[pool]["y"][pick])
    return dict(x=np.concatenate(xs).astype(np.int32), y=np.concatenate(ys).astype(np.int32))


# ---------------------------------------------------------------------------------------
# Resumable training. The container this runs in can restart without warning, and a 3,000-step
# run takes about an hour, so every ``save_every`` steps the full training state is saved to
# {outprefix}.resume.npz: parameters, optimizer state (Adam moments and the schedule count),
# the step, the checkpoint records so far, and the batch manifest digest.
#
# The batch sampler's random state is not saved; it is *replayed*. Resuming at step n draws the
# first n batches again (sampling only, no gradients: seconds) and folds them into a fresh
# manifest. That restores the generator exactly, and the replayed digest must equal the saved
# one, so a resume over different data, a different seed or changed sampling code is refused.
# The code hash, hyperparameters (so a different --steps, which reshapes the learning-rate
# schedule, cannot be spliced on), numerics and seed must also match, the step must lie inside
# the run, and the restored weights must hash to the value saved with them. Restored arrays
# are bit-exact (npz keeps dtype), and the jitted step is deterministic on CPU, so a resumed
# run ends with the same weights as one that never stopped. ``test_train_resume_is_bit_identical`` checks exactly that.
# ---------------------------------------------------------------------------------------
HEX64 = re.compile(r"[0-9a-f]{64}")
MAX_META_BYTES = 1 << 20


def hparams_json(hp: dict) -> dict:
    """``hp`` as the meta records it (tuples become lists)."""
    return {k: (list(v) if isinstance(v, tuple) else v) for k, v in hp.items()}


def state_sha256(leaves) -> str:
    """sha256 over every array of (params, optimizer state): index, dtype, shape, bytes."""
    h = hashlib.sha256()
    for k, v in enumerate(leaves):
        a = np.ascontiguousarray(np.asarray(v))
        h.update(f"{k}|{a.dtype.str}|{a.shape}|".encode())
        h.update(a.tobytes())
    return h.hexdigest()


def save_state(path: str, p, st, n: int, ck: dict, man_hex: str, run: dict, seconds: float, resumes: int) -> None:
    """Write the state atomically and durably: the bytes are fsynced before the rename and the
    directory after it, so even a machine crash leaves either the old state or the new one.
    ``run`` is what a resume must match: code hash, hyperparameters, numerics and seed."""
    leaves = jax.tree_util.tree_leaves((p, st))
    meta = json.dumps(dict(n=n, ck={str(k): v for k, v in ck.items()}, man=man_hex, run=run,
                           state=state_sha256(leaves), seconds=float(seconds), resumes=resumes, leaves=len(leaves)),
                      sort_keys=True)
    tmp = path + ".tmp"
    with paths.open_private(tmp, "resume state", "wb") as fh:
        np.savez(fh, meta=np.frombuffer(meta.encode(), np.uint8),
                 **{f"l{i:04d}": np.asarray(v) for i, v in enumerate(leaves)})
        fh.flush()
        os.fsync(fh.fileno())
    os.replace(tmp, path)
    dfd = os.open(os.path.dirname(os.path.abspath(path)), os.O_RDONLY)
    try:
        os.fsync(dfd)
    finally:
        os.close(dfd)


def _refuse(path: str, why: str):
    raise SystemExit(f"{path}: {why}; refusing to resume")


def _read_member(zf, name: str, shape: tuple, dtype) -> np.ndarray:
    """Read one .npy member by its exact zip name, checking the header's shape and dtype
    before any data is allocated."""
    with zf.open(name) as f:
        major, _ = np.lib.format.read_magic(f)
        if major == 1:
            hshape, fortran, hdtype = np.lib.format.read_array_header_1_0(f)
        else:
            hshape, fortran, hdtype = np.lib.format.read_array_header_2_0(f)
        if tuple(hshape) != tuple(shape) or hdtype != np.dtype(dtype) or fortran:
            raise ValueError(f"{name}: header {hshape} {hdtype} is not {shape} {np.dtype(dtype)}")
        f.seek(0)
        return np.lib.format.read_array(f, allow_pickle=False)


def load_state(path: str, p, st, run: dict, steps: int, ckpt) -> tuple:
    """(p, st, meta) restored into the structure of a fresh (p, st), after checking that the
    state belongs to this run: same code, hyperparameters, numerics and seed; a step strictly
    inside the run; a checkpoint record for exactly the checkpoints already passed, each two
    sha256 digests; and restored arrays that hash to the value saved with them.

    The zip is read member by member under exact names (no duplicates), and every header is
    checked against the model before data is read, so a crafted file cannot inflate in memory.
    The hashes in the file protect against corruption and mix-ups, not against someone able to
    rewrite the scratch directory: that is outside this program's threat model (paths.py).
    Any unreadable or malformed file is refused, not raised as a traceback."""
    import zipfile

    leaves, treedef = jax.tree_util.tree_flatten((p, st))
    want = ["meta.npy"] + [f"l{i:04d}.npy" for i in range(len(leaves))]
    try:
        with zipfile.ZipFile(path) as zf:
            names = zf.namelist()
            if len(names) != len(set(names)) or set(names) != set(want):
                _refuse(path, f"members differ from this model's {len(leaves)} arrays")
            msize = zf.getinfo("meta.npy").file_size
            if msize > MAX_META_BYTES:
                _refuse(path, "meta too large")
            with zf.open("meta.npy") as f:
                major, _ = np.lib.format.read_magic(f)
                hdr = (np.lib.format.read_array_header_1_0 if major == 1 else np.lib.format.read_array_header_2_0)(f)
            if len(hdr[0]) != 1 or hdr[2] != np.dtype(np.uint8):
                _refuse(path, "meta is not a byte array")
            raw = _read_member(zf, "meta.npy", hdr[0], np.uint8)
            meta = json.loads(raw.tobytes().decode("utf-8"))
            got = [_read_member(zf, f"l{i:04d}.npy", np.shape(b), np.asarray(b).dtype) for i, b in enumerate(leaves)]
    except SystemExit:
        raise
    except (OSError, ValueError, KeyError, EOFError, RecursionError, zipfile.BadZipFile) as e:
        _refuse(path, f"unreadable state ({type(e).__name__})")
    if not isinstance(meta, dict) or meta.get("run") != run:
        _refuse(path, "saved under other code, hyperparameters, numerics or seed")
    n = meta.get("n")
    if type(n) is not int or not 0 < n < steps:
        _refuse(path, "step out of range")
    ck = meta.get("ck")
    passed = {str(c) for c in ckpt if c <= n}
    if not isinstance(ck, dict) or set(ck) != passed or not all(
            isinstance(v, dict) and set(v) == {"weights_sha256", "batches_sha256"}
            and all(isinstance(x, str) and HEX64.fullmatch(x) for x in v.values()) for v in ck.values()):
        _refuse(path, "checkpoint records malformed")
    sec, res = meta.get("seconds"), meta.get("resumes")
    if not (type(sec) is float and math.isfinite(sec) and 0 <= sec < 1e9 and type(res) is int and 0 <= res < steps
            and isinstance(meta.get("man"), str) and HEX64.fullmatch(meta["man"])):
        _refuse(path, "meta fields malformed")
    if state_sha256(got) != meta.get("state"):
        _refuse(path, "restored arrays do not match their saved hash")
    p, st = jax.tree_util.tree_unflatten(treedef, [jnp.asarray(a) for a in got])
    return p, st, meta


def train(tw: dict, seed: int, outprefix: str, hp: dict = HP, log=None, save_every: int = 200,
          stop_after: int | None = None) -> dict | None:
    """Train; write {outprefix}.step{N}.npz at each checkpoint; return the meta record.
    Everything except wall time is a function of (seed, hp, code, data).

    Resumes from {outprefix}.resume.npz when it exists (see above). ``save_every`` only sets how
    often that state is saved and changes no result. ``stop_after`` (tests) saves the state
    and returns None after that many steps, as a restart would."""
    log = log or sys.stderr
    code_at_start = code_sha256()
    p = init(jax.random.PRNGKey(seed))
    steps = hp["steps"]
    sched = optax.warmup_cosine_decay_schedule(0.0, hp["lr"], hp["warmup"], steps, hp["lr"] * hp["final_frac"])
    opt = optax.chain(optax.clip_by_global_norm(hp["clip"]), optax.adamw(sched, weight_decay=hp["wd"]))
    st = opt.init(p)

    @jax.jit
    def step(p, st, b):
        loss, g = jax.value_and_grad(loss_fn)(p, b)
        u, st = opt.update(g, st, p)
        return optax.apply_updates(p, u), st, loss

    rng = np.random.default_rng(1000 + seed)
    man = hashlib.sha256()
    ck = {}
    start, before, resumes = 0, 0.0, 0
    state_path = f"{outprefix}.resume.npz"
    run = dict(code=code_at_start, hparams=hparams_json(hp), numerics=numerics(), seed=seed)
    if os.path.exists(state_path):
        p, st, meta = load_state(state_path, p, st, run, steps, hp["ckpt"])
        for k in range(1, meta["n"] + 1):
            b = sample_batch(rng, tw, hp)
            man.update(b["x"].tobytes() + b["y"].tobytes())
            if str(k) in meta["ck"]:
                rec = meta["ck"][str(k)]
                if man.copy().hexdigest() != rec["batches_sha256"]:
                    _refuse(state_path, f"replayed batches differ from the saved run at checkpoint {k}")
                try:
                    on_disk = weights_sha256(load_weights(f"{outprefix}.step{k}.npz"))
                except (OSError, ValueError, KeyError, EOFError):
                    on_disk = None
                if on_disk != rec["weights_sha256"]:
                    _refuse(state_path, f"checkpoint {k} on disk does not match its record")
        if man.hexdigest() != meta["man"]:
            _refuse(state_path, "replayed batches differ from the saved run")
        start, before, resumes = meta["n"], meta["seconds"], meta["resumes"] + 1
        ck = {int(k): v for k, v in meta["ck"].items()}
        print(f"[s{seed}] resumed at step {start}", file=log, flush=True)
    t0 = time.time()
    loss = float("nan")
    for i in range(start, steps):
        b = sample_batch(rng, tw, hp)
        man.update(b["x"].tobytes() + b["y"].tobytes())
        p, st, loss = step(p, st, {k: jnp.asarray(v) for k, v in b.items()})
        n = i + 1
        if n % 100 == 0:
            print(f"[s{seed}] step {n} loss {float(loss):.4f} ({before + time.time() - t0:.0f}s)", file=log, flush=True)
        if n in hp["ckpt"]:
            save_weights(p, f"{outprefix}.step{n}.npz")
            ck[n] = dict(weights_sha256=weights_sha256(p), batches_sha256=man.copy().hexdigest())
        if (n % save_every == 0 or n == stop_after) and n < steps:
            save_state(state_path, p, st, n, ck, man.copy().hexdigest(), run, before + time.time() - t0,
                       resumes)
        if n == stop_after:
            return None
    if os.path.exists(state_path):
        os.remove(state_path)
    return dict(seed=seed, data_seed=1000 + seed, hparams=hparams_json(hp),
                checkpoints={str(k): v for k, v in ck.items()}, final_loss=float(loss),
                code_sha256=code_at_start, code_sha256_at_end=code_sha256(), numerics=numerics(),
                param_count=param_count(p), train_seconds=round(before + time.time() - t0, 1),
                resumed=resumes,
                windows={k: int(len(tw[k]["x"])) for k in ("pos", "neg", "bg")},
                focus_windows={k: int(tw[k]["focus"].sum()) for k in ("pos", "neg", "bg")},
                span_counts=dict(tw["counts"]),
                arch=dict(D=D, NL=NL, NH=NH, FF=FF, KCONV=KCONV, W=W, NLAB=NLAB))


# ---------------------------------------------------------------------------------------
# Inference and decoding (README 15.2).
# ---------------------------------------------------------------------------------------
_fwd = jax.jit(forward)


def window_probs(p, raw: bytes, s: int, e: int) -> tuple[np.ndarray, np.ndarray]:
    """(probabilities (e-s, 3) float64, float32 logits) of one window, run alone."""
    lg = np.asarray(_fwd(p, jnp.asarray(encode_window(raw, s, e)[None])))[0, : e - s]
    z = lg.astype(np.float64)
    z = z - z.max(-1, keepdims=True)
    pr = np.exp(z)
    return pr / pr.sum(-1, keepdims=True), lg


def _allowed_prev() -> np.ndarray:
    """allowed_prev[cur, prev] at a word boundary: anything may follow anything, except
    that I-c must follow B-c or I-c of the SAME criterion c."""
    a = np.ones((NLAB, NLAB), bool)
    for k in range(len(KINDS)):
        i = 2 + 2 * k
        a[i, :] = False
        a[i, i - 1] = a[i, i] = True
    return a


def _allowed_inside() -> np.ndarray:
    """allowed_prev[cur, prev] INSIDE a word (README 18). Only two moves are left:

        prev \\ cur   O    B-c   I-c   I-c' (other kind)
        O           yes  no    no    no
        B-c         no   no    yes   no
        I-c         no   no    yes   no

    So a span can neither start nor end between two bytes of one word."""
    a = np.zeros((NLAB, NLAB), bool)
    a[O_LABEL, O_LABEL] = True
    for k in range(len(KINDS)):
        i = 2 + 2 * k
        a[i, i - 1] = a[i, i] = True
    return a


ALLOWED_PREV = _allowed_prev()
ALLOWED_INSIDE = _allowed_inside()


def is_word_byte(b: int) -> bool:
    """A word byte is an ASCII letter or digit, or any byte >= 0x80. Counting every
    non-ASCII byte as a word byte means a UTF-8 character is never split."""
    return b >= 0x80 or (48 <= b <= 57) or (65 <= b <= 90) or (97 <= b <= 122)


def inside_word(raw: bytes, s: int, e: int) -> np.ndarray:
    """For the window raw[s:e], a bool array of length e - s + 1. Entry t is True when the
    boundary just before absolute byte s + t lies inside a word: bytes s+t-1 and s+t are
    both word bytes. Entries 0 and e - s look outside the window, so a window that starts
    or ends mid-word is known to do so."""
    out = np.zeros(e - s + 1, bool)
    for t in range(e - s + 1):
        j = s + t
        out[t] = 0 < j < len(raw) and is_word_byte(raw[j - 1]) and is_word_byte(raw[j])
    return out


def viterbi(lp: np.ndarray, inside: np.ndarray | None = None) -> np.ndarray:
    """Best label path with I-c only after B-c or I-c of the SAME criterion.
    lp: (n, NLAB) log-probabilities. Ties go to the lower label id (np.argmax).

    ``inside`` (optional, length n + 1, from ``inside_word``) turns on whole-word
    decoding (README 18). Where inside[t] is True, the move into byte t must be allowed by
    ALLOWED_INSIDE. inside[0] True means the window starts mid-word, so byte 0 must be O;
    inside[n] True means it ends mid-word, so the last byte must be O. With ``inside``
    left as None the result is exactly the decoder of README 15."""
    n = lp.shape[0]
    if inside is not None and inside.shape != (n + 1,):
        raise ValueError("inside must have one entry per byte boundary (n + 1)")
    NEG = -1e30
    s = lp[0].copy()
    s[2::2] = NEG                                       # no I at the first byte
    if inside is not None and inside[0]:
        s[1:] = NEG                                     # no span may start mid-word
    bp = np.zeros((n, NLAB), np.int16)
    for t in range(1, n):
        allowed = ALLOWED_INSIDE if inside is not None and inside[t] else ALLOWED_PREV
        cand = np.where(allowed, s[None, :], NEG)       # (cur, prev)
        bp[t] = np.argmax(cand, 1)
        s = cand[np.arange(NLAB), bp[t]] + lp[t]
    if inside is not None and inside[n]:
        s[1:] = NEG                                     # no span may end mid-word
    path = np.zeros(n, np.int16)
    path[-1] = int(np.argmax(s))
    for t in range(n - 1, 0, -1):
        path[t - 1] = bp[t, path[t]]
    return path


def snap_and_trim(raw: bytes, s: int, e: int) -> tuple[int, int]:
    """Trim ASCII whitespace; widen outward to UTF-8 character boundaries."""
    while s < e and raw[s] in b" \t\r\n":
        s += 1
    while e > s and raw[e - 1] in b" \t\r\n":
        e -= 1
    if s >= e:
        return s, s
    while s > 0 and 0x80 <= raw[s] < 0xC0:
        s -= 1
    while e < len(raw) and 0x80 <= raw[e] < 0xC0:
        e += 1
    return s, e


def majority_snap(raw: bytes, s: int, e: int, a: int, b: int) -> tuple[int, int] | None:
    """Phase 2e (README 19): snap the decoded span [a, b) of window raw[s:e] (offsets
    relative to the window) to whole words.

    A word is a maximal run of word bytes (``is_word_byte``) clipped to the window. Each
    word the span touches is kept if the span covers MORE than half of its bytes. The span
    becomes first kept word's start .. last kept word's end; with no kept word it is
    dropped (None). Examples, from README 19:

        span        word           covered   result
        ized        localized      4 of 9    dropped (the false-positive fragment)
        ized        realized       4 of 8    dropped (half is not more than half)
        hospitaliz  hospitalized   10 of 12  kept, snapped to the whole word
    """
    w = raw[s:e]
    kept: list[tuple[int, int]] = []
    t = a
    while t < b:
        if not is_word_byte(w[t]):
            t += 1
            continue
        ws = t                                          # walk out to the word's ends
        while ws > 0 and is_word_byte(w[ws - 1]):
            ws -= 1
        we = t
        while we < len(w) and is_word_byte(w[we]):
            we += 1
        covered = min(b, we) - max(a, ws)
        if 2 * covered > we - ws:
            kept.append((ws, we))
        t = we
    if not kept:
        return None
    return kept[0][0], kept[-1][1]


def tag(p, raw: bytes, whole_words: bool = False, majority: bool = False) -> tuple[list[dict], str]:
    """All decoded spans with their criterion, byte offsets and score = mean P(B-c or I-c)
    over the span; and the sha256 of every window's float32 logits in order (the replay
    witness). ``raw`` is the shown cut, encoded.

    Two optional word rules, each changing only what is done with the logits, never the
    logits or their witness:
      * ``whole_words`` (README 18) constrains the Viterbi path itself;
      * ``majority`` (README 19) decodes as usual, then snaps each span with
        ``majority_snap`` and rescores it over its new bytes. Spans of one criterion that
        snap onto overlapping bytes are merged, so one word yields one fact."""
    if whole_words and majority:
        raise ValueError("choose one word rule: whole_words or majority")
    h = hashlib.sha256()
    spans = []
    for s, e in windows(raw):
        pr, lg = window_probs(p, raw, s, e)
        h.update(np.ascontiguousarray(lg).tobytes())
        inside = inside_word(raw, s, e) if whole_words else None
        path = viterbi(np.log(np.maximum(pr, 1e-300)), inside).tolist()
        found = []                                      # [start, end, kind index]
        for t, lab in enumerate(path):
            if lab == O_LABEL:
                continue
            k = (lab - 1) // 2
            if lab % 2 == 1 or not found or found[-1][1] != t or found[-1][2] != k:
                found.append([t, t + 1, k])            # B, or an I not continuing a span
            else:
                found[-1][1] = t + 1
        if majority:
            snapped = []
            for a, b, k in found:
                ab = majority_snap(raw, s, e, a, b)
                if ab is not None:
                    snapped.append([ab[0], ab[1], k])
            snapped.sort(key=lambda x: (x[2], x[0], x[1]))
            found = []
            for a, b, k in snapped:                     # merge overlaps within one criterion
                if found and found[-1][2] == k and a < found[-1][1]:
                    found[-1][1] = max(found[-1][1], b)
                else:
                    found.append([a, b, k])
            found.sort(key=lambda x: (x[0], x[1], x[2]))
        for a, b, k in found:
            mass = pr[a:b, 1 + 2 * k] + pr[a:b, 2 + 2 * k]
            a2, b2 = snap_and_trim(raw, s + a, s + b)
            if b2 > a2:
                spans.append(dict(kind=KINDS[k], byte_start=a2, byte_end=b2, score=round(float(mass.mean()), 6)))
    return spans, h.hexdigest()


def facts_from_spans(text: str, vax_year: int | None, spans: list[dict], tau: float) -> list[dict]:
    """Arm A's facts: each tagged span scoring at least ``tau`` becomes a fact of its
    criterion, with the cue rules' attributes over the shown cut (the same rules A0 uses).
    The lexicon's non-criterion mentions (ER, observation, office) are added as A0 has
    them, so the rulebook sees what A0 sees outside the criteria."""
    t = X.shown(text)
    raw = t.encode("utf-8")
    out = []
    for sp in spans:
        if sp["score"] < tau:
            continue
        a = len(raw[: sp["byte_start"]].decode("utf-8"))
        b = a + len(raw[sp["byte_start"]: sp["byte_end"]].decode("utf-8"))
        f = {"kind": sp["kind"], "span": [sp["byte_start"], sp["byte_end"]], "score": sp["score"]}
        f.update(CU.attributes(t, a, b, sp["kind"], vax_year))
        out.append(f)
    out += [f for f in X.facts(text, vax_year) if f["kind"] not in KINDS]
    return sorted(out, key=lambda f: (f["span"][0], f["span"][1], f["kind"]))


def canon(o) -> str:
    return json.dumps(o, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
