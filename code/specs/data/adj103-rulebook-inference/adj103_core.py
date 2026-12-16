"""ADJ103 core: data generator, tiny pointer transformer, decoding, hashing.

Everything the experiment needs that must be *byte-for-byte identical*
between the machine that produced an answer and the verifier that replays it
lives here, and its SHA-256 (``code_sha256``) is written into every record.

THE IDEA, in one paragraph
--------------------------
We do not ask a model for "the right answer"; sometimes there is none.  We
ask for *defensible* work: the model first SELECTS evidence (whole sentences
of the input, by byte range), then a second tiny model sees ONLY that
evidence plus the query and either copies the answer name out of the evidence
by pointer, or emits the label "none" (not derivable).  Every character of
the output is therefore either ``copy(ptr)`` -- provably equal to an input
byte -- or a model-written ``label``.  The record of that is replayable on a
CPU and checkable by a standalone verifier (``verify_record.py``).

Data: invented-name family documents.  A *sentence* may state a parent fact
(five training templates, two held-out ones), a non-fact decoy ("likes tea",
"works at X's shop"), a negation ("A is not B's mother") or a sibling fact
(the wrong relation for a parent query).  A *query* is ``?k|Name|``: "who is
the k-th ancestor of Name?" (k=1 parent, k=2 grandparent, k=3 great-
grandparent).  Gold evidence is exactly the sentences a forward-chaining
solver walks; if the chain breaks, the answer is "none" and the gold evidence
is the partial chain.
"""

import hashlib
import json
import math
import os
import re
import string

# CPU only, and as deterministic as XLA CPU lets us be (see FINDINGS.md).
os.environ.setdefault("JAX_PLATFORMS", "cpu")
os.environ.setdefault(
    "XLA_FLAGS",
    "--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=1")
os.environ.setdefault("OMP_NUM_THREADS", "1")

import jax  # noqa: E402
import jax.numpy as jnp  # noqa: E402
import numpy as np  # noqa: E402
import optax  # noqa: E402

jax.config.update("jax_platforms", "cpu")

HERE = os.path.dirname(os.path.abspath(__file__))

# ------------------------------------------------------------ vocabulary ----

CHARS = list(string.ascii_letters + "0123456789 .,'?|")
PAD, EOS = 0, 1
STOI = {c: i + 2 for i, c in enumerate(CHARS)}
ITOS = {i: c for c, i in STOI.items()}
V = len(CHARS) + 2
ID0, ID1 = STOI["0"], STOI["1"]
# context lengths: E docs / stage-2 evidence / stage-1 (query + one sentence)
L_DOC, L_EV, L_SENT = 352, 256, 64

# ------------------------------------------------------------------ data ----

CONS, VOW = "bdfgklmnprstvz", "aeiou"
FOODS = ["tea", "soup", "jazz", "chess", "apples", "rice", "plums", "maps"]
CITIES = ["Paris", "Oslo", "Lima", "Cairo", "Quito", "Hanoi", "Riga"]
TRAIN_T = ["{P} is {C}'s {gp}.", "{C}'s {gp} is {P}.",
           "{C} is the {gc} of {P}.", "{P} is the {gp} of {C}.",
           "{P} has a {gc}, {C}."]
OOD_T = ["{C} was born to {P}.", "{P} became the {gp} of {C}."]


def new_name(rng, used):
    while True:
        n = "".join(rng.choice(list(CONS)) + rng.choice(list(VOW))
                    for _ in range(int(rng.integers(2, 4)))).capitalize()
        if n not in used:
            used.add(n)
            return n


def fam_sentence(rng, P, C, tset):
    t = (TRAIN_T if tset == "train" else OOD_T)[
        int(rng.integers(len(TRAIN_T if tset == "train" else OOD_T)))]
    return t.format(P=P, C=C, gp=rng.choice(["mother", "father"]),
                    gc=rng.choice(["son", "daughter"]))


def decoy_sentence(rng, A, B):
    """Non-family (fact None) decoys; some reuse chain names on purpose."""
    k = int(rng.integers(6))
    if k == 0:
        return f"{A} likes {rng.choice(FOODS)}."
    if k == 1:
        return f"{A} works at {B}'s shop."
    if k == 2:
        return f"{A} is {B}'s {rng.choice(['friend', 'neighbor', 'boss'])}."
    if k == 3:
        return f"{A} is not {B}'s {rng.choice(['mother', 'father'])}."
    if k == 4:
        return f"{A} lives in {rng.choice(CITIES)}."
    return f"{A} is {B}'s {rng.choice(['sister', 'brother'])}."   # wrong rel.


def solve(sents, X, k):
    """Reference solver over sentence metadata -> (answer|None, used idx).
    Raises ValueError on ambiguity (a child with two parents)."""
    par = {}
    for i, (_, f) in enumerate(sents):
        if f is not None:
            P, C = f
            if C in par and par[C][0] != P:
                raise ValueError("ambiguous")
            par[C] = (P, i)
    used, cur = [], X
    for _ in range(k):
        if cur not in par:
            return None, used
        cur, i = par[cur]
        used.append(i)
    return cur, used


def gen_doc(rng, depth, kind, n_sent, tset="train", gold_tset=None):
    """kind: present | noX | hop_missing | sibling | broken."""
    gold_tset = gold_tset or tset
    used = set()
    chain = [new_name(rng, used) for _ in range(depth + 1)]
    sents = []
    j = int(rng.integers(1, depth + 1))        # the hop that is sabotaged
    for h in range(1, depth + 1):              # hop h: chain[h] parent of chain[h-1]
        P, C = chain[h], chain[h - 1]
        if kind in ("hop_missing", "sibling", "broken") and h == j:
            if kind == "sibling":
                sents.append((f"{P} is {C}'s {rng.choice(['sister', 'brother'])}.",
                              None))
            elif kind == "broken":
                W = new_name(rng, used)
                sents.append((fam_sentence(rng, P, W, gold_tset), (P, W)))
            continue
        if kind != "present" and h > j and rng.random() < 0.3:
            continue                           # not every upper hop is shown
        sents.append((fam_sentence(rng, P, C, gold_tset), (P, C)))
    if kind == "hop_missing" and rng.random() < 0.5:
        sents.append((f"{chain[j]} is not {chain[j - 1]}'s "
                      f"{rng.choice(['mother', 'father'])}.", None))
    blocked = set(chain[:depth])               # these already have (or must lack) a parent
    assigned = {f[1] for _, f in sents if f}
    while len(sents) < n_sent:
        r = rng.random()
        if r < 0.40:                           # family, fresh people
            P, C = new_name(rng, used), new_name(rng, used)
            sents.append((fam_sentence(rng, P, C, tset), (P, C)))
        elif r < 0.50:                         # chain person as parent of fresh child
            C = new_name(rng, used)
            P = chain[int(rng.integers(len(chain)))]
            sents.append((fam_sentence(rng, P, C, tset), (P, C)))
        elif r < 0.56 and chain[-1] not in blocked | assigned:
            P = new_name(rng, used)
            assigned.add(chain[-1])
            sents.append((fam_sentence(rng, P, chain[-1], tset), (P, chain[-1])))
        else:
            pool = chain + [new_name(rng, used)]
            A, B = [pool[int(rng.integers(len(pool)))] for _ in range(2)]
            if A == B:
                B = new_name(rng, used)
            sents.append((decoy_sentence(rng, A, B), None))
    order = rng.permutation(len(sents))
    sents = [sents[i] for i in order]
    X = chain[0] if kind != "noX" else new_name(rng, used)
    return make_doc(sents, depth, X, kind)


def make_doc(sents, k, X, kind):
    text, spans, pos = "", [], 0
    for i, (s, _) in enumerate(sents):
        if i:
            text += " "
            pos += 1
        spans.append((pos, pos + len(s)))
        text += s
        pos += len(s)
    ans, used = solve(sents, X, k)
    return dict(doc=text, spans=spans, sents=sents, k=k, X=X, kind=kind,
                answer=ans, gold=sorted(used),
                last_hop=used[-1] if (ans and used) else None)


def other_queries(rng, d, n):
    """Extra queries on the same document (shared premises)."""
    names = sorted({n for _, f in d["sents"] if f for n in f})
    out = []
    for _ in range(n):
        k = int(rng.integers(1, 3))
        X = names[int(rng.integers(len(names)))]
        out.append(make_doc(d["sents"], k, X, "other"))
    return out


def qtext(k, X):
    return f"?{k}|{X}|"


def final_name_pos(d, evi):
    """Offset of the answer name inside the last-hop sentence (if answer)."""
    if d["answer"] is None:
        return None
    last = d["last_hop"]
    s = d["sents"][last][0]
    m = re.search(r"\b" + d["answer"] + r"\b", s)
    return last, m.start()


def enc(s):
    return [STOI[c] for c in s]


def dec(ids):
    return "".join(ITOS.get(int(i), "") for i in ids)


def ev_prefix(texts, k, X):
    """Stage-2 input: selected sentences joined by a space, then the query."""
    ev = " ".join(texts)
    return ev + qtext(k, X), ev


# ---- batch builders (one per model) -----------------------------------

TRAIN_CFG = dict(depths=[1, 2], p_absent=0.4, n_sent=[4, 7])
ABSENT = ["noX", "hop_missing", "sibling", "broken"]


def sample_train_doc(rng):
    depth = int(rng.choice(TRAIN_CFG["depths"]))
    kind = "present"
    if rng.random() < TRAIN_CFG["p_absent"]:
        kind = str(rng.choice(ABSENT))
    n = int(rng.integers(TRAIN_CFG["n_sent"][0], TRAIN_CFG["n_sent"][1] + 1))
    return gen_doc(rng, depth, kind, max(n, depth + 2))


def sample_hop_doc(rng):
    """Single-hop training item for stages 1/2: a chain/absent document as
    for E, but the query is ``?1|Name|`` (who is Name's PARENT?) about a
    random person -- sometimes the chain's first child, sometimes a middle
    link, sometimes a decoy person or one absent from the document.  The
    k-hop answer is composed from single hops by a CPU loop (pipeline.py),
    not learned by the weights."""
    d = sample_train_doc(rng)
    names = sorted({n for _, f in d["sents"] if f for n in f}) or sorted(
        set(re.findall(r"[A-Z][a-z]+", d["doc"])))
    r = rng.random()
    if r < 0.12:
        X = new_name(rng, set(names))
    else:
        X = names[int(rng.integers(len(names)))]
    return make_doc(d["sents"], 1, X, "hop")


def pair_seq(k, X, sentence):
    """Stage-1 input: the query then ONE sentence; the label sits on the
    sentence's final '.'."""
    return enc(qtext(k, X) + sentence)


def batch_stage1(rng, bs):
    """Sentence-level relevance: (query, one sentence) -> is this sentence
    the one that states X's parent?  Half the pairs are gold sentences when
    the document has one; the rest are decoys/other facts from the same
    document (negations, siblings, other people, name look-alikes)."""
    x = np.zeros((bs, L_SENT), np.int32)
    y = np.zeros((bs, L_SENT), np.int32)
    tm = np.zeros((bs, L_SENT), np.float32)
    for b in range(bs):
        d = sample_hop_doc(rng)
        n = len(d["sents"])
        if d["gold"] and rng.random() < 0.5:
            i = d["gold"][0]
        else:
            i = int(rng.integers(n))
        s = pair_seq(d["k"], d["X"], d["sents"][i][0])
        x[b, :len(s)] = s
        y[b, len(s) - 1] = ID1 if i in d["gold"] else ID0
        tm[b, len(s) - 1] = 1.0
    return dict(x=x, y=y, tm=tm)


def stage2_example(d, sel, rng=None):
    """Evidence = sentences ``sel`` (doc order). Label by the solver on them."""
    sel = sorted(sel)
    sub = [d["sents"][i] for i in sel]
    ans, used = solve(sub, d["X"], d["k"])
    texts = [d["sents"][i][0] for i in sel]
    prefix, ev = ev_prefix(texts, d["k"], d["X"])
    offs, p = [], 0
    for t in texts:
        offs.append(p)
        p += len(t) + 1
    tgt = (ans if ans else "none") + "."
    src = None
    if ans:
        last = used[-1]
        m = re.search(r"\b" + ans + r"\b", texts[last])
        src = offs[last] + m.start()
    return dict(prefix=prefix, ev=ev, sel=sel, offs=offs, target=tgt,
                ans=ans, src=src)


def batch_stage2(rng, bs, deep=False, src=None):
    """deep=True: direct k-hop queries (k in {1,2}) answered from the gold
    evidence in ONE step -- the end-to-end-in-weights counterpart (ptr2)."""
    n = bs
    x = np.zeros((n, L_EV), np.int32)
    y = np.zeros((n, L_EV), np.int32)
    tm = np.zeros((n, L_EV), np.float32)
    valid = np.zeros((n, L_EV, L_EV + 1), bool)
    prev = np.full((n, L_EV), -1, np.int32)
    for b in range(n):
        while src is None:
            d = sample_train_doc(rng) if deep else sample_hop_doc(rng)
            extras = [i for i in range(len(d["sents"])) if i not in d["gold"]]
            r = rng.random()
            ne = 0 if r < 0.4 else (1 if r < 0.8 else 2)
            sel = list(d["gold"]) + list(rng.permutation(extras)[:ne]) \
                if extras else list(d["gold"])
            try:
                e = stage2_example(d, sel)
            except ValueError:
                continue
            if len(e["prefix"]) + 14 < L_EV:
                break
        if src is not None:                 # fixed (doc, evidence) pairs
            e = stage2_example(*src[b])
        t0 = len(e["prefix"])
        s = enc(e["prefix"] + e["target"]) + [EOS]
        x[b, :len(s)] = s
        y[b, :len(s) - 1] = s[1:]
        for i in range(len(e["target"]) + 1):
            t = t0 - 1 + i
            tm[b, t] = 1.0
            if e["ans"] and i < len(e["ans"]):
                valid[b, t, e["src"] + i] = True
                prev[b, t + 1] = e["src"] + i
            else:
                valid[b, t, L_EV] = True
    return dict(x=x, y=y, tm=tm, valid=valid, prev=prev)


def batch_Eptr(rng, bs, src=None):
    """End-to-end pointer baseline: document + direct k-hop query, answer
    copied by pointer from the document (no evidence bottleneck)."""
    L = L_DOC
    x = np.zeros((bs, L), np.int32)
    y = np.zeros((bs, L), np.int32)
    tm = np.zeros((bs, L), np.float32)
    valid = np.zeros((bs, L, L + 1), bool)
    prev = np.full((bs, L), -1, np.int32)
    for b in range(bs):
        d = src[b] if src else sample_train_doc(rng)
        pre = d["doc"] + qtext(d["k"], d["X"])
        tgt = (d["answer"] or "none") + "."
        s = enc(pre + tgt) + [EOS]
        x[b, :len(s)] = s
        y[b, :len(s) - 1] = s[1:]
        if d["answer"]:
            last, off = final_name_pos(d, None)
            base = d["spans"][last][0] + off
        for i in range(len(tgt) + 1):
            t = len(pre) - 1 + i
            tm[b, t] = 1.0
            if d["answer"] and i < len(d["answer"]):
                valid[b, t, base + i] = True
                prev[b, t + 1] = base + i
            else:
                valid[b, t, L] = True
    return dict(x=x, y=y, tm=tm, valid=valid, prev=prev)


def batch_E(rng, bs, src=None):
    x = np.zeros((bs, L_DOC), np.int32)
    y = np.zeros((bs, L_DOC), np.int32)
    tm = np.zeros((bs, L_DOC), np.float32)
    for b in range(bs):
        d = src[b] if src else sample_train_doc(rng)
        pre = d["doc"] + qtext(d["k"], d["X"])
        s = enc(pre + (d["answer"] or "none") + ".") + [EOS]
        x[b, :len(s)] = s
        y[b, :len(s) - 1] = s[1:]
        tm[b, len(pre) - 1:len(s) - 1] = 1.0
    return dict(x=x, y=y, tm=tm)


# ----------------------------------------------------------------- model ----

D, NL, NH, DP = 64, 2, 4, 64
DH = D // NH


def init(key, L, kind):
    ks = iter(jax.random.split(key, 64))

    def n(shape):
        return jax.random.normal(next(ks), shape) * 0.02

    one, zero = jnp.ones(D), jnp.zeros(D)
    p = dict(tok=n((V, D)), pos=n((L, D)), lnf=(one, zero), out=n((D, V)),
             layers=[])
    if kind in ("ptr", "eptr", "ptr2"):
        p.update(pq=n((D, DP)), pk=n((D, DP)), gen=n((DP,)), cemb=n((V, D)),
                 cnone=n((D,)), calpha=jnp.zeros(()))
    for _ in range(NL):
        p["layers"].append(dict(
            ln1=(one, zero), qkv=n((D, 3 * D)), o=n((D, D)),
            ln2=(one, zero), w1=n((D, 4 * D)), b1=jnp.zeros(4 * D),
            w2=n((4 * D, D)), b2=zero))
    return p


def ln(h, g, b):
    m = h.mean(-1, keepdims=True)
    v = ((h - m) ** 2).mean(-1, keepdims=True)
    return (h - m) / jnp.sqrt(v + 1e-5) * g + b


def forward(p, x, prev, ptr, causal):
    """Returns logits, pointer logits (or None), attention (B,NL,NH,T,T).
    ptr: pointer head + span continuation.  causal: causal vs bidirectional
    attention (stage 1 reads the whole document at once)."""
    B, T = x.shape
    h = p["tok"][x] + p["pos"][:T]
    allow = (x != PAD)[:, None, None, :]
    if causal:
        allow = allow & jnp.tril(jnp.ones((T, T), bool))
    if ptr:
        has = prev >= 0
        nxt_pos = jnp.clip(prev + 1, 0, T - 1)
        nxt_tok = jnp.take_along_axis(x, nxt_pos, 1)
        h = h + jnp.where(has[..., None], p["cemb"][nxt_tok], p["cnone"])
    atts = []
    for lp in p["layers"]:
        a = ln(h, *lp["ln1"])
        q, k, v = jnp.split(a @ lp["qkv"], 3, -1)
        sh = lambda z: z.reshape(B, T, NH, DH).transpose(0, 2, 1, 3)  # noqa: E731
        q, k, v = sh(q), sh(k), sh(v)
        s = q @ k.transpose(0, 1, 3, 2) / math.sqrt(DH)
        w = jax.nn.softmax(jnp.where(allow, s, -1e9), -1)
        atts.append(w)
        h = h + (w @ v).transpose(0, 2, 1, 3).reshape(B, T, D) @ lp["o"]
        a = ln(h, *lp["ln2"])
        h = h + jax.nn.gelu(a @ lp["w1"] + lp["b1"]) @ lp["w2"] + lp["b2"]
    h = ln(h, *p["lnf"])
    logits = h @ p["out"]
    plog = None
    if ptr:
        q, k = h @ p["pq"], h @ p["pk"]
        ps = q @ k.transpose(0, 2, 1) / math.sqrt(DP)
        nxt = (jnp.arange(T)[None, None, :] == nxt_pos[..., None]) & has[..., None]
        ps = ps + p["calpha"] * nxt
        cm = jnp.tril(jnp.ones((T, T), bool))
        ps = jnp.where(cm, ps, -1e9)
        g = (q @ p["gen"])[..., None] / math.sqrt(DP)
        plog = jnp.concatenate([ps, g], -1)
    return logits, plog, jnp.stack(atts, 1)


def loss_fn(p, b, kind):
    if kind == "cls":
        logits, _, _ = forward(p, b["x"], None, False, False)
        two = jnp.stack([logits[..., ID0], logits[..., ID1]], -1)
        ce = optax.softmax_cross_entropy_with_integer_labels(
            two, (b["y"] == ID1).astype(jnp.int32))
        return (ce * b["tm"]).sum() / b["tm"].sum()
    if kind == "lm":
        logits, _, _ = forward(p, b["x"], None, False, True)
        ce = optax.softmax_cross_entropy_with_integer_labels(logits, b["y"])
        return (ce * b["tm"]).sum() / b["tm"].sum()
    logits, plog, _ = forward(p, b["x"], b["prev"], True, True)
    ce = optax.softmax_cross_entropy_with_integer_labels(logits, b["y"])
    lp = jax.nn.log_softmax(plog, -1)
    pl = -jax.scipy.special.logsumexp(jnp.where(b["valid"], lp, -1e9), -1)
    return ((ce + pl) * b["tm"]).sum() / b["tm"].sum()


KIND_L = dict(cls=L_SENT, lm=L_DOC, ptr=L_EV, eptr=L_DOC, ptr2=L_EV)
KIND_BATCH = dict(cls=batch_stage1, lm=batch_E, ptr=batch_stage2, eptr=batch_Eptr,
                  ptr2=lambda rng, bs: batch_stage2(rng, bs, deep=True))
PTR_KINDS = ("ptr", "eptr", "ptr2")


# ---------------------------------------------------- weights & hashing ----

def flat_params(p):
    leaves = jax.tree_util.tree_flatten_with_path(p)[0]
    return {jax.tree_util.keystr(k): np.asarray(v, np.float32)
            for k, v in leaves}


def weights_sha256(p):
    h = hashlib.sha256()
    for k, v in sorted(flat_params(p).items()):
        h.update(k.encode() + str(v.shape).encode())
        h.update(np.ascontiguousarray(v).tobytes())
    return h.hexdigest()


def save_weights(p, path):
    np.savez(path, **{k.replace("/", "_"): v
                      for k, v in flat_params(p).items()})


def load_weights(path, kind):
    tmpl = init(jax.random.PRNGKey(0), KIND_L[kind], kind)
    z = np.load(path)
    leaves, treedef = jax.tree_util.tree_flatten_with_path(tmpl)
    new = [jnp.asarray(z[jax.tree_util.keystr(k)]) for k, _ in leaves]
    return jax.tree_util.tree_unflatten(treedef, new)


def param_count(p):
    return int(sum(v.size for v in flat_params(p).values()))


def sha_bytes(b):
    return hashlib.sha256(b).hexdigest()


def code_sha256():
    return sha_bytes(open(os.path.join(HERE, "adj103_core.py"), "rb").read())


def canon(o):
    return json.dumps(o, sort_keys=True, separators=(",", ":"))


def numerics():
    return dict(dtype="float32", backend=jax.default_backend(),
                xla_flags=os.environ.get("XLA_FLAGS", ""),
                jax=jax.__version__, optax=optax.__version__,
                numpy=np.__version__, devices=str(jax.devices()))


# ---------------------------------------------------------------- train ----

HP = dict(lr=1e-3, wd=0.01, warmup=200, final_frac=0.05, bs=32)


def train(kind, seed, steps, bs=32, log=None):
    import sys
    import time
    log = log or sys.stderr
    p = init(jax.random.PRNGKey(seed), KIND_L[kind], kind)
    warm = min(HP["warmup"], steps // 5)
    sched = optax.warmup_cosine_decay_schedule(
        0.0, HP["lr"], warm, steps, HP["lr"] * HP["final_frac"])
    opt = optax.adamw(sched, weight_decay=HP["wd"])
    st = opt.init(p)

    @jax.jit
    def step(p, st, b):
        loss, g = jax.value_and_grad(loss_fn)(p, b, kind)
        u, st = opt.update(g, st, p)
        return optax.apply_updates(p, u), st, loss

    rng = np.random.default_rng(1000 + seed)
    man = hashlib.sha256()
    t = time.time()
    for i in range(steps):
        b = KIND_BATCH[kind](rng, bs)
        for k in sorted(b):
            if k in ("x", "y"):
                man.update(b[k].tobytes())
        p, st, loss = step(p, st, {k: jnp.asarray(v) for k, v in b.items()})
        if i % 500 == 0 or i == steps - 1:
            print(f"[{kind} s{seed}] step {i} loss {float(loss):.4f} "
                  f"({time.time() - t:.0f}s)", file=log, flush=True)
    meta = dict(kind=kind, init_seed=seed, data_seed=1000 + seed, steps=steps,
                batch_size=bs, optimizer="adamw", hparams=dict(HP, warmup=warm),
                schedule="warmup_cosine_decay", data_config=dict(
                    TRAIN_CFG, templates=TRAIN_T, absent_kinds=ABSENT,
                    query="single hop ?1|Name| (stages 1/2)" if kind in ("cls", "ptr")
                    else "direct ?k|Name|, k in {1,2}"),
                training_data_manifest_sha256=man.hexdigest(),
                manifest_def="sha256 over int32 bytes of every batch x then y,"
                             " in step order",
                final_loss=float(loss), weights_sha256=weights_sha256(p),
                code_sha256=code_sha256(), numerics=numerics(),
                param_count=param_count(p), train_seconds=time.time() - t,
                arch=dict(D=D, NL=NL, NH=NH, DP=DP, L=KIND_L[kind], V=V,
                          kind=kind))
    return p, meta


# --------------------------------------------------------------- decode ----

_fwd = jax.jit(forward, static_argnums=(3, 4))


def run_fwd(p, x, prev, ptr, causal):
    out = _fwd(p, x, prev, ptr, causal)
    return [None if o is None else np.asarray(o) for o in out]


def softmax_np(z):
    z = z - z.max(-1, keepdims=True)
    e = np.exp(z)
    return e / e.sum(-1, keepdims=True)


def decode(p, prefixes, kind, maxsteps=14, chunk=64):
    """Greedy decode.  ptr: copy-mode emission (token = x[ptr] unless GEN).
    Returns per-example dict: text, ptrs (-1 = label), score (min step conf),
    plus the final padded x/prev for logits hashing."""
    L = KIND_L[kind]
    res = []
    for c0 in range(0, len(prefixes), chunk):
        pf = prefixes[c0:c0 + chunk]
        n = len(pf)
        x = np.zeros((n, L), np.int32)
        ps = np.full((n, L), -1, np.int32)
        cur = np.array([len(s) - 1 for s in pf])
        for b, s in enumerate(pf):
            x[b, :len(s)] = enc(s)
        done = np.zeros(n, bool)
        rows = np.arange(n)
        ptrs = [[] for _ in range(n)]
        conf = [[] for _ in range(n)]
        for _ in range(maxsteps):
            logits, plog, _ = run_fwd(p, x, ps, kind in PTR_KINDS, True)
            tp = softmax_np(logits[rows, cur])
            tok = tp.argmax(-1)
            if kind in PTR_KINDS:
                pp = softmax_np(plog[rows, cur])
                ptr = pp.argmax(-1)
                gen = ptr == L
                copied = np.take_along_axis(
                    x, np.minimum(ptr, L - 1)[:, None], 1)[:, 0]
                e = np.where(gen, tok, copied)
                cf = np.where(gen, pp[rows, ptr] * tp[rows, tok],
                              pp[rows, ptr])
            else:
                ptr = np.full(n, -1)
                e = tok
                cf = tp[rows, tok]
            nxt = np.minimum(cur + 1, L - 1)
            w = ~done
            x[rows[w], nxt[w]] = e[w]
            if kind in PTR_KINDS:
                ps[rows[w], nxt[w]] = np.where(ptr[w] == L, -1, ptr[w])
            for b in np.where(w)[0]:
                ptrs[b].append(-1 if ptr[b] == L else int(ptr[b]))
                conf[b].append(float(cf[b]))
            done |= e == EOS
            cur = np.where(done, cur, nxt)
            if done.all():
                break
        for b in range(n):
            s0 = len(pf[b])
            ids = list(x[b, s0:s0 + len(ptrs[b])])
            ids = ids[:ids.index(EOS)] if EOS in ids else ids
            res.append(dict(text=dec(ids), ptrs=ptrs[b][:len(ids)],
                            score=float(min(conf[b][:len(ids) + 1] or [0.0])),
                            x=x[b].copy(), prev=ps[b].copy(),
                            start=s0 - 1, end=s0 + len(ids)))
    return res


def parse_answer(text):
    t = text[:-1] if text.endswith(".") else None
    if t is None or t in ("", "none"):
        return None
    return t


def logits_hash(p, r, kind):
    """Batch-1 forward over the finished sequence; hash answer-position
    logits (and pointer logits) as float32 bytes."""
    logits, plog, _ = run_fwd(p, r["x"][None], r["prev"][None],
                              kind in PTR_KINDS, True)
    h = hashlib.sha256()
    sl = slice(r["start"], r["end"])
    h.update(np.ascontiguousarray(logits[0, sl]).tobytes())
    if plog is not None:
        h.update(np.ascontiguousarray(plog[0, sl]).tobytes())
    return h.hexdigest()


def segment(doc):
    """Deterministic sentence segmenter: (start, end) byte spans, end
    exclusive, each ending at its '.' (names never contain '.')."""
    return [(m.start(), m.end()) for m in re.finditer(r"[^ ][^.]*\.", doc)]


def select_sentences(p1, items, with_hash=False):
    """Stage 1: indices of the sentences flagged relevant to ?k|X|, per item
    (dict with doc, k, X).  Each sentence is scored independently together
    with the query.  The optional hash covers the batch-1 logits row at each
    sentence's final '.', for every sentence of the document."""
    out, hashes = [], []
    pairs = []
    for ii, d in enumerate(items):
        for j, (a, e) in enumerate(segment(d["doc"])):
            pairs.append((ii, j, pair_seq(d["k"], d["X"], d["doc"][a:e])))
    flag = {}
    for c0 in range(0, len(pairs), 128):
        ch = pairs[c0:c0 + 128]
        x = np.zeros((len(ch), L_SENT), np.int32)
        for b, (_, _, sq) in enumerate(ch):
            x[b, :len(sq)] = sq
        logits, _, _ = run_fwd(p1, x, None, False, False)
        for b, (ii, j, sq) in enumerate(ch):
            row = logits[b, len(sq) - 1]
            flag[(ii, j)] = bool(row[ID1] > row[ID0])
    for ii, d in enumerate(items):
        n = len(segment(d["doc"]))
        out.append([j for j in range(n) if flag[(ii, j)]])
    if with_hash:
        for ii, d in enumerate(items):
            h = hashlib.sha256()
            for (i2, j, sq) in [p for p in pairs if p[0] == ii]:
                l1, _, _ = run_fwd(p1, np.array([sq + [0] * (L_SENT - len(sq))], np.int32),
                                   None, False, False)
                h.update(np.ascontiguousarray(l1[0, len(sq) - 1]).tobytes())
            hashes.append(h.hexdigest())
    return (out, hashes) if with_hash else out


# ---- symbolic parser (used by the verifier as an independent check) ------

NAME = r"(?P<{}>[A-Z][a-z]+)"
_PAT = [
    r"{P} is {C}'s (?:mother|father)\.",
    r"{C}'s (?:mother|father) is {P}\.",
    r"{C} is the (?:son|daughter) of {P}\.",
    r"{P} is the (?:mother|father) of {C}\.",
    r"{P} has a (?:son|daughter), {C}\.",
    r"{C} was born to {P}\.",
    r"{P} became the (?:mother|father) of {C}\.",
]
FACT_RES = [re.compile("^" + t.replace("{P}", NAME.format("P")).replace(
    "{C}", NAME.format("C")) + "$") for t in _PAT]


def parse_fact(sentence):
    """-> (parent, child, (p_start, p_end) offsets in the sentence) or None."""
    for r in FACT_RES:
        m = r.match(sentence)
        if m:
            return m.group("P"), m.group("C"), m.span("P")
    return None
