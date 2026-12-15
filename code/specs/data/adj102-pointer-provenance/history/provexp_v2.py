# ruff: noqa
# HISTORY: frozen copy of the v2 (adds cont, ood2, per-offset diagnostics) script, kept only so the numbers in
# results/ can be traced to the exact code that made them.  Not linted, not
# edited.  pointer_provenance.py reproduces these arms (see ../FINDINGS.md).
"""Tiny provenance-head transformer experiment (feasibility prototype).

Question: can a small transformer be trained so that, for every next token,
it also says WHERE that token comes from -- "generated" (template) or
"copied from context position j" -- and is that claim causally true?

Arms
  A  lm    : plain causal transformer, next-token loss only. Provenance is
             READ OFF its attention weights (argmax), the usual post-hoc way.
  B  joint : same transformer + a pointer "provenance head" over context
             positions plus a GEN slot, trained against gold provenance.
             The token is still emitted by the ordinary token head.
  C  copy  : B's weights, but copy-only decoding: if the provenance head says
             "copied from j", the emitted token IS context[j].

Faithfulness probe: change the character at the claimed source position and
see whether the output follows it; change an identical distractor occurrence
and check the output does NOT move.
"""

import json
import math
import sys
import time
from functools import partial

import jax
import jax.numpy as jnp
import numpy as np
import optax

# ---------------------------------------------------------------- data ----

CHARS = list("abcdefghijklmnopqrstuvwxyz0123456789=;?|(),.")
PAD, EOS = 0, 1
STOI = {c: i + 2 for i, c in enumerate(CHARS)}
ITOS = {i: c for c, i in STOI.items()}
V = len(CHARS) + 2
L = 80                      # context length
GEN = L                     # index of the "generated" slot in the pointer
KEYS = ["dose", "rate", "days", "age", "fee", "cap", "min", "max", "term",
        "limit", "code", "zone"]
VALCH = list("abcdefghijklmnopqrstuvwxyz0123456789")
KIND_GEN, KIND_KEY, KIND_VAL = 0, 1, 2


def make_example(rng, n_pairs, vmin, vmax, p_dup):
    keys = list(rng.choice(KEYS, n_pairs, replace=False))
    vals = ["".join(rng.choice(VALCH, rng.integers(vmin, vmax + 1)))
            for _ in keys]
    qi = int(rng.integers(n_pairs))
    oi = -1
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
    qpos = len(src) + 1
    prefix = src + query
    target = "row(" + keys[qi] + "," + vals[qi] + ")."
    seq = [STOI[c] for c in prefix + target] + [EOS]
    assert len(seq) <= L, len(seq)
    k, v = keys[qi], vals[qi]
    valid, kind, distr = [], [], []
    for i in range(len(target)):
        if 4 <= i < 4 + len(k):
            o = i - 4
            valid.append([key_pos[qi] + o, qpos + o])
            kind.append(KIND_KEY)
            distr.append(-1)
        elif 5 + len(k) <= i < 5 + len(k) + len(v):
            o = i - 5 - len(k)
            valid.append([val_pos[qi] + o])
            kind.append(KIND_VAL)
            distr.append(val_pos[oi] + o if oi >= 0 else -1)
        else:
            valid.append([GEN])
            kind.append(KIND_GEN)
            distr.append(-1)
    valid.append([GEN])               # EOS is generated
    kind.append(KIND_GEN)
    distr.append(-1)
    return dict(seq=seq, t0=len(prefix), valid=valid, kind=kind, distr=distr,
                prefix=prefix, target=target, dup=oi >= 0)


def make_batch(rng, n, split):
    if split == "ood":
        exs = [make_example(rng, 3, 5, 6, 0.5) for _ in range(n)]
    elif split == "ood2":
        exs = [make_example(rng, 3, 7, 8, 0.5) for _ in range(n)]
    else:
        exs = [make_example(rng, int(rng.integers(3, 6)), 2, 4, 0.5)
               for _ in range(n)]
    x = np.zeros((n, L), np.int32)
    y = np.zeros((n, L), np.int32)
    tm = np.zeros((n, L), np.float32)
    valid = np.zeros((n, L, L + 1), bool)
    kind = np.full((n, L), -1, np.int32)
    distr = np.full((n, L), -1, np.int32)
    # prevsrc[b, s]: source position the token AT s was copied from (-1 if
    # generated / not in the target). Gold during training; the model's own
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
                prevsrc[b, t + 1] = vs[0]
            if e["kind"][i] == KIND_VAL:
                voff[b, t] = o
                o += 1
    return dict(x=x, y=y, tm=tm, valid=valid, kind=kind, distr=distr,
                prevsrc=prevsrc, voff=voff, exs=exs)


# --------------------------------------------------------------- model ----

D, NL, NH, DP = 64, 2, 4, 64
DH = D // NH


def init(key, cont=False):
    ks = iter(jax.random.split(key, 64))

    def n(shape):
        return jax.random.normal(next(ks), shape) * 0.02

    one, zero = jnp.ones(D), jnp.zeros(D)
    p = dict(tok=n((V, D)), pos=n((L, D)), lnf=(one, zero), out=n((D, V)),
             pq=n((D, DP)), pk=n((D, DP)), gen=n((DP,)), layers=[])
    if cont:
        # span continuation ("selective read"): embedding of the char that
        # would come NEXT in the span being copied, and a learned bias
        # toward pointing at that next position. Both are length-agnostic.
        p.update(cemb=n((V, D)), cnone=n((D,)), calpha=jnp.zeros(()))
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


def forward(p, x, prevsrc, cont=False):
    B, T = x.shape
    h = p["tok"][x] + p["pos"][:T]
    causal = jnp.tril(jnp.ones((T, T), bool))
    if cont:
        has = prevsrc >= 0
        nxt_pos = jnp.clip(prevsrc + 1, 0, T - 1)
        nxt_tok = jnp.take_along_axis(x, nxt_pos, 1)
        h = h + jnp.where(has[..., None], p["cemb"][nxt_tok], p["cnone"])
    atts = []
    for lp in p["layers"]:
        a = ln(h, *lp["ln1"])
        q, k, v = jnp.split(a @ lp["qkv"], 3, -1)
        sh = lambda z: z.reshape(B, T, NH, DH).transpose(0, 2, 1, 3)
        q, k, v = sh(q), sh(k), sh(v)
        s = q @ k.transpose(0, 1, 3, 2) / math.sqrt(DH)
        w = jax.nn.softmax(jnp.where(causal, s, -1e9), -1)
        atts.append(w)
        h = h + (w @ v).transpose(0, 2, 1, 3).reshape(B, T, D) @ lp["o"]
        a = ln(h, *lp["ln2"])
        h = h + jax.nn.gelu(a @ lp["w1"] + lp["b1"]) @ lp["w2"] + lp["b2"]
    h = ln(h, *p["lnf"])
    logits = h @ p["out"]
    q, k = h @ p["pq"], h @ p["pk"]
    ps = q @ k.transpose(0, 2, 1) / math.sqrt(DP)
    if cont:
        nxt = (jnp.arange(T)[None, None, :] == nxt_pos[..., None]) & has[..., None]
        ps = ps + p["calpha"] * nxt
    ps = jnp.where(causal, ps, -1e9)
    g = (q @ p["gen"])[..., None] / math.sqrt(DP)
    plog = jnp.concatenate([ps, g], -1)               # (B, T, T+1)
    return logits, plog, jnp.stack(atts, 1)           # atts (B,NL,NH,T,T)


def loss_fn(p, x, y, tm, valid, prevsrc, use_prov, cont):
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
    use_prov = arm != "lm"
    cont = arm == "cont"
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
        b = make_batch(rng, bs, "train")
        p, st, l = step(p, st, b["x"], b["y"], b["tm"], b["valid"],
                        b["prevsrc"])
        if i % 1000 == 0 or i == steps - 1:
            print(f"[{arm} s{seed}] step {i} loss {float(l):.4f} "
                  f"({time.time() - t:.0f}s)", file=log, flush=True)
    return p


# ---------------------------------------------------------- evaluation ----

fwd = jax.jit(forward, static_argnums=3)
ARM_MODES = {"lm": ["lm"], "joint": ["joint", "copy"], "cont": ["joint", "copy"]}


def run_model(p, arm, x, prevsrc):
    return map(np.asarray, fwd(p, x, prevsrc, arm == "cont"))


def emit(logits, plog, x, mode):
    """Next token at every position under a decoding mode."""
    tok = logits.argmax(-1)
    if mode != "copy":
        return tok
    ptr = plog.argmax(-1)
    copied = np.take_along_axis(x, np.minimum(ptr, L - 1), 1)
    return np.where(ptr == GEN, tok, copied)


def evaluate(p, data, arm):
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
        for o in range(8):
            sel = vals & (voff == o)
            if sel.any():
                r[f"{m}.value_char_acc_off{o}"] = float((e == y)[sel].mean())
    def hit(src):                       # src: (B, L) claimed positions
        return np.take_along_axis(valid, src[..., None], 2)[..., 0]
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
    output follow? Then corrupt the distractor copy; does it stay put?"""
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
        ok = j < L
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


def greedy_exact(p, data, arm, mode):
    """Free-running decode. prevsrc comes from the model's OWN pointer
    choices, never from gold, so the continuation input cannot leak."""
    exs = data["exs"]
    n = len(exs)
    x = np.zeros((n, L), np.int32)
    ps = np.full((n, L), -1, np.int32)
    cur = np.array([len(e["prefix"]) - 1 for e in exs])
    for b, e in enumerate(exs):
        x[b, :len(e["prefix"])] = [STOI[c] for c in e["prefix"]]
    done = np.zeros(n, bool)
    rows = np.arange(n)
    for _ in range(24):
        logits, plog, _ = run_model(p, arm, x, ps)
        e = emit(logits, plog, x, mode)[rows, cur]
        ptr = plog.argmax(-1)[rows, cur]
        nxt = np.minimum(cur + 1, L - 1)
        w = ~done & (cur + 1 < L)
        x[rows[w], nxt[w]] = e[w]
        ps[rows[w], nxt[w]] = np.where(ptr[w] == GEN, -1, ptr[w])
        done |= (e == EOS) | (cur + 1 >= L - 1)
        cur = np.where(done, cur, nxt)
    good = 0
    for b, ex in enumerate(exs):
        want = [STOI[c] for c in ex["target"]] + [EOS]
        s = len(ex["prefix"])
        good += list(x[b, s:s + len(want)]) == want
    return good / n


def run(seeds, steps, n_test, arms):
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
                if arm == "cont":
                    r["calpha"] = float(p["calpha"])
                r.update(arm=arm, seed=seed, split=split)
                results.append(r)
                print(json.dumps(r), flush=True)
    return results


if __name__ == "__main__":
    steps = int(sys.argv[1])
    seeds = [int(s) for s in sys.argv[2].split(",")]
    n_test = int(sys.argv[3])
    arms = sys.argv[5].split(",") if len(sys.argv) > 5 else ["lm", "joint", "cont"]
    res = run(seeds, steps, n_test, arms)
    with open(sys.argv[4], "w") as f:
        json.dump(res, f, indent=1)
