"""adj107_core.py -- arm A: the provenance-aware onset extractor (README section 12).

THE IDEA
--------
The model never writes anything and never computes a number. It reads the bytes of a VAERS
narrative and puts one label on every byte:

    O         not part of an onset statement (also the model's "not reported")
    B-onset   an onset statement begins here
    I-onset   an onset statement continues here

    "... 2 days after the shot she developed a rash ..."
         B I I I I I I I I I I I O O O O ...                    (labels)
         [byte_start, byte_end)  -> quote = input[byte_start:byte_end]   (by construction)

A deterministic *resolver* then turns the cited spans into an answer:

    span bytes --grammar (builder/onset.py, G2)--> [lo, hi] days    one parseable span
    several parseable spans                     --> their intersection, if non-empty
    no span, unparseable spans, or a conflict   --> abstain

So the number in every answer comes from the same frozen grammar the labels were made with,
and the model's only job is the part the hand-written context filter did: *which* time
phrase is the vaccination-to-onset statement. That is the comparison with arm A0
(README 6.4.5): a learned filter against a hand-written one.

The encoder is ADJ106's extractor-v2 encoder unchanged in shape (byte embedding, learned
positions, a width-5 depthwise convolution, 3 bidirectional transformer layers, D = 128,
4 heads, FF = 512, windows of W = 320 bytes), with one 3-label head instead of two. About
0.67 M parameters. CPU only, single-threaded XLA, float32: the ADJ103/ADJ106 recipe for
replayable numerics.

Windows: a narrative is cut into sentence-ish segments, packed greedily into windows of at
most W bytes, and every window is run alone (batch 1, fixed shape). A span can only come
from bytes inside its own window, so editing one window cannot create evidence in another.
"""

from __future__ import annotations

import hashlib
import json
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
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "builder"))

import onset as G  # noqa: E402  (the frozen grammar; README 4.6)
import paths  # noqa: E402

# ---------------------------------------------------------------------------------------
# Bytes and windows.
# ---------------------------------------------------------------------------------------
W = 320
PAD = 256
VOCAB = 257
O_LABEL, B_LABEL, I_LABEL = 0, 1, 2
NLAB = 3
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


def label_window(span: tuple[int, int] | None, s: int, e: int) -> np.ndarray:
    """Per-byte labels of window [s, e): O, B, I; -1 = ignore (the span straddles the cut);
    -2 = padding."""
    y = np.full(W, -2, np.int16)
    y[: e - s] = O_LABEL
    if span is not None:
        fs, fe = span
        if fs < e and fe > s:
            if fs >= s and fe <= e:
                y[fs - s] = B_LABEL
                y[fs - s + 1: fe - s] = I_LABEL
            else:
                y[max(fs, s) - s: min(fe, e) - s] = -1
    return y


# ---------------------------------------------------------------------------------------
# Training rows (README 12.1). Only the train split is ever passed in.
#
#   pool    rows                                                    target
#   pos     an onset_interval label                                 B/I on the span, O elsewhere
#   neg     valid NUMDAYS, phrases present, none agrees with it     all O
#   bg      valid NUMDAYS, no phrase at all                         all O
#
# Rows whose status is unknown (several phrases agree, the filter rejected the agreeing
# phrase, no valid NUMDAYS) are not used: an O there could be a wrong negative.
# ---------------------------------------------------------------------------------------

def pool_of(r: dict) -> str | None:
    if r["label"] is not None:
        return "pos"
    if r["numdays"] is None:
        return None
    return {"none_agree": "neg", "no_phrase": "bg"}.get(r["reason"])


def neg_mask_spans(text: str) -> list[tuple[int, int]]:
    """v2 (README 14.1): byte spans of the phrases in a neg row that pass the context filter.

    A neg row has phrases and none agrees with NUMDAYS. But 13.2a found that most phrases
    the filter accepts are true onset statements that the coded dates contradict, so
    labelling their bytes O teaches the tagger to suppress real onset statements. v2
    ignores those bytes in the loss (-1) and keeps every other byte, including phrases the
    filter rejected (durations, visits, other people), as O."""
    ps = G.phrases(text) or []
    out = []
    for ph in ps:
        if ph.context:
            b0 = len(text[: ph.start].encode("utf-8"))
            out.append((b0, b0 + len(text[ph.start: ph.end].encode("utf-8"))))
    return out


def build_windows(records: list[dict], neg_mask: bool = False) -> dict:
    """Windows per pool: x (n, W) int32, y (n, W) int16, and for pos/neg whether the window
    holds the label / a grammar phrase (the batch mix samples those windows).  With
    ``neg_mask`` (v2), context-passing phrases in neg rows are ignored in the loss."""
    acc = {k: dict(x=[], y=[], focus=[]) for k in ("pos", "neg", "bg")}
    lost = 0
    masked = 0
    for r in records:
        if r["split"] != "train":
            raise ValueError("build_windows is for the train split only")
        pool = pool_of(r)
        if pool is None:
            continue
        raw = r["text"].encode("utf-8")
        span = None if r["label"] is None else (r["label"]["byte_start"], r["label"]["byte_end"])
        wins = windows(raw)
        mask = neg_mask_spans(r["text"]) if (neg_mask and pool == "neg") else []
        masked += len(mask)
        if span is not None and not any(s <= span[0] and span[1] <= e for s, e in wins):
            lost += 1
        for s, e in wins:
            y = label_window(span, s, e)
            for m0, m1 in mask:
                if m0 < e and m1 > s:
                    y[max(m0, s) - s: min(m1, e) - s] = -1
            if pool == "pos":
                focus = bool((y == B_LABEL).any())
            elif pool == "neg":
                focus = G.PHRASE.search(raw[s:e].decode("utf-8", "ignore")) is not None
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
    out["lost"] = lost
    out["neg_masked_phrases"] = masked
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
    """sha256 of this file and the grammar it depends on (README 12.6)."""
    h = hashlib.sha256()
    for path in (os.path.join(HERE, "adj107_core.py"), G.__file__):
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
          mix=dict(pos=16, neg=10, any=6), ckpt=(1000, 2000, 3000))


def sample_batch(rng: np.random.Generator, tw: dict, hp: dict = HP) -> dict:
    """16 windows holding a label, 10 'neg' windows holding a grammar phrase, 6 windows drawn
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


def train(tw: dict, seed: int, outprefix: str, hp: dict = HP, log=None) -> dict:
    """Train; write {outprefix}.step{N}.npz at each checkpoint; return the meta record.
    Everything except wall time is a function of (seed, hp, code, data)."""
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
    t0 = time.time()
    loss = float("nan")
    for i in range(steps):
        b = sample_batch(rng, tw, hp)
        man.update(b["x"].tobytes() + b["y"].tobytes())
        p, st, loss = step(p, st, {k: jnp.asarray(v) for k, v in b.items()})
        n = i + 1
        if n % 100 == 0:
            print(f"[s{seed}] step {n} loss {float(loss):.4f} ({time.time() - t0:.0f}s)", file=log, flush=True)
        if n in hp["ckpt"]:
            save_weights(p, f"{outprefix}.step{n}.npz")
            ck[n] = dict(weights_sha256=weights_sha256(p), batches_sha256=man.copy().hexdigest())
    return dict(seed=seed, data_seed=1000 + seed, hparams={k: (list(v) if isinstance(v, tuple) else v) for k, v in hp.items()},
                checkpoints={str(k): v for k, v in ck.items()}, final_loss=float(loss),
                code_sha256=code_at_start, code_sha256_at_end=code_sha256(), numerics=numerics(),
                param_count=param_count(p), train_seconds=round(time.time() - t0, 1),
                windows={k: int(len(tw[k]["x"])) for k in ("pos", "neg", "bg")},
                focus_windows={k: int(tw[k]["focus"].sum()) for k in ("pos", "neg", "bg")},
                labels_lost_to_window_cut=int(tw["lost"]),
                neg_masked_phrases=int(tw.get("neg_masked_phrases", 0)),
                arch=dict(D=D, NL=NL, NH=NH, FF=FF, KCONV=KCONV, W=W, NLAB=NLAB))


# ---------------------------------------------------------------------------------------
# Inference, decoding and the resolver (README 12.2).
# ---------------------------------------------------------------------------------------
_fwd = jax.jit(forward)


def window_probs(p, raw: bytes, s: int, e: int) -> tuple[np.ndarray, np.ndarray]:
    """(probabilities (e-s, 3) float64, float32 logits) of one window, run alone."""
    lg = np.asarray(_fwd(p, jnp.asarray(encode_window(raw, s, e)[None])))[0, : e - s]
    z = lg.astype(np.float64)
    z = z - z.max(-1, keepdims=True)
    pr = np.exp(z)
    return pr / pr.sum(-1, keepdims=True), lg


def viterbi(lp: np.ndarray) -> np.ndarray:
    """Best O/B/I path with I only after B or I. lp: (n, 3) log-probabilities. Ties: lower id."""
    n = lp.shape[0]
    NEG = -1e30
    s = lp[0].copy()
    s[I_LABEL] = NEG
    bp = np.zeros((n, 3), np.int8)
    for t in range(1, n):
        am = int(np.argmax(s))
        new = np.empty(3)
        new[O_LABEL] = s[am] + lp[t, O_LABEL]
        new[B_LABEL] = s[am] + lp[t, B_LABEL]
        bp[t, O_LABEL] = bp[t, B_LABEL] = am
        prev = B_LABEL if s[B_LABEL] >= s[I_LABEL] else I_LABEL
        new[I_LABEL] = s[prev] + lp[t, I_LABEL]
        bp[t, I_LABEL] = prev
        s = new
    path = np.zeros(n, np.int8)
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


def tag(p, raw: bytes) -> tuple[list[dict], str]:
    """All decoded spans (any score) with byte offsets and score = mean P(B or I) over the
    span, and the sha256 of every window's float32 logits in order (the replay witness)."""
    h = hashlib.sha256()
    spans = []
    for s, e in windows(raw):
        pr, lg = window_probs(p, raw, s, e)
        h.update(np.ascontiguousarray(lg).tobytes())
        path = viterbi(np.log(np.maximum(pr, 1e-300)))
        mass = pr[:, B_LABEL] + pr[:, I_LABEL]
        cur = None
        found = []
        for t, lab in enumerate(path.tolist()):
            if lab == B_LABEL or (lab == I_LABEL and cur is None):
                if cur:
                    found.append(cur)
                cur = [t, t + 1]
            elif lab == I_LABEL:
                cur[1] = t + 1
            elif cur:
                found.append(cur)
                cur = None
        if cur:
            found.append(cur)
        for a, b in found:
            score = float(mass[a:b].mean())
            a2, b2 = snap_and_trim(raw, s + a, s + b)
            if b2 > a2:
                spans.append(dict(byte_start=a2, byte_end=b2, score=round(score, 6)))
    return spans, h.hexdigest()


def parse_span(raw: bytes, s: int, e: int) -> tuple[int, int] | None:
    """The interval the grammar reads in raw[s:e], or None unless exactly one phrase matches."""
    ms = list(G.PHRASE.finditer(raw[s:e].decode("utf-8", "replace")))
    return G.stated(ms[0]) if len(ms) == 1 else None


def resolve(raw: bytes, spans: list[dict], tau: float) -> dict:
    """README 12.2: spans -> answer [lo, hi] with citations, or a typed abstention."""
    kept = [sp for sp in spans if sp["score"] >= tau]
    if not kept:
        return dict(answer=None, why="no_span", cites=[])
    parsed = []
    for sp in kept:
        iv = parse_span(raw, sp["byte_start"], sp["byte_end"])
        if iv is not None:
            parsed.append((sp, iv))
    if not parsed:
        return dict(answer=None, why="unparseable", cites=[])
    lo = max(iv[0] for _, iv in parsed)
    hi = min(iv[1] for _, iv in parsed)
    cites = [dict(byte_start=sp["byte_start"], byte_end=sp["byte_end"],
                  quote=raw[sp["byte_start"]:sp["byte_end"]].decode("utf-8", "replace"), score=sp["score"])
             for sp, _ in parsed]
    if lo > hi:
        return dict(answer=None, why="conflict", cites=cites)
    return dict(answer=[lo, hi], why="answered", cites=cites)


def canon(o) -> str:
    return json.dumps(o, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
