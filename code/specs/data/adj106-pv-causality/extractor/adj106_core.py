"""adj106_core.py -- the ADJ106 pointer extractor (v2, two label layers): byte windows,
labels, tiny transformer, constrained decoding, training, hashing.

Everything that must be byte-for-byte identical between the machine that produced a
record and the verifier that replays it lives in THIS file; its sha256 (``code_sha256``)
is written into every record.

THE IDEA, in one paragraph
--------------------------
We never ask a model to *write* anything.  The model reads the bytes of a case narrative
and puts one label on every byte *in each of two layers* (below): ``O`` ("nothing here",
which is also the model's *not reported* answer), or ``B-c`` / ``I-c`` ("a span of class c
begins / continues here"), where a class c is a (predicate, value) pair from the closed vocabulary of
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

Two label layers (v2, README section 10)
---------------------------------------
v1 gave each byte ONE label.  Real and mined case text nests things: the item sentence
"the rash resolved after amoxicillin was stopped" (``dechallenge=positive``) contains a
drug mention ("amoxicillin") and an event mention ("rash").  With one label per byte one of
them must lose; v1 kept the item and dropped 7,351 training mentions.  v2 keeps one shared
encoder and puts TWO linear heads on it:

    bytes   t h e   r a s h   r e s o l v e d   a f t e r   a m o x i c i l l i n ...
    layer A B-dech I-dech ......................................................... (items)
    layer B O O O O B-ae I-ae O O ...           O O O O O O B-drug I-drug ...       (the rest)

Layer A ("item") has the 22 Naranjo item classes, layer B ("other") the 15 others.  Each
layer is decoded on its own, so spans never overlap *inside* a layer but may overlap
*across* layers -- which is exactly the nesting the data has (on the final template tier,
every one of v1's dropped facts was a cross-layer overlap).

Partial annotation
------------------
The three training tiers label different things (PHEE: mentions and demographics but no
Naranjo items; the real tier: only item rows; the template tier: everything).  A byte
that a tier simply does not annotate is therefore *not* a negative for the classes that
tier does not cover.  v1 used the partial-label trick (minimise ``-log sum_{l in A} P(l)``
over the allowed set A).  With the layers split along exactly the line the tiers split
along, that collapses to something simpler: a tier annotates a layer completely or not at
all.  For a layer it does not annotate, every label is allowed, ``sum P(l) = 1`` and the
loss is exactly 0, so the layer is simply left out of that window's loss:

    tier           layer A (items)   layer B (other)
    template       annotated         annotated
    phee           --                annotated
    real_naranjo   annotated         --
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
NC = len(CLASSES)                      # 37 global class ids: 0..21 items, 22..36 the rest
CLASS_ID = {c: i for i, c in enumerate(CLASSES)}
N_ITEM_CLASSES = len(ITEM_CLASSES)
ITEM_PREDS = sorted({p for p, _ in ITEM_CLASSES})
O_LABEL = 0

# The two label layers.  Layer L owns the global classes [LAYER_OFFSET[L], LAYER_OFFSET[L] + LAYER_NC[L]);
# inside a layer the labels are O = 0, then (B, I) per class of the layer, in class order:
#
#     layer A (item):  45 labels = O + 2 x 22        layer B (other): 31 labels = O + 2 x 15
LAYERS = ("item", "other")
NLAYER = len(LAYERS)
LAYER_OFFSET = (0, N_ITEM_CLASSES)
LAYER_NC = (N_ITEM_CLASSES, NC - N_ITEM_CLASSES)
LAYER_NLAB = tuple(1 + 2 * n for n in LAYER_NC)


def layer_of(c: int) -> int:
    """The layer of global class ``c``: 0 (items) or 1 (everything else)."""
    return 0 if c < N_ITEM_CLASSES else 1


def b_label(c: int) -> int:
    """The ``B-c`` label id of global class ``c`` inside its own layer."""
    return 1 + 2 * (c - LAYER_OFFSET[layer_of(c)])


def i_label(c: int) -> int:
    return b_label(c) + 1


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
    """Make gold facts non-overlapping WITHIN each layer (a byte carries one label per layer).
    Facts are taken in class priority order, then position; a fact overlapping an already kept
    fact of the SAME layer is dropped (an item span holding a drug mention keeps both).
    Returns (kept sorted by start, end, class; dropped).  Facts outside the label set are dropped."""
    cand = []
    for f in facts:
        c = class_of_fact(f)
        if c is not None:
            cand.append((c, f["byte_start"], f["byte_end"], f))
    cand.sort(key=lambda t: (t[0], t[1], t[2]))
    kept: list[tuple[int, int, int, dict]] = []
    dropped = []
    for c, s, e, f in cand:
        if any(layer_of(kc) == layer_of(c) and s < ke and ks < e for kc, ks, ke, _ in kept):
            dropped.append(f)
        else:
            kept.append((c, s, e, f))
    kept.sort(key=lambda t: (t[1], t[2], t[0]))
    return [dict(f, _class=c) for c, _, _, f in kept], dropped


def label_window(kept: list[dict], s: int, e: int) -> np.ndarray:
    """Per-byte labels for window [s, e), one row per layer: shape (NLAYER, W).  Label ids are
    the layer's own; -1 = ignore (a fact straddles the cut), -2 = padding."""
    y = np.full((NLAYER, W), -2, np.int16)
    y[:, : e - s] = O_LABEL
    for f in kept:
        fs, fe = f["byte_start"], f["byte_end"]
        if fe <= s or fs >= e:
            continue
        L = layer_of(f["_class"])
        if fs >= s and fe <= e:
            y[L, fs - s] = b_label(f["_class"])
            y[L, fs - s + 1: fe - s] = i_label(f["_class"])
        else:
            y[L, max(fs, s) - s: min(fe, e) - s] = -1
    return y


TIER_ID = {"template": 0, "phee": 1, "real_naranjo": 2}
#: which layers (item, other) each tier annotates; a layer a tier does not annotate adds no loss
ANNOTATES = {"template": (True, True), "phee": (False, True), "real_naranjo": (True, False)}
ANN = np.array([ANNOTATES[t] for t in sorted(TIER_ID, key=TIER_ID.get)], np.float32)   # (3 tiers, NLAYER)


def manifest() -> dict:
    with open(os.path.join(DATA_DIR, "manifest.json"), "rb") as fh:
        return json.loads(fh.read().decode("utf-8"))


#: sha256 of every data file this process has read, computed from the bytes read (training meta)
READ_SHA256: dict[str, str] = {}


def load_tier(name: str) -> list[dict]:
    """Records of one data file.  The file is read once; its sha256 is computed from exactly those
    bytes and must equal the pin in ``data/manifest.json`` (else ValueError: a model is never trained
    or scored on data the manifest does not pin)."""
    fn = f"{name}.jsonl.gz"
    with open(os.path.join(DATA_DIR, fn), "rb") as fh:
        data = fh.read()
    sha = sha_bytes(data)
    pin = manifest()["files_sha256"].get(fn)
    if sha != pin:
        raise ValueError(f"{fn}: sha256 {sha} is not the one data/manifest.json pins ({pin})")
    READ_SHA256[fn] = sha
    lines = gzip.decompress(data).decode("utf-8").split("\n")
    return [json.loads(line) for line in lines if line]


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
# The model: byte embedding + positions + depthwise conv + 3 bidirectional transformer layers,
# then one linear head per label layer.
# ---------------------------------------------------------------------------
D, NL, NH, FF, KCONV = 128, 3, 4, 512, 5
DH = D // NH


def init(key):
    ks = iter(jax.random.split(key, 64))

    def n(shape, s=0.02):
        return jax.random.normal(next(ks), shape) * s

    one, zero = jnp.ones(D), jnp.zeros(D)
    p = dict(tok=n((VOCAB, D)), pos=n((W, D)), conv=n((KCONV, D), 0.1), lnf=(one, zero), layers=[],
             heads=[dict(w=n((D, LAYER_NLAB[L])), b=jnp.zeros(LAYER_NLAB[L])) for L in range(NLAYER)])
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
    """x: (B, T) int32 byte ids (PAD=256) -> a tuple of logits, one per layer:
    (B, T, 45) for the items and (B, T, 31) for the rest.  Bidirectional: every byte sees the
    whole window (padding is masked out of attention).  Both heads read the same hidden state."""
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
    return tuple(h @ hd["w"] + hd["b"] for hd in p["heads"])


ENTITY_WEIGHT = 3.0


def loss_fn(p, b):
    """Per-layer cross entropy, summed over the layers (module docstring, "Partial annotation").

    b["y"]: (B, NLAYER, W) label ids; b["tier"]: (B,).  For each layer: entity bytes weigh
    ENTITY_WEIGHT, ``O`` bytes 1, padding (-2) and bytes of a fact that straddles the window cut
    (-1) 0, and windows of a tier that does not annotate the layer 0.  Each layer's loss is the
    weighted mean over its counted bytes."""
    logits = forward(p, b["x"])
    ann = jnp.asarray(ANN)[b["tier"]]                          # (B, NLAYER)
    total = 0.0
    for L in range(NLAYER):
        lg, y = logits[L], b["y"][:, L]
        picked = jnp.take_along_axis(lg, jnp.clip(y, 0, LAYER_NLAB[L] - 1)[..., None], -1)[..., 0]
        ce = jax.scipy.special.logsumexp(lg, -1) - picked
        wgt = jnp.where(y > 0, ENTITY_WEIGHT, 1.0) * (y >= 0) * ann[:, L][:, None]
        total = total + (ce * wgt).sum() / jnp.maximum(wgt.sum(), 1.0)
    return total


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


def train(seed: int, steps: int, ckpt_steps: list[int], outprefix: str, log=None, tw=None, stop_at: int | None = None):
    """Train; write ``{outprefix}.step{N}.npz`` for N in ckpt_steps (and the last step run) and
    a meta json.  Returns (params, meta).  Everything but wall time is a function of
    (seed, steps, code, data).  ``stop_at`` runs the SAME schedule (it depends on ``steps``) but
    stops after that many steps: the replay check of a long run (README 10.5)."""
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
    last = steps if stop_at is None else min(stop_at, steps)
    ck_batches = {}
    for i in range(last):
        b = sample_batch(rng, tw)
        man.update(b["x"].tobytes() + b["y"].tobytes())
        p, st, loss = step(p, st, {k: jnp.asarray(v) for k, v in b.items()})
        n = i + 1
        if n % 100 == 0 or n == last:
            print(f"[s{seed}] step {n} loss {float(loss):.4f} ({time.time() - t0:.0f}s)", file=log, flush=True)
        if n in ckpt_steps or n == last:
            save_weights(p, f"{outprefix}.step{n}.npz")
            ck_hashes[n] = weights_sha256(p)
            ck_batches[n] = man.copy().hexdigest()
    with open(os.path.join(DATA_DIR, "manifest.json"), "rb") as fh:
        man_bytes = fh.read()
    pins = json.loads(man_bytes.decode("utf-8"))["files_sha256"]
    meta = dict(init_seed=seed, data_seed=1000 + seed, steps=steps, steps_run=last, hparams=HP, optimizer="adamw+clip",
                schedule="warmup_cosine_decay",
                # computed from the bytes this process read (load_tier refuses a file that is not the pinned one)
                training_data_files_sha256={k: READ_SHA256[k] for k in sorted(READ_SHA256)},
                data_manifest_files_sha256=pins,
                data_manifest_json_sha256=sha_bytes(man_bytes),
                training_data_manifest_sha256=man.hexdigest(),
                checkpoint_batches_sha256=ck_batches,
                manifest_def="sha256 over x bytes then y bytes of every batch, in step order",
                final_loss=float(loss), checkpoint_weights_sha256=ck_hashes, weights_sha256=weights_sha256(p),
                code_sha256=code_at_start, code_sha256_at_end=code_sha256(), numerics=numerics(), param_count=param_count(p),
                train_seconds=time.time() - t0,
                train_windows={t: int(len(w["x"])) for t, w in tw.items()},
                gold_overlap_dropped={t: int(w["dropped"]) for t, w in tw.items()},
                facts_lost_to_window_cut={t: int(w["lost"]) for t, w in tw.items()},
                arch=dict(version=2, D=D, NL=NL, NH=NH, FF=FF, KCONV=KCONV, W=W, NC=NC, layers=list(LAYERS),
                          NLAB_per_layer=list(LAYER_NLAB)))
    return p, meta


# ---------------------------------------------------------------------------
# Inference and decoding.
# ---------------------------------------------------------------------------
_fwd = jax.jit(forward)


def window_logits(p, raw: bytes, s: int, e: int) -> tuple[np.ndarray, ...]:
    """Logits of one window, run alone (batch 1, fixed shape): one float32 array per layer,
    shapes (e-s, 45) and (e-s, 31)."""
    x = jnp.asarray(encode_window(raw, s, e)[None])
    return tuple(np.asarray(lg)[0, : e - s] for lg in _fwd(p, x))


def viterbi(lp: np.ndarray) -> np.ndarray:
    """Best label path under the BIO constraint (``I-c`` only after ``B-c`` / ``I-c``) for ONE
    layer.  lp: (n, 1 + 2k) float64 log-probabilities of a layer with k classes.  Deterministic
    (ties: lower id)."""
    n, nlab = lp.shape
    NEG = -1e30
    Bi = np.arange((nlab - 1) // 2) * 2 + 1
    Ii = Bi + 1
    s = lp[0].copy()
    s[Ii] = NEG
    bp = np.zeros((n, nlab), np.int16)
    for t in range(1, n):
        am = int(np.argmax(s))
        m = s[am]
        new = np.empty(nlab)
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


def decode_window(logits: tuple[np.ndarray, ...], offset: int) -> list[dict]:
    """Spans of one window, both layers: dicts with (global) class, byte_start/end (absolute) and
    score, layer A's spans first.  Each layer is decoded alone; spans of different layers may
    overlap."""
    out = []
    for L, lg in enumerate(logits):
        out += _decode_layer(lg, offset, LAYER_OFFSET[L])
    return out


def _decode_layer(logits: np.ndarray, offset: int, cls_offset: int) -> list[dict]:
    """Spans of one layer of one window.  A span's score is the mean over its bytes of its
    class's probability mass (``B-c`` + ``I-c``) in this layer."""
    z = logits.astype(np.float64)
    z = z - z.max(-1, keepdims=True)
    pr = np.exp(z)
    pr /= pr.sum(-1, keepdims=True)
    path = viterbi(np.log(np.maximum(pr, 1e-300)))
    cls_mass = pr[:, 1::2] + pr[:, 2::2]                      # (n, classes of this layer)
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
        out.append(dict(cls=int(c) + cls_offset, byte_start=offset + a, byte_end=offset + b,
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
    """All decoded spans of a document (any score), window by window and inside a window by
    (byte_start, byte_end, class), and the sha256 of the float32 logits of every window, layer A
    then layer B (the replay witness)."""
    h = hashlib.sha256()
    spans: list[dict] = []
    for s, e in windows(raw):
        lgs = window_logits(p, raw, s, e)
        for lg in lgs:
            h.update(np.ascontiguousarray(lg).tobytes())
        win = []
        for sp in decode_window(lgs, s):
            a, b = snap_and_trim(raw, sp["byte_start"], sp["byte_end"])
            if b > a:
                sp.update(byte_start=a, byte_end=b)
                win.append(sp)
        spans += sorted(win, key=lambda x: (x["byte_start"], x["byte_end"], x["cls"]))
    return spans, h.hexdigest()
