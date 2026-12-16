"""adj106_core.py -- the ADJ106 pointer extractor: byte windows, labels, tiny transformer,
constrained decoding, training, hashing.

Everything that must be byte-for-byte identical between the machine that produced a
record and the verifier that replays it lives in THIS file; its sha256 (``code_sha256``)
is written into every record.

THE IDEA, in one paragraph
--------------------------
We never ask a model to *write* anything.  The model reads the bytes of a case narrative
and puts one label on every byte: ``O`` ("nothing here", which is also the model's
*not reported* answer), or ``B-c`` / ``I-c`` ("a span of class c begins / continues
here"), where a class c is a (predicate, value) pair from the closed vocabulary of
README section 4, e.g. ``dechallenge=positive`` or ``drug_mention=suspect``.  A decoder
then turns the label sequence into spans.  A span is two integers, ``byte_start`` and
``byte_end``; its quote is ``input[byte_start:byte_end]`` by *construction*: there is no
text-generating path to get wrong.  (The verifier gate still re-checks every span, because
the gate also serves producers that *can* misquote: the phase-3 LLM arms.)

              "Rash appeared after the drug was started."        (bytes)
               |        |         |                    |
      model:   O  O  O  B-ae I-ae ... O ... B-temporal I-temporal ...   (labels)
      decode:  spans [(start,end,class,score), ...]               (pointers)

Two properties make that a good fit for pharmacovigilance evidence:

* *Evidence bottleneck.*  A fact exists only where some bytes are labelled; deleting or
  rewriting bytes in one window cannot create a fact in another window, because each
  window is run alone (batch 1, fixed shape).  ``verify_record.py`` checks exactly this.
* *Closed vocabulary.*  The label set is the vocabulary.  The model cannot emit a
  predicate outside it, and ``not reported`` is the default (``O``), never a guess.

Partial annotation
------------------
The three training tiers label different things (PHEE: mentions and demographics but no
Naranjo items; the real tier: only item rows; the template tier: everything).  A byte
that a tier simply does not annotate is therefore *not* a negative for the classes that
tier does not cover.  The loss uses the standard partial-label trick: for a byte with
allowed label set A it minimises ``-log sum_{l in A} P(l)``.  A labelled byte allows
only its label; an unlabelled byte allows ``O`` plus the classes the tier does not cover.
"""

from __future__ import annotations

import gzip
import hashlib
import json
import os
import re
import sys
import time

# CPU only, single threaded, as deterministic as XLA CPU allows (the ADJ103 recipe).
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
DATA_DIR = os.path.join(ROOT, "training", "data")
RULEBOOK_PATH = os.path.join(ROOT, "rulebook", "naranjo.py")

# ---------------------------------------------------------------------------
# The label set: one class per (predicate, variant).  The ORDER is the priority used to
# resolve overlapping gold facts (earlier wins), and it fixes the label ids, so it is part
# of the model's definition.
# ---------------------------------------------------------------------------
ITEM_CLASSES: list[tuple[str, str]] = [
    ("temporal_sequence", "compatible"), ("temporal_sequence", "incompatible"),
    ("dechallenge", "positive"), ("dechallenge", "negative"), ("dechallenge", "not_done"),
    ("rechallenge", "positive"), ("rechallenge", "negative"), ("rechallenge", "not_done"),
    ("alternative_causes", "present"), ("alternative_causes", "absent"),
    ("placebo_given", "reaction_recurred"), ("placebo_given", "no_reaction"),
    ("drug_level_toxic", "toxic"), ("drug_level_toxic", "not_toxic"),
    ("dose_response", "yes"), ("dose_response", "no"),
    ("previous_similar_reaction", "yes"), ("previous_similar_reaction", "no"),
    ("objective_evidence", "yes"), ("objective_evidence", "no"),
    ("prior_literature_reports", "yes"), ("prior_literature_reports", "no"),
]
OTHER_CLASSES: list[tuple[str, str]] = [
    ("drug_ae_link", "present"), ("drug_ae_link", "negated"),
    ("drug_mention", "suspect"), ("drug_mention", "concomitant"), ("drug_mention", "therapeutic"),
    ("ae_mention", ""),
    ("subject_disorder", "subject"), ("subject_disorder", "indication"),
    ("dose", "amount"), ("dose", "frequency"),
    ("route", ""), ("duration", ""), ("time_to_onset", ""), ("subject_age", ""), ("subject_sex", ""),
]
CLASSES = ITEM_CLASSES + OTHER_CLASSES
NC = len(CLASSES)                      # 37
NLAB = 1 + 2 * NC                      # 75: O, then (B, I) per class
CLASS_ID = {c: i for i, c in enumerate(CLASSES)}
N_ITEM_CLASSES = len(ITEM_CLASSES)
ITEM_PREDS = sorted({p for p, _ in ITEM_CLASSES})
O_LABEL = 0


def b_label(c: int) -> int:
    return 1 + 2 * c


def i_label(c: int) -> int:
    return 2 + 2 * c


def class_of_fact(f: dict) -> int | None:
    """The label class of a closed-vocabulary fact (None: not representable)."""
    p = f.get("predicate")
    if p == "drug_mention":
        v = f.get("value")
    elif p == "drug_ae_link":
        v = f.get("polarity")
    elif p == "subject_disorder":
        v = (f.get("attrs") or {}).get("role")
    elif p == "dose":
        v = (f.get("attrs") or {}).get("aspect")
    elif p in {x for x, _ in ITEM_CLASSES}:
        v = f.get("value")
    else:
        v = ""
    return CLASS_ID.get((p, v))


def fact_from_class(c: int) -> dict:
    """Skeleton fact (predicate, polarity, value, attrs) for a class id."""
    p, v = CLASSES[c]
    f: dict = {"predicate": p, "polarity": "present", "value": None}
    if p in {x for x, _ in ITEM_CLASSES} or p == "drug_mention":
        f["value"] = v
    elif p == "drug_ae_link":
        f["polarity"] = v
    elif p == "subject_disorder":
        f["attrs"] = {"role": v}
    elif p == "dose":
        f["attrs"] = {"aspect": v}
    return f


# ---------------------------------------------------------------------------
# Windows.  Text -> disjoint byte ranges of at most W bytes, cut at newlines and sentence
# ends and packed greedily.  Windows are the unit the model sees.
# ---------------------------------------------------------------------------
W = 320
PAD = 256
VOCAB = 257
# A period after a list number ("3. Did the ...") is not a sentence end.
_SENT_END = re.compile(rb"\n|(?<!\n[0-9]\.)(?<!\n[0-9][0-9]\.)(?<=[.!?])[ \t]+(?=[A-Z0-9(\[])")


def _char_boundary_back(raw: bytes, i: int, lo: int) -> int:
    """Largest j <= i, j > lo, such that raw[j] is not a UTF-8 continuation byte."""
    while i > lo + 1 and 0x80 <= raw[i] < 0xC0:
        i -= 1
    return i


def segments(raw: bytes) -> list[tuple[int, int]]:
    """Contiguous sentence-ish segments covering ``raw`` (separators stay in the segment
    they end).  A segment longer than W is split at the last space before W (else at a
    character boundary)."""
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


# ---------------------------------------------------------------------------
# Gold labels for training and evaluation.
# ---------------------------------------------------------------------------
def resolve_facts(facts: list[dict]) -> tuple[list[dict], list[dict]]:
    """Make gold facts non-overlapping (a byte carries one label).  Facts are taken in class
    priority order, then position; a fact overlapping an already kept one is dropped.
    Returns (kept sorted by start, dropped).  Facts outside the label set are dropped."""
    cand = []
    for f in facts:
        c = class_of_fact(f)
        if c is not None:
            cand.append((c, f["byte_start"], f["byte_end"], f))
    cand.sort(key=lambda t: (t[0], t[1], t[2]))
    kept: list[tuple[int, int, int, dict]] = []
    dropped = []
    for c, s, e, f in cand:
        if any(s < ke and ks < e for _, ks, ke, _ in kept):
            dropped.append(f)
        else:
            kept.append((c, s, e, f))
    kept.sort(key=lambda t: (t[1], t[2]))
    return [dict(f, _class=c) for c, _, _, f in kept], dropped


def label_window(kept: list[dict], s: int, e: int) -> np.ndarray:
    """Per-byte labels for window [s, e): label ids, -1 = ignore (a fact straddles the cut),
    -2 = padding."""
    y = np.full(W, -2, np.int16)
    y[: e - s] = O_LABEL
    for f in kept:
        fs, fe = f["byte_start"], f["byte_end"]
        if fe <= s or fs >= e:
            continue
        if fs >= s and fe <= e:
            y[fs - s] = b_label(f["_class"])
            y[fs - s + 1: fe - s] = i_label(f["_class"])
        else:
            y[max(fs, s) - s: min(fe, e) - s] = -1
    return y


#: labels a tier does NOT annotate (an unlabelled byte may legitimately carry them)
def free_labels(tier: str) -> np.ndarray:
    m = np.zeros(NLAB, bool)
    for c in range(NC):
        is_item = c < N_ITEM_CLASSES
        if (tier == "phee" and is_item) or (tier == "real_naranjo" and not is_item):
            m[b_label(c)] = m[i_label(c)] = True
    return m


FREE = np.stack([free_labels(t) for t in ("template", "phee", "real_naranjo")])
TIER_ID = {"template": 0, "phee": 1, "real_naranjo": 2}


def load_tier(name: str) -> list[dict]:
    with gzip.open(os.path.join(DATA_DIR, f"{name}.jsonl.gz"), "rt", encoding="utf-8") as fh:
        return [json.loads(line) for line in fh]


def load_split(tier: str, split: str) -> list[dict]:
    """Records of one tier and split (PHEE has one file per split; the others one file)."""
    if tier == "phee":
        return load_tier(f"phee_{split}")
    return [r for r in load_tier(tier) if r["split"] == split]


def build_windows(records: list[dict]) -> dict:
    """Training windows for a list of records of ONE tier."""
    xs, ys, has_fact = [], [], []
    dropped = 0
    lost = 0
    for r in records:
        raw = r["text"].encode("utf-8")
        kept, drop = resolve_facts(r["facts"])
        dropped += len(drop)
        wins = windows(raw)
        for s, e in wins:
            y = label_window(kept, s, e)
            xs.append(encode_window(raw, s, e))
            ys.append(y)
            has_fact.append(bool((y > 0).any()))
        lost += sum(1 for f in kept if not any(ws <= f["byte_start"] and f["byte_end"] <= we for ws, we in wins))
    return dict(x=np.stack(xs), y=np.stack(ys), has_fact=np.array(has_fact), dropped=dropped, lost=lost)


# ---------------------------------------------------------------------------
# The model: byte embedding + positions + depthwise conv + 3 bidirectional transformer layers.
# ---------------------------------------------------------------------------
D, NL, NH, FF, KCONV = 128, 3, 4, 512, 5
DH = D // NH


def init(key):
    ks = iter(jax.random.split(key, 64))

    def n(shape, s=0.02):
        return jax.random.normal(next(ks), shape) * s

    one, zero = jnp.ones(D), jnp.zeros(D)
    p = dict(tok=n((VOCAB, D)), pos=n((W, D)), conv=n((KCONV, D), 0.1), lnf=(one, zero),
             out=n((D, NLAB)), bout=jnp.zeros(NLAB), layers=[])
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
    """x: (B, T) int32 byte ids (PAD=256) -> logits (B, T, NLAB).  Bidirectional: every
    byte sees the whole window (padding is masked out of attention)."""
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
    return h @ p["out"] + p["bout"]


ENTITY_WEIGHT = 3.0


def loss_fn(p, b):
    """Partial-label cross entropy (see module docstring)."""
    logits = forward(p, b["x"])
    y = b["y"]
    free = jnp.asarray(FREE)[b["tier"]]                       # (B, NLAB)
    oh = jax.nn.one_hot(jnp.clip(y, 0, NLAB - 1), NLAB, dtype=bool)
    is_o = (y == O_LABEL)[..., None]
    allow = oh | (is_o & free[:, None, :]) | (y == -1)[..., None]
    lse_all = jax.scipy.special.logsumexp(logits, -1)
    lse_ok = jax.scipy.special.logsumexp(jnp.where(allow, logits, -1e9), -1)
    ce = lse_all - lse_ok
    wgt = jnp.where(y > 0, ENTITY_WEIGHT, 1.0) * (y != -2)
    return (ce * wgt).sum() / wgt.sum()


# ---------------------------------------------------------------------------
# Weights, hashing.
# ---------------------------------------------------------------------------
def flat_params(p):
    leaves = jax.tree_util.tree_flatten_with_path(p)[0]
    return {jax.tree_util.keystr(k): np.asarray(v, np.float32) for k, v in leaves}


def weights_sha256(p):
    h = hashlib.sha256()
    for k, v in sorted(flat_params(p).items()):
        h.update(k.encode() + str(v.shape).encode())
        h.update(np.ascontiguousarray(v).tobytes())
    return h.hexdigest()


def save_weights(p, path):
    np.savez(path, **flat_params(p))


def load_weights(path):
    tmpl = init(jax.random.PRNGKey(0))
    z = np.load(path)
    leaves, treedef = jax.tree_util.tree_flatten_with_path(tmpl)
    return jax.tree_util.tree_unflatten(treedef, [jnp.asarray(z[jax.tree_util.keystr(k)]) for k, _ in leaves])


def param_count(p):
    return int(sum(v.size for v in flat_params(p).values()))


def sha_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def file_sha256(path: str) -> str:
    with open(path, "rb") as fh:
        return sha_bytes(fh.read())


def code_sha256() -> str:
    return file_sha256(os.path.join(HERE, "adj106_core.py"))


def canon(o) -> str:
    return json.dumps(o, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def numerics() -> dict:
    return dict(dtype="float32", backend=jax.default_backend(), xla_flags=os.environ.get("XLA_FLAGS", ""),
                jax=jax.__version__, optax=optax.__version__, numpy=np.__version__, devices=str(jax.devices()))


# ---------------------------------------------------------------------------
# Training.
# ---------------------------------------------------------------------------
HP = dict(lr=2e-3, wd=0.01, warmup=150, final_frac=0.05, clip=1.0, bs=32,
          mix=dict(template=13, phee=11, real_naranjo=8), real_pos_frac=0.5)


def load_train_windows() -> dict:
    out = {}
    for tier in ("template", "phee", "real_naranjo"):
        w = build_windows(load_split(tier, "train"))
        w["tier"] = TIER_ID[tier]
        out[tier] = w
    return out


def sample_batch(rng, tw: dict, hp: dict = HP):
    xs, ys, ts = [], [], []
    for tier, n in hp["mix"].items():
        w = tw[tier]
        if tier == "real_naranjo":
            npos = int(round(n * hp["real_pos_frac"]))
            pos = np.flatnonzero(w["has_fact"])
            idx = np.concatenate([rng.choice(pos, npos), rng.integers(0, len(w["x"]), n - npos)])
        else:
            idx = rng.integers(0, len(w["x"]), n)
        xs.append(w["x"][idx])
        ys.append(w["y"][idx])
        ts.append(np.full(n, w["tier"], np.int32))
    return dict(x=np.concatenate(xs), y=np.concatenate(ys).astype(np.int32), tier=np.concatenate(ts))


def train(seed: int, steps: int, ckpt_steps: list[int], outprefix: str, log=None, tw=None):
    """Train; write ``{outprefix}.step{N}.npz`` for N in ckpt_steps (and the last step) and a
    meta json.  Returns (params, meta).  Everything but wall time is a function of
    (seed, steps, code, data)."""
    log = log or sys.stderr
    tw = tw or load_train_windows()
    p = init(jax.random.PRNGKey(seed))
    sched = optax.warmup_cosine_decay_schedule(0.0, HP["lr"], min(HP["warmup"], steps // 5), steps,
                                               HP["lr"] * HP["final_frac"])
    opt = optax.chain(optax.clip_by_global_norm(HP["clip"]), optax.adamw(sched, weight_decay=HP["wd"]))
    st = opt.init(p)

    @jax.jit
    def step(p, st, b):
        loss, g = jax.value_and_grad(loss_fn)(p, b)
        u, st = opt.update(g, st, p)
        return optax.apply_updates(p, u), st, loss

    code_at_start = code_sha256()      # hashed BEFORE the first step (lesson: do not edit hashed code mid-run)
    rng = np.random.default_rng(1000 + seed)
    man = hashlib.sha256()
    ck_hashes = {}
    t0 = time.time()
    for i in range(steps):
        b = sample_batch(rng, tw)
        man.update(b["x"].tobytes() + b["y"].tobytes())
        p, st, loss = step(p, st, {k: jnp.asarray(v) for k, v in b.items()})
        n = i + 1
        if n % 100 == 0 or n == steps:
            print(f"[s{seed}] step {n} loss {float(loss):.4f} ({time.time() - t0:.0f}s)", file=log, flush=True)
        if n in ckpt_steps or n == steps:
            save_weights(p, f"{outprefix}.step{n}.npz")
            ck_hashes[n] = weights_sha256(p)
    manifest = json.load(open(os.path.join(DATA_DIR, "manifest.json")))
    meta = dict(init_seed=seed, data_seed=1000 + seed, steps=steps, hparams=HP, optimizer="adamw+clip",
                schedule="warmup_cosine_decay",
                training_data_files_sha256=manifest["files_sha256"],
                training_data_manifest_sha256=man.hexdigest(),
                manifest_def="sha256 over x bytes then y bytes of every batch, in step order",
                final_loss=float(loss), checkpoint_weights_sha256=ck_hashes, weights_sha256=weights_sha256(p),
                code_sha256=code_at_start, code_sha256_at_end=code_sha256(), numerics=numerics(), param_count=param_count(p),
                train_seconds=time.time() - t0,
                train_windows={t: int(len(w["x"])) for t, w in tw.items()},
                gold_overlap_dropped={t: int(w["dropped"]) for t, w in tw.items()},
                facts_lost_to_window_cut={t: int(w["lost"]) for t, w in tw.items()},
                arch=dict(D=D, NL=NL, NH=NH, FF=FF, KCONV=KCONV, W=W, NLAB=NLAB, NC=NC))
    return p, meta


# ---------------------------------------------------------------------------
# Inference and decoding.
# ---------------------------------------------------------------------------
_fwd = jax.jit(forward)


def window_logits(p, raw: bytes, s: int, e: int) -> np.ndarray:
    """Logits (e-s, NLAB) float32 of one window, run alone (batch 1, fixed shape)."""
    x = jnp.asarray(encode_window(raw, s, e)[None])
    return np.asarray(_fwd(p, x))[0, : e - s]


def viterbi(lp: np.ndarray) -> np.ndarray:
    """Best label path under the BIO constraint (``I-c`` only after ``B-c`` / ``I-c``).
    lp: (n, NLAB) float64 log-probabilities.  Deterministic (ties: lower id)."""
    n = lp.shape[0]
    NEG = -1e30
    Bi = np.arange(NC) * 2 + 1
    Ii = Bi + 1
    s = lp[0].copy()
    s[Ii] = NEG
    bp = np.zeros((n, NLAB), np.int16)
    for t in range(1, n):
        am = int(np.argmax(s))
        m = s[am]
        new = np.empty(NLAB)
        new[0] = m + lp[t, 0]
        new[Bi] = m + lp[t, Bi]
        bp[t, 0] = am
        bp[t, Bi] = am
        from_b = s[Bi] >= s[Ii]
        new[Ii] = np.where(from_b, s[Bi], s[Ii]) + lp[t, Ii]
        bp[t, Ii] = np.where(from_b, Bi, Ii)
        s = new
    path = np.zeros(n, np.int16)
    path[-1] = int(np.argmax(s))
    for t in range(n - 1, 0, -1):
        path[t - 1] = bp[t, path[t]]
    return path


def decode_window(logits: np.ndarray, offset: int) -> list[dict]:
    """Spans of one window: dicts with class, byte_start/end (absolute), score."""
    z = logits.astype(np.float64)
    z = z - z.max(-1, keepdims=True)
    pr = np.exp(z)
    pr /= pr.sum(-1, keepdims=True)
    path = viterbi(np.log(np.maximum(pr, 1e-300)))
    cls_mass = pr[:, 1::2] + pr[:, 2::2]                      # (n, NC)
    spans, cur = [], None
    for t, lab in enumerate(path.tolist()):
        if lab == O_LABEL:
            if cur:
                spans.append(cur)
                cur = None
            continue
        c = (lab - 1) // 2
        if lab % 2 == 1 or cur is None or cur[0] != c:        # B, (I after O cannot occur)
            if cur:
                spans.append(cur)
            cur = [c, t, t + 1]
        else:
            cur[2] = t + 1
    if cur:
        spans.append(cur)
    out = []
    for c, a, b in spans:
        out.append(dict(cls=int(c), byte_start=offset + a, byte_end=offset + b,
                        score=float(cls_mass[a:b, c].mean())))
    return out


def snap_and_trim(raw: bytes, s: int, e: int) -> tuple[int, int]:
    """Trim ASCII whitespace; then widen outward to UTF-8 character boundaries."""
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


def tag_document(p, raw: bytes) -> tuple[list[dict], str]:
    """All decoded spans of a document (any score) and the sha256 of the concatenated float32
    logits of every window (the replay witness)."""
    h = hashlib.sha256()
    spans: list[dict] = []
    for s, e in windows(raw):
        lg = window_logits(p, raw, s, e)
        h.update(np.ascontiguousarray(lg).tobytes())
        for sp in decode_window(lg, s):
            a, b = snap_and_trim(raw, sp["byte_start"], sp["byte_end"])
            if b > a:
                sp.update(byte_start=a, byte_end=b)
                spans.append(sp)
    return spans, h.hexdigest()
