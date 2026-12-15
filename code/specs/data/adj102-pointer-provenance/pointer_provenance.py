"""ADJ102 -- can a tiny transformer say WHERE each output character came from,
in a way that can be CHECKED, instead of guessing from attention weights?

THE QUESTION
------------
A language model that answers from a document is more useful if every output
token can be traced back to the input position it came from ("provenance").
The cheap way to get provenance is to look at attention weights.  That is
known to be unreliable (Jain & Wallace 2019, "Attention is not Explanation";
our own ADJ75/ADJ82/ADJ85 probes).  This script tests the alternative: give
the model an explicit POINTER and make the pointer the mechanism of copying,
so the claim "this character came from position j" is true by construction
and a CPU can check it:   output[i] == input[ptr[i]].

THE TASK (a toy, on purpose)
----------------------------
The input is a few "key=value;" records followed by a query "?key|".  The
target is "row(key,value)." -- the key and the value must be COPIED from the
source, everything else ("row(", ",", ").") is a fixed template the model just
GENERATES.  Example::

    dose=ab3;rate=x9;days=ab3;?dose|row(dose,ab3).

In half of the examples a DECOY key holds an identical value ("days=ab3").
Then the right characters can be read from two places, and only one of them
is the record the query asked about.  That is exactly the case where
"right characters" and "right provenance" can disagree.

Training values are 2-4 characters long.  Test splits:
    id    2-4 characters (what it trained on)
    ood   5-6 characters (longer than ever seen)
    ood2  7-8 characters

THE ARMS (what `--arms` accepts)
--------------------------------
  lm     plain causal transformer, next-token loss only.  Provenance has to be
         READ OFF its attention weights (we are generous: the single best
         head is chosen by looking at the test set).
  joint  the same transformer plus a POINTER HEAD: for every position it
         scores every earlier input position plus one extra "GEN" slot
         ("I generated this myself").  Trained with the marginal likelihood
         over all valid sources.  The token head still emits the character.
         Evaluated two ways: mode "joint" (token head emits) and mode "copy"
         (if the pointer says j != GEN the emitted char IS input[j]).
  cont   joint + SPAN CONTINUATION.  The previous step's pointer is fed back
         as an extra input embedding (the character right after the span that
         was just copied) and a learned bias is added to the logit of the
         position right after it.  Length-agnostic, so it should extend to
         longer values.  Training feeds the gold source of the previous char
         (always the first valid one -- the record copy of a key).
  cont2  cont, but in training the fed-back previous source is a RANDOM valid
         source.  Fixes a train/decode mismatch (see FINDINGS.md): at decode
         the pointer prefers the query copy of the key; cont only ever saw
         the record copy during training.

METRICS
-------
  * whole answer correct (free-running greedy decode, exact string match)
  * copied characters correct (teacher forced)
  * provenance correct: the claimed source is one of the valid sources
  * decoy picked: for value characters whose value also appears under the
    decoy key, how often the pointer points at the decoy copy
  * counterfactual 1: edit the character at the CLAIMED source; the output at
    that step must follow the edit
  * counterfactual 2: edit the same character in the DECOY copy; the output
    must NOT change (a negative control)

Run (positional, same as every result file in results/)::

    python pointer_provenance.py STEPS SEEDS N_TEST OUT.json [ARMS]
    python pointer_provenance.py 5000 0,1,2 1000 results_cont2.json cont2

Note the pointer head's *causal* mask means a position can only point at
itself or earlier positions, which is all this task needs.
"""

import json
import math
import sys
import time

import jax
import jax.numpy as jnp
import numpy as np
import optax

# ---------------------------------------------------------------- data ----
#
# A tiny character vocabulary.  ids 0 and 1 are PAD and EOS; the printable
# characters start at 2.

CHARS = list("abcdefghijklmnopqrstuvwxyz0123456789=;?|(),.")
PAD, EOS = 0, 1
STOI = {c: i + 2 for i, c in enumerate(CHARS)}
ITOS = {i: c for c, i in STOI.items()}
V = len(CHARS) + 2
L = 80                      # fixed context length (everything is padded to it)
GEN = L                     # index of the "I generated this" slot in the pointer
KEYS = ["dose", "rate", "days", "age", "fee", "cap", "min", "max", "term",
        "limit", "code", "zone"]
VALCH = list("abcdefghijklmnopqrstuvwxyz0123456789")

# What kind of target character is this?  Template characters are generated;
# key and value characters must be copied.
KIND_GEN, KIND_KEY, KIND_VAL = 0, 1, 2


def make_example(rng, n_pairs, vmin, vmax, p_dup):
    """One synthetic example plus all of its gold provenance.

    Returns a dict whose important fields are:
      seq     token ids of prefix + target + EOS
      t0      index of the first target token
      valid   per target token, the list of source positions that are honest
              (a key char may come from its record OR from the query; GEN for
              template chars)
      kind    KIND_GEN / KIND_KEY / KIND_VAL per target token
      distr   per target token, the position of the same char inside the
              DECOY value (-1 if there is none)
    """
    keys = list(rng.choice(KEYS, n_pairs, replace=False))
    vals = ["".join(rng.choice(VALCH, rng.integers(vmin, vmax + 1)))
            for _ in keys]
    qi = int(rng.integers(n_pairs))          # which record is queried
    oi = -1                                  # index of the decoy record
    if rng.random() < p_dup:
        oi = int(rng.choice([i for i in range(n_pairs) if i != qi]))
        vals[oi] = vals[qi]          # identical value under another key
    src, key_pos, val_pos = "", {}, {}
    for i, (k, v) in enumerate(zip(keys, vals)):
        key_pos[i] = len(src)
        src += k + "="
        val_pos[i] = len(src)
        src += v + ";"
    query = "?" + keys[qi] + "|"
    qpos = len(src) + 1                      # where the key starts in the query
    prefix = src + query
    target = "row(" + keys[qi] + "," + vals[qi] + ")."
    seq = [STOI[c] for c in prefix + target] + [EOS]
    assert len(seq) <= L, len(seq)
    k, v = keys[qi], vals[qi]
    valid, kind, distr = [], [], []
    for i in range(len(target)):
        if 4 <= i < 4 + len(k):                      # inside the key
            o = i - 4
            valid.append([key_pos[qi] + o, qpos + o])
            kind.append(KIND_KEY)
            distr.append(-1)
        elif 5 + len(k) <= i < 5 + len(k) + len(v):  # inside the value
            o = i - 5 - len(k)
            valid.append([val_pos[qi] + o])
            kind.append(KIND_VAL)
            distr.append(val_pos[oi] + o if oi >= 0 else -1)
        else:                                        # template character
            valid.append([GEN])
            kind.append(KIND_GEN)
            distr.append(-1)
    valid.append([GEN])               # EOS is generated
    kind.append(KIND_GEN)
    distr.append(-1)
    return {"seq": seq, "t0": len(prefix), "valid": valid, "kind": kind,
            "distr": distr, "prefix": prefix, "target": target, "dup": oi >= 0}


def make_batch(rng, n, split, rand_prev=False):
    """Pack `n` examples into padded numpy arrays.

    rand_prev=False  prevsrc holds the FIRST valid source (cont arm).
    rand_prev=True   prevsrc holds a RANDOM valid source (cont2 arm).
    The random choice consumes rng values only when rand_prev is True, so the
    other arms see exactly the same data stream.
    """
    if split == "ood":
        exs = [make_example(rng, 3, 5, 6, 0.5) for _ in range(n)]
    elif split == "ood2":
        exs = [make_example(rng, 3, 7, 8, 0.5) for _ in range(n)]
    else:   # "train" and "id": 3-5 records, values of 2-4 characters
        exs = [make_example(rng, int(rng.integers(3, 6)), 2, 4, 0.5)
               for _ in range(n)]
    x = np.zeros((n, L), np.int32)
    y = np.zeros((n, L), np.int32)
    tm = np.zeros((n, L), np.float32)                 # target mask
    valid = np.zeros((n, L, L + 1), bool)             # valid sources per step
    kind = np.full((n, L), -1, np.int32)
    distr = np.full((n, L), -1, np.int32)
    # prevsrc[b, s]: source position the token AT s was copied from (-1 if
    # generated / not in the target).  Gold during training; the model's own
    # pointer choice during free-running decoding.
    prevsrc = np.full((n, L), -1, np.int32)
    voff = np.full((n, L), -1, np.int32)    # offset of predicted value char
    for b, e in enumerate(exs):
        s = e["seq"]
        x[b, :len(s)] = s
        y[b, :len(s) - 1] = s[1:]
        o = 0
        for i, vs in enumerate(e["valid"]):
            t = e["t0"] - 1 + i          # position that PREDICTS target tok i
            tm[b, t] = 1.0
            valid[b, t, vs] = True
            kind[b, t] = e["kind"][i]
            distr[b, t] = e["distr"][i]
            if e["kind"][i] != KIND_GEN:
                prevsrc[b, t + 1] = (vs[int(rng.integers(len(vs)))]
                                     if rand_prev else vs[0])
            if e["kind"][i] == KIND_VAL:
                voff[b, t] = o
                o += 1
    return {"x": x, "y": y, "tm": tm, "valid": valid, "kind": kind,
            "distr": distr, "prevsrc": prevsrc, "voff": voff, "exs": exs}


# --------------------------------------------------------------- model ----
#
# A standard pre-LayerNorm decoder-only transformer, written out by hand so
# every line is visible: D=64 wide, 2 layers, 4 heads.  The pointer head
# (pq, pk, gen) reads the final hidden state.

D, NL, NH, DP = 64, 2, 4, 64
DH = D // NH


def init(key, cont=False):
    """Random parameters as a plain dict of arrays (a JAX "pytree")."""
    ks = iter(jax.random.split(key, 64))

    def n(shape):
        return jax.random.normal(next(ks), shape) * 0.02

    one, zero = jnp.ones(D), jnp.zeros(D)
    p = {"tok": n((V, D)), "pos": n((L, D)), "lnf": (one, zero),
         "out": n((D, V)), "pq": n((D, DP)), "pk": n((D, DP)),
         "gen": n((DP,)), "layers": []}
    if cont:
        # span continuation ("selective read"): embedding of the char that
        # would come NEXT in the span being copied, and a learned bias
        # toward pointing at that next position. Both are length-agnostic.
        p.update(cemb=n((V, D)), cnone=n((D,)), calpha=jnp.zeros(()))
    for _ in range(NL):
        p["layers"].append({
            "ln1": (one, zero), "qkv": n((D, 3 * D)), "o": n((D, D)),
            "ln2": (one, zero), "w1": n((D, 4 * D)), "b1": jnp.zeros(4 * D),
            "w2": n((4 * D, D)), "b2": zero})
    return p


def ln(h, g, b):
    """LayerNorm: normalise each vector to zero mean / unit variance, then
    rescale by a learned gain g and shift b."""
    m = h.mean(-1, keepdims=True)
    v = ((h - m) ** 2).mean(-1, keepdims=True)
    return (h - m) / jnp.sqrt(v + 1e-5) * g + b


def forward(p, x, prevsrc, cont=False):
    """Run the transformer.

    x        (B, T) token ids
    prevsrc  (B, T) source position the token at each step was copied from,
             or -1 (only used when cont=True)
    Returns  token logits (B, T, V),
             pointer logits (B, T, T+1) -- last column is the GEN slot,
             attention weights (B, NL, NH, T, T) for the attention baseline.
    """
    B, T = x.shape
    h = p["tok"][x] + p["pos"][:T]
    # Causal mask: position t may only look at positions <= t.
    causal = jnp.tril(jnp.ones((T, T), bool))
    if cont:
        # Span continuation input: if the previous char was copied from
        # position j, tell the model WHICH CHARACTER sits at j+1 (the next
        # char of the span being copied).  When nothing was copied, add a
        # learned "none" vector instead.
        has = prevsrc >= 0
        nxt_pos = jnp.clip(prevsrc + 1, 0, T - 1)
        nxt_tok = jnp.take_along_axis(x, nxt_pos, 1)
        h = h + jnp.where(has[..., None], p["cemb"][nxt_tok], p["cnone"])
    atts = []
    for lp in p["layers"]:
        a = ln(h, *lp["ln1"])
        q, k, v = jnp.split(a @ lp["qkv"], 3, -1)

        def sh(z):
            # (B, T, D) -> (B, NH, T, DH): split into heads.
            return z.reshape(B, T, NH, DH).transpose(0, 2, 1, 3)

        q, k, v = sh(q), sh(k), sh(v)
        s = q @ k.transpose(0, 1, 3, 2) / math.sqrt(DH)
        w = jax.nn.softmax(jnp.where(causal, s, -1e9), -1)
        atts.append(w)
        h = h + (w @ v).transpose(0, 2, 1, 3).reshape(B, T, D) @ lp["o"]
        a = ln(h, *lp["ln2"])
        h = h + jax.nn.gelu(a @ lp["w1"] + lp["b1"]) @ lp["w2"] + lp["b2"]
    h = ln(h, *p["lnf"])
    logits = h @ p["out"]
    # Pointer head: a query from the current position scored against a key
    # from every position (like attention, but over the INPUT and with a
    # single softmax that IS the provenance claim).
    q, k = h @ p["pq"], h @ p["pk"]
    ps = q @ k.transpose(0, 2, 1) / math.sqrt(DP)
    if cont:
        # Learned bias (calpha) toward "the position right after the one I
        # copied from last step".
        nxt = (jnp.arange(T)[None, None, :] == nxt_pos[..., None]) & has[..., None]
        ps = ps + p["calpha"] * nxt
    ps = jnp.where(causal, ps, -1e9)
    g = (q @ p["gen"])[..., None] / math.sqrt(DP)     # the GEN slot's logit
    plog = jnp.concatenate([ps, g], -1)               # (B, T, T+1)
    return logits, plog, jnp.stack(atts, 1)           # atts (B,NL,NH,T,T)


def loss_fn(p, x, y, tm, valid, prevsrc, use_prov, cont):
    """Token cross-entropy (+ pointer loss for every arm except lm)."""
    logits, plog, _ = forward(p, x, prevsrc, cont)
    tok = optax.softmax_cross_entropy_with_integer_labels(logits, y)
    tok = (tok * tm).sum() / tm.sum()
    if not use_prov:
        return tok
    lp = jax.nn.log_softmax(plog, -1)
    # marginal likelihood over ALL valid sources (a key char may be copied
    # from its source occurrence or from the query: both are honest)
    pl = -jax.scipy.special.logsumexp(jnp.where(valid, lp, -1e9), -1)
    return tok + (pl * tm).sum() / tm.sum()


def train(arm, seed, steps, bs=64, lr=1e-3, log=sys.stderr):
    """Train one arm with AdamW + warmup/cosine schedule; fresh batches."""
    use_prov = arm != "lm"
    cont = arm in ("cont", "cont2")
    rand_prev = arm == "cont2"
    p = init(jax.random.PRNGKey(seed), cont)
    opt = optax.adamw(optax.warmup_cosine_decay_schedule(
        0.0, lr, 200, steps, lr * 0.05), weight_decay=0.01)
    st = opt.init(p)

    @jax.jit
    def step(p, st, x, y, tm, valid, prevsrc):
        l, g = jax.value_and_grad(loss_fn)(p, x, y, tm, valid, prevsrc,
                                           use_prov, cont)
        u, st = opt.update(g, st, p)
        return optax.apply_updates(p, u), st, l

    rng = np.random.default_rng(1000 + seed)
    t = time.time()
    for i in range(steps):
        b = make_batch(rng, bs, "train", rand_prev)
        p, st, l = step(p, st, b["x"], b["y"], b["tm"], b["valid"],
                        b["prevsrc"])
        if i % 1000 == 0 or i == steps - 1:
            print(f"[{arm} s{seed}] step {i} loss {float(l):.4f} "
                  f"({time.time() - t:.0f}s)", file=log, flush=True)
    return p


# ---------------------------------------------------------- evaluation ----

fwd = jax.jit(forward, static_argnums=3)
# Which decoding modes each arm is evaluated under.
ARM_MODES = {"lm": ["lm"], "joint": ["joint", "copy"], "cont": ["joint", "copy"],
             "cont2": ["joint", "copy"]}


def run_model(p, arm, x, prevsrc):
    """Jitted forward pass returning numpy arrays."""
    return map(np.asarray, fwd(p, x, prevsrc, arm in ("cont", "cont2")))


def emit(logits, plog, x, mode):
    """Next token at every position under a decoding mode.

    mode "lm" / "joint": the token head's argmax.
    mode "copy": if the pointer says "copied from j" the token IS x[j]; only
    if the pointer says GEN does the token head get to speak.  This is the
    mode in which the provenance claim is true by construction.
    """
    tok = logits.argmax(-1)
    if mode != "copy":
        return tok
    ptr = plog.argmax(-1)
    copied = np.take_along_axis(x, np.minimum(ptr, L - 1), 1)
    return np.where(ptr == GEN, tok, copied)


def evaluate(p, data, arm):
    """Teacher-forced metrics on one test split."""
    x, y, tm, valid = data["x"], data["y"], data["tm"], data["valid"]
    kind, distr, voff = data["kind"], data["distr"], data["voff"]
    logits, plog, atts = run_model(p, arm, x, data["prevsrc"])
    tok = logits.argmax(-1)
    ptr = plog.argmax(-1)
    mask = tm > 0
    copied = mask & (kind != KIND_GEN)
    vals = mask & (kind == KIND_VAL)
    r = {}
    for m in ARM_MODES[arm]:
        e = emit(logits, plog, x, m)
        r[f"{m}.token_acc_copied"] = float((e == y)[copied].mean())
        r[f"{m}.token_acc_all"] = float((e == y)[mask].mean())
        for o in range(8):                  # per value-character offset
            sel = vals & (voff == o)
            if sel.any():
                r[f"{m}.value_char_acc_off{o}"] = float((e == y)[sel].mean())

    def hit(src):                       # src: (B, L) claimed positions
        return np.take_along_axis(valid, src[..., None], 2)[..., 0]

    # Attention-as-provenance readout (generous: best layer/head is chosen
    # on the test set itself).
    best, best_lh = -1.0, None
    for li in range(NL):
        for hi in range(NH):
            a = hit(atts[:, li, hi].argmax(-1))[copied].mean()
            if a > best:
                best, best_lh = a, (li, hi)
    r["attn.prov_acc_lastlayer_meanheads"] = float(
        hit(atts[:, -1].mean(1).argmax(-1))[copied].mean())
    r["attn.prov_acc_best_head"] = float(best)
    r["attn.best_head"] = f"L{best_lh[0]}H{best_lh[1]}"
    if arm != "lm":
        r["ptr.prov_acc_copied"] = float(hit(ptr)[copied].mean())
        r["ptr.says_gen_on_gen_tokens"] = float(
            (ptr == GEN)[mask & (kind == KIND_GEN)].mean())
        nz = mask & (ptr != GEN)
        src_tok = np.take_along_axis(x, np.minimum(ptr, L - 1), 1)
        r["ptr.claim_matches_token_head"] = float((src_tok == tok)[nz].mean())
        dmask = vals & (distr >= 0)
        r["ptr.picks_distractor_rate"] = float((ptr == distr)[dmask].mean())
        for o in range(8):
            sel = vals & (voff == o)
            if sel.any():
                r[f"ptr.prov_acc_off{o}"] = float(hit(ptr)[sel].mean())
                r[f"ptr.says_gen_off{o}"] = float((ptr == GEN)[sel].mean())
    r["attn.picks_distractor_rate_best_head"] = float(
        (atts[:, best_lh[0], best_lh[1]].argmax(-1) == distr)[
            vals & (distr >= 0)].mean())
    return r, best_lh


def counterfactual(p, data, arm, best_lh, rng):
    """Corrupt the CLAIMED source of one value token per item; does the
    output follow?  Then corrupt the distractor copy; does it stay put?"""
    x, kind, distr, tm, ps = (data["x"], data["kind"], data["distr"],
                              data["tm"], data["prevsrc"])
    logits, plog, atts = run_model(p, arm, x, ps)
    n = x.shape[0]
    ts = np.array([rng.choice(np.where((kind[b] == KIND_VAL) & (tm[b] > 0))[0])
                   for b in range(n)])
    rows = np.arange(n)
    claims = {"attn_best_head": atts[rows, best_lh[0], best_lh[1], ts].argmax(-1)}
    if arm != "lm":
        claims["ptr"] = plog[rows, ts].argmax(-1)
    modes = ARM_MODES[arm]
    base = {m: emit(logits, plog, x, m)[rows, ts] for m in modes}
    out = {}
    for cname, j in claims.items():
        ok = j < L                      # GEN claims cannot be probed
        xc = x.copy()
        newc = np.array([rng.choice([STOI[c] for c in VALCH
                                     if STOI[c] != x[b, jj]])
                         if jj < L else 0 for b, jj in zip(rows, j)])
        xc[rows[ok], j[ok]] = newc[ok]
        lc, pc, _ = run_model(p, arm, xc, ps)
        for m in modes:
            e = emit(lc, pc, xc, m)[rows, ts]
            out[f"claim={cname}/emit={m}.follows_edit"] = float(
                (e == newc)[ok].mean())
        out[f"claim={cname}.probeable_frac"] = float(ok.mean())
    # negative control: corrupt the identical distractor occurrence
    dj = distr[rows, ts]
    ok = dj >= 0
    xc = x.copy()
    newc = np.array([rng.choice([STOI[c] for c in VALCH if STOI[c] != x[b, jj]])
                     if jj >= 0 else 0 for b, jj in zip(rows, dj)])
    xc[rows[ok], dj[ok]] = newc[ok]
    lc, pc, _ = run_model(p, arm, xc, ps)
    for m in modes:
        e = emit(lc, pc, xc, m)[rows, ts]
        out[f"distractor_edit/emit={m}.unchanged"] = float(
            (e == base[m])[ok].mean())
    return out


# Free-running diagnostics are collected here by greedy_exact() and moved into
# the result row by run().
DIAG = {}


def greedy_exact(p, data, arm, mode):
    """Free-running decode. prevsrc comes from the model's OWN pointer
    choices, never from gold, so the continuation input cannot leak.

    Also records, in DIAG, (a) a few failing examples, (b) a histogram of the
    FIRST wrong target position per failing example, and (c) whether the
    pointer chose the record copy or the query copy of the key characters.
    """
    exs = data["exs"]
    n = len(exs)
    x = np.zeros((n, L), np.int32)
    ps = np.full((n, L), -1, np.int32)
    cur = np.array([len(e["prefix"]) - 1 for e in exs])
    for b, e in enumerate(exs):
        x[b, :len(e["prefix"])] = [STOI[c] for c in e["prefix"]]
    done = np.zeros(n, bool)
    rows = np.arange(n)
    ptr_log = np.full((n, L), -1, np.int32)
    for _ in range(24):
        logits, plog, _ = run_model(p, arm, x, ps)
        e = emit(logits, plog, x, mode)[rows, cur]
        ptr = plog.argmax(-1)[rows, cur]
        nxt = np.minimum(cur + 1, L - 1)
        w = ~done & (cur + 1 < L)
        x[rows[w], nxt[w]] = e[w]
        ps[rows[w], nxt[w]] = np.where(ptr[w] == GEN, -1, ptr[w])
        ptr_log[rows[w], nxt[w]] = ptr[w]
        done |= (e == EOS) | (cur + 1 >= L - 1)
        cur = np.where(done, cur, nxt)
    good = 0
    first_bad = {}
    key_src = {"query": 0, "record": 0, "other": 0}
    for b, ex in enumerate(exs):
        want = [STOI[c] for c in ex["target"]] + [EOS]
        s = len(ex["prefix"])
        got = list(x[b, s:s + len(want)])
        good += got == want
        qpos = ex["prefix"].rindex("?")
        for i in range(len(want)):
            if ex["kind"][i] == KIND_KEY and i < len(got):
                pj = ptr_log[b, s + i]
                key_src["query" if pj > qpos else ("record" if 0 <= pj < qpos else "other")] += 1
            if i >= len(got) or got[i] != want[i]:
                if i < len(got):
                    g = ITOS.get(int(got[i]), "<eos>" if got[i] == EOS else "?")
                else:
                    g = "<none>"
                tgt_ch = ex["target"][i] if i < len(ex["target"]) else "<eos>"
                tag = f"{['gen', 'key', 'val'][ex['kind'][i]]}@{i}:want={tgt_ch},got={g}"
                kind_tag = ['gen', 'key', 'val'][ex['kind'][i]] + "_pos" + str(i)
                first_bad[kind_tag] = first_bad.get(kind_tag, 0) + 1
                if len(DIAG.setdefault((arm, mode), [])) < 6:
                    DIAG[(arm, mode)].append(ex["prefix"] + " => " + tag)
                break
    DIAG[(arm, mode, "first_bad")] = dict(
        sorted(first_bad.items(), key=lambda kv: -kv[1])[:8])
    DIAG[(arm, mode, "key_ptr_src")] = key_src
    return good / n


def run(seeds, steps, n_test, arms):
    """Train every (seed, arm), evaluate on id / ood / ood2, return rows."""
    results = []
    for seed in seeds:
        for arm in arms:
            p = train(arm, seed, steps)
            for split in ["id", "ood", "ood2"]:
                rng = np.random.default_rng(99 + seed)
                data = make_batch(rng, n_test, split)
                r, best_lh = evaluate(p, data, arm)
                r.update(counterfactual(p, data, arm, best_lh,
                                        np.random.default_rng(7 + seed)))
                for m in ARM_MODES[arm]:
                    r[f"{m}.exact_match_greedy"] = greedy_exact(p, data, arm, m)
                if "calpha" in p:
                    r["calpha"] = float(p["calpha"])
                for k, v in list(DIAG.items()):
                    r["diag." + "/".join(map(str, k))] = v
                DIAG.clear()
                r.update(arm=arm, seed=seed, split=split)
                results.append(r)
                print(json.dumps(r), flush=True)
    return results


def main(argv):
    steps = int(argv[1])
    seeds = [int(s) for s in argv[2].split(",")]
    n_test = int(argv[3])
    out_path = argv[4]
    arms = argv[5].split(",") if len(argv) > 5 else ["lm", "joint", "cont"]
    res = run(seeds, steps, n_test, arms)
    with open(out_path, "w", encoding="utf-8") as f:
        json.dump(res, f, indent=1)


if __name__ == "__main__":
    if len(sys.argv) < 5:
        sys.exit(__doc__)
    main(sys.argv)
