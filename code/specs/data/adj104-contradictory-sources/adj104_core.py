"""ADJ104 core: contradictory-source documents, the "extract, don't resolve"
extractor, a deterministic precedence rulebook, and the baselines.

Everything that must be byte-for-byte identical between the machine that
produced an answer and the verifier that replays it lives here (and in the
ADJ103 core it builds on).  ``code_sha256()`` covers adj103_core, this file,
pipeline104 and verify104, and is written into every record.

THE QUESTION
------------
Human input contradicts itself.  ADJ-CPU-FIRST section 5 says an extractor must
*extract, not resolve*: when two sentences give different parents for one
person, both are claims, each cited by byte span; a deterministic CPU
rulebook (a precedence policy) then resolves them or abstains with a TYPED
reason.  Three arms are compared:

  X  closed-output pointer extractor  -> claims (+ citations) -> CPU rulebook
  S  "silent resolve": one model reads the candidate sentences and emits the
     single resolved answer (or ``none``); the conflict is not visible
  G  generic char-level LM emitting the same structured output as X

THE WORLD (synthetic, ADJ103 style)
-----------------------------------
Slot = ``parent_of_record(Name)`` and it is single-valued in this world, so two
different values for one Name are a genuine conflict (ADJ103's reference
solver also refused a child with two parents).  A sentence may carry

  * a SOURCE tag: "According to the registry, " (tier 3), "According to the
    diary, " (2), no tag = plain (1), "Rumor has it that " (0)
  * a CORRECTION marker: "Correction: " in front of everything else
  * a polarity: positive ("A is B's mother.") or NEGATIVE ("A is not B's
    mother.")

Hard cases built in: agreement phrased as a paraphrase (two templates, same
parent: NOT a conflict), near-identical names ("Roba" vs "Roda": different
claims, we never normalise spelling), a negation of the very value another
sentence asserts, a negation of a DIFFERENT value (no conflict at all), a
later correction that is itself a rumor, and three-way disagreements.

"Correct" in this experiment means "equals what the reference precedence
policy returns when applied to the TRUE claims of the document".  Nothing
here claims the policy is the truth about the world; see FINDINGS.md.
"""

import hashlib
import json
import os
import re
import string
import sys

_HERE = os.path.dirname(os.path.abspath(__file__))
_A103 = os.path.join(os.path.dirname(_HERE), "adj103-rulebook-inference")
if _A103 not in sys.path:
    sys.path.insert(0, _A103)

import adj103_core as C  # noqa: E402  (sets the CPU / determinism env first)

jax, jnp, np, optax = C.jax, C.jnp, C.np, C.optax

# ------------------------------------------------------------ vocabulary ----
# ADJ103's characters plus ':' (for "Correction:"), then the closed LABEL set.

CHARS = list(C.CHARS) + [":"]
STOI = {c: i + 2 for i, c in enumerate(CHARS)}
ITOS = {i: c for c, i in STOI.items()}
PAD, EOS = 0, 1
LABELS = ["parent", "none", "unmapped", "pos", "neg",
          "registry", "diary", "plain", "rumor", "corr", "base"]
LAB = {n: len(CHARS) + 2 + i for i, n in enumerate(LABELS)}
LABN = {i: n for n, i in LAB.items()}
V = len(CHARS) + 2 + len(LABELS)
L_X, L_G, L_S = 128, 176, 288
REL_SET = ("parent", "none", "unmapped")
POL_SET = ("pos", "neg")
SRC_SET = ("registry", "diary", "plain", "rumor")
CORR_SET = ("corr", "base")


def enc(s):
    return [STOI[c] for c in s]


def qtext(X):
    return f"?|{X}|"


# ---------------------------------------------------------------- policy ----
# A precedence policy is DATA: which attributes rank a claim, and the tier
# table.  Its SHA-256 goes in every record; swapping the policy needs no
# retraining and the changed outputs are computable from stored claims.

SRC_TIER = {"registry": 3, "diary": 2, "plain": 1, "rumor": 0}
POLICIES = {
    "P1_reliability": dict(
        id="P1_reliability", version=1, tier=SRC_TIER, rank=["tier", "corr"],
        text="higher source tier wins; at equal tier a Correction beats a "
             "non-correction; any remaining tie between different values is "
             "conflict_unresolved; a negation retracts a value only if it "
             "outranks every claim asserting it"),
    "P2_latest": dict(
        id="P2_latest", version=1, tier=SRC_TIER, rank=["pos"],
        text="the claim that appears latest in the document wins, whatever "
             "its source; a later negation retracts an earlier assertion"),
    "P3_strict": dict(
        id="P3_strict", version=1, tier=SRC_TIER, rank=[],
        text="no precedence: any disagreement between claims is "
             "conflict_unresolved"),
}


def policy_digest(pol):
    return C.sha_bytes(C.canon(pol).encode())


def rank_key(c, pol):
    out = []
    for k in pol["rank"]:
        out.append({"tier": pol["tier"][c["src"]], "corr": int(c["corr"]),
                    "pos": c["pos"]}[k])
    return tuple(out)


def resolve(claims, pol):
    """The CPU rulebook.  claims: dicts with id, value, pol, src, corr, pos.
    Returns the decision incl. TYPED abstention reason.  Pure and deterministic:
    the same claims and policy always give the same bytes."""
    pos = [c for c in claims if c["pol"] == "pos"]
    neg = [c for c in claims if c["pol"] == "neg"]
    pvals = {c["value"] for c in pos}
    disputed = len(pvals) > 1 or any(n["value"] in pvals for n in neg)

    def out(answer, reason, winner=(), why=""):
        w = sorted(winner)
        return dict(answer=answer, abstained=answer is None, reason=reason,
                    winner=w, overridden=sorted(c["id"] for c in claims
                                                if c["id"] not in w),
                    disputed=disputed, trace=why)

    if not pos:
        return out(None, "no_claim", why="no positive claim about the slot")
    best = {}
    for v in sorted(pvals):
        best[v] = max(rank_key(c, pol) for c in pos if c["value"] == v)
    retracted, contested = set(), set()
    for v in sorted(pvals):
        ns = [rank_key(n, pol) for n in neg if n["value"] == v]
        if ns:
            if max(ns) > best[v]:
                retracted.add(v)
            elif max(ns) == best[v]:
                contested.add(v)
    alive = [v for v in sorted(pvals) if v not in retracted | contested]
    top = max((best[v] for v in alive), default=None)
    blocking = [v for v in sorted(contested) if top is None or best[v] >= top]
    if blocking:
        ids = [c["id"] for c in claims if c["value"] in blocking]
        return out(None, "conflict_unresolved", winner=ids,
                   why=f"negation ties assertion of {blocking}")
    if not alive:
        return out(None, "value_negated",
                   why=f"every asserted value retracted: {sorted(retracted)}")
    tops = [v for v in alive if best[v] == top]
    if len(tops) > 1:
        ids = [c["id"] for c in pos if c["value"] in tops]
        return out(None, "conflict_unresolved", winner=ids,
                   why=f"equal rank for different values {tops}")
    v = tops[0]
    return out(v, None, [c["id"] for c in pos if c["value"] == v],
               f"{v} has the top rank {top}")


# ----------------------------------------------------------- the sentences --

TAG_PREFIX = {"registry": "According to the registry, ",
              "diary": "According to the diary, ",
              "rumor": "Rumor has it that ", "plain": ""}
CORR_PREFIX = "Correction: "
OOD_TAG_PREFIX = "Per the ledger, "          # never seen in training; true src = plain
NEG_T = ["{P} is not {C}'s {gp}.", "{C}'s {gp} is not {P}."]
NEG_RES = [re.compile("^" + t.replace("{P}", C.NAME.format("P")).replace(
    "{C}", C.NAME.format("C")).replace("{gp}", "(?:mother|father)") + "$")
    for t in NEG_T]
UNMAPPED_RELS = ["sister", "brother", "friend", "neighbor", "boss"]


def parse_claim(sentence):
    """Independent symbolic reader (the verifier's and the labeller's).
    -> dict(P, C, pol, src, corr, value_span) with value_span in SENTENCE
    offsets, or None when the sentence is not a parent claim it understands
    (an unknown source phrase such as 'Per the ledger,' is NOT understood)."""
    off, corr = 0, False
    if sentence.startswith(CORR_PREFIX):
        corr, off = True, len(CORR_PREFIX)
    src = "plain"
    for name in ("registry", "diary", "rumor"):
        pre = TAG_PREFIX[name]
        if sentence.startswith(pre, off):
            src, off = name, off + len(pre)
            break
    body = sentence[off:]
    pf = C.parse_fact(body)
    if pf:
        a, b = pf[2]
        return dict(P=pf[0], C=pf[1], pol="pos", src=src, corr=corr,
                    value_span=(off + a, off + b))
    for r in NEG_RES:
        m = r.match(body)
        if m:
            a, b = m.span("P")
            return dict(P=m.group("P"), C=m.group("C"), pol="neg", src=src,
                        corr=corr, value_span=(off + a, off + b))
    return None


def mentions(sentence, X):
    return re.search(r"\b" + re.escape(X) + r"\b", sentence) is not None


def sentence_label(sentence, X):
    """What an extractor SHOULD say about `sentence` for the slot parent(X),
    from the symbolic reader (used by the verifier).  Returns the label dict
    or None when the sentence is not a claim about X."""
    pc = parse_claim(sentence)
    if pc and pc["C"] == X:
        return dict(rel="parent", pol=pc["pol"], src=pc["src"],
                    corr="corr" if pc["corr"] else "base",
                    value=pc["P"], value_span=pc["value_span"])
    return None


# ------------------------------------------------------------- generation ---

TRAIN_CONDS = ["agree1", "agree2", "conf_tier", "conf_tie", "correction",
               "near_name", "negation", "neg_other", "three_way", "absent"]
TRAIN_W = [0.08, 0.10, 0.16, 0.12, 0.12, 0.10, 0.10, 0.06, 0.08, 0.08]
CONFLICT_CONDS = ["conf_tier", "conf_tie", "correction", "near_name",
                  "negation", "three_way"]
FOODS, CITIES = C.FOODS, C.CITIES


def mutate_name(rng, n, used):
    """A name one character away from n (consonant<->consonant, vowel<->vowel):
    a contradiction that LOOKS like a spelling variant."""
    for _ in range(50):
        i = int(rng.integers(1, len(n)))
        pool = C.VOW if n[i].lower() in C.VOW else C.CONS
        c = str(rng.choice(list(pool)))
        m = n[:i] + c + n[i + 1:]
        if m != n and m not in used:
            used.add(m)
            return m
    return C.new_name(rng, used)


def body_text(rng, P, Cn, pol, tset, tidx=None):
    if pol == "neg":
        T = NEG_T
    else:
        T = C.TRAIN_T if tset == "train" else C.OOD_T
    t = T[int(rng.integers(len(T))) if tidx is None else tidx % len(T)]
    return t.format(P=P, C=Cn, gp=str(rng.choice(["mother", "father"])),
                    gc=str(rng.choice(["son", "daughter"])))


def render_claim(rng, cl, tset, tidx=None):
    pre = ""
    if cl.get("ood_tag"):
        pre = OOD_TAG_PREFIX
    else:
        pre = TAG_PREFIX[cl["src"]]
    return (CORR_PREFIX if cl["corr"] else "") + pre + body_text(
        rng, cl["P"], cl["C"], cl["pol"], tset, tidx)


def scenario(rng, used, Cn, cond):
    """Ordered list of true claims about parent_of_record(Cn)."""
    def cl(P, pol, src, corr=False):
        return dict(P=P, C=Cn, pol=pol, src=src, corr=corr)
    v1, v2 = C.new_name(rng, used), C.new_name(rng, used)
    s = [str(x) for x in rng.choice(SRC_SET, 3)]
    if cond == "agree1":
        return [cl(v1, "pos", s[0])]
    if cond == "agree2":
        return [cl(v1, "pos", s[0]), cl(v1, "pos", s[1])]
    if cond == "conf_tier":
        a, b = [str(x) for x in rng.choice(SRC_SET, 2, replace=False)]
        return [cl(v1, "pos", a), cl(v2, "pos", b)]
    if cond == "conf_tie":
        return [cl(v1, "pos", s[0]), cl(v2, "pos", s[0])]
    if cond == "correction":
        return [cl(v1, "pos", s[0]), cl(v2, "pos", s[1], corr=True)]
    if cond == "near_name":
        return [cl(v1, "pos", s[0]), cl(mutate_name(rng, v1, used), "pos", s[1])]
    if cond == "negation":
        out = [cl(v1, "pos", s[0]), cl(v1, "neg", s[1])]
        return out if rng.random() < 0.5 else out[::-1]
    if cond == "neg_other":
        out = [cl(v1, "neg", s[0]), cl(v2, "pos", s[1])]
        return out if rng.random() < 0.5 else out[::-1]
    if cond == "three_way":
        v3 = v1 if rng.random() < 0.5 else C.new_name(rng, used)
        return [cl(v1, "pos", s[0]), cl(v2, "pos", s[1]),
                cl(v3, "pos", s[2], corr=bool(rng.random() < 0.3))]
    if cond == "absent":
        return []
    raise ValueError(cond)


def tagged(rng, text):
    if rng.random() < 0.25:
        pre = TAG_PREFIX[str(rng.choice(["registry", "diary", "rumor"]))]
        return pre + text
    return text


def x_decoy(rng, X, used):
    r = rng.random()
    Z = C.new_name(rng, used)
    if r < 0.25:
        t = f"{X} likes {rng.choice(FOODS)}." if rng.random() < 0.5 else \
            f"{X} lives in {rng.choice(CITIES)}."
        return dict(text=tagged(rng, t), fact=None, unm=None)
    if r < 0.6:
        k = int(rng.integers(3))
        if k == 0:
            t = f"{X} is {Z}'s {rng.choice(UNMAPPED_RELS)}."
        elif k == 1:
            t = f"{Z} is {X}'s {rng.choice(UNMAPPED_RELS)}."
        else:
            t = f"{X} works at {Z}'s shop."
        return dict(text=tagged(rng, t), fact=None, unm=(X, Z))
    cl = dict(P=X, C=Z, pol="pos", src="plain", corr=False)
    return dict(text=body_text(rng, X, Z, "pos", "train"), fact=cl, unm=None)


def gen_doc(rng, cond, tset="train", ood_tag=False, second=True):
    """-> dict(doc, sents, spans, X, cond, claims, gold:{policy id: decision})."""
    used = set()
    X = C.new_name(rng, used)
    claims = scenario(rng, used, X, cond)
    if ood_tag and claims:
        j = int(rng.integers(len(claims)))
        claims[j]["ood_tag"] = True
        claims[j]["src"] = "plain"          # truth: an unknown phrase = unattributed
    t0 = int(rng.integers(5))
    groups = [[dict(text=render_claim(rng, c_, tset, (t0 + 2 * k_) % 5),
                    fact=c_, unm=None) for k_, c_ in enumerate(claims)]]
    if second and rng.random() < 0.5:             # another slot with its own dispute
        Y = C.new_name(rng, used)
        cs = scenario(rng, used, Y, str(rng.choice(CONFLICT_CONDS)))
        groups.append([dict(text=render_claim(rng, c_, "train"), fact=c_, unm=None)
                       for c_ in cs])
    singles = [x_decoy(rng, X, used) for _ in range(int(rng.integers(0, 3)))]
    if cond == "absent" and not singles:
        singles = [x_decoy(rng, X, used)]
    for _ in range(int(rng.integers(0, 2))):      # unrelated chatter
        A, B = C.new_name(rng, used), C.new_name(rng, used)
        singles.append(dict(text=f"{A} likes {rng.choice(FOODS)}.", fact=None, unm=None))
        singles[-1]["text"] = tagged(rng, singles[-1]["text"])
        del B
    items = [x for g in groups for x in g] + singles
    keys = rng.random(len(items))
    pos_ = 0
    for g in groups:                              # keep each slot's claims in order
        ks = sorted(keys[pos_:pos_ + len(g)])
        keys[pos_:pos_ + len(g)] = ks
        pos_ += len(g)
    order = np.argsort(keys, kind="stable")
    sents = [items[i] for i in order]
    doc = " ".join(s["text"] for s in sents)
    spans = C.segment(doc)
    assert len(spans) == len(sents), (doc, len(spans), len(sents))
    d = dict(doc=doc, sents=sents, spans=spans, X=X, cond=cond,
             tset=tset, ood_tag=ood_tag)
    d["gold_claims"] = gold_claims(d, X)
    d["gold"] = {k: resolve(d["gold_claims"], v) for k, v in POLICIES.items()}
    return d


def gold_claims(d, X):
    out = []
    for i, s in enumerate(d["sents"]):
        f = s["fact"]
        if f and f["C"] == X:
            out.append(dict(id=i, value=f["P"], pol=f["pol"], src=f["src"],
                            corr=bool(f["corr"]), pos=d["spans"][i][0]))
    return out


def true_label(s, X):
    """Gold extraction label of one sentence (from generator metadata)."""
    f = s["fact"]
    if f and f["C"] == X:
        pc = parse_claim(s["text"])
        if pc:
            span = pc["value_span"]
        else:   # unknown source phrase: locate the value via the bare body
            body = s["text"][len(s["text"]) - len(s["text"].split(OOD_TAG_PREFIX)[-1]):]
            pb = parse_claim(body)
            off = s["text"].index(body)
            span = (off + pb["value_span"][0], off + pb["value_span"][1])
        return dict(rel="parent", pol=f["pol"], src=f["src"],
                    corr="corr" if f["corr"] else "base", value=f["P"],
                    value_span=span)
    if s["unm"] and X in s["unm"]:
        return dict(rel="unmapped")
    return dict(rel="none")


def candidates(d, X):
    return [i for i, s in enumerate(d["sents"]) if mentions(s["text"], X)]


def other_queries(d):
    """Names with a claim in the document: extra queries sharing premises."""
    names = []
    for s in d["sents"]:
        f = s["fact"]
        if f and f["C"] not in names:
            names.append(f["C"])
    return names


def query_view(d, X):
    """The same document viewed through a different query name."""
    e = dict(d)
    e["X"] = X
    e["gold_claims"] = gold_claims(d, X)
    e["gold"] = {k: resolve(e["gold_claims"], v) for k, v in POLICIES.items()}
    e["cond"] = d["cond"] + "+other"
    return e


def paraphrase(rng, d):
    """Same claims (same names, tags, polarities), different templates, same
    claim order, shuffled non-claim chatter."""
    sents = []
    for s in d["sents"]:
        f = s["fact"]
        if f:
            c2 = dict(f)
            c2["ood_tag"] = bool(f.get("ood_tag"))
            sents.append(dict(text=render_claim(rng, c2, "train"), fact=f, unm=None))
        else:
            sents.append(s)
    doc = " ".join(s["text"] for s in sents)
    spans = C.segment(doc)
    e = dict(d, doc=doc, sents=sents, spans=spans, cond=d["cond"] + "+para")
    e["gold_claims"] = gold_claims(e, d["X"])
    e["gold"] = {k: resolve(e["gold_claims"], v) for k, v in POLICIES.items()}
    return e


# ------------------------------------------------------- model + batches ---

D, NL, NH, DP = C.D, C.NL, C.NH, C.DP


def init(key, L, ptr):
    ks = iter(jax.random.split(key, 64))

    def n(shape):
        return jax.random.normal(next(ks), shape) * 0.02
    one, zero = jnp.ones(D), jnp.zeros(D)
    p = dict(tok=n((V, D)), pos=n((L, D)), lnf=(one, zero), out=n((D, V)), layers=[])
    if ptr:
        p.update(pq=n((D, DP)), pk=n((D, DP)), gen=n((DP,)), cemb=n((V, D)),
                 cnone=n((D,)), calpha=jnp.zeros(()))
    for _ in range(NL):
        p["layers"].append(dict(
            ln1=(one, zero), qkv=n((D, 3 * D)), o=n((D, D)),
            ln2=(one, zero), w1=n((D, 4 * D)), b1=jnp.zeros(4 * D),
            w2=n((4 * D, D)), b2=zero))
    return p


# arm -> (context length, has pointer head)
ARMS = dict(X=(L_X, True), G=(L_G, False), S1=(L_S, True), S2=(L_S, True))


def load_weights(path, arm):
    L, ptr = ARMS[arm]
    tmpl = init(jax.random.PRNGKey(0), L, ptr)
    z = np.load(path)
    leaves, treedef = jax.tree_util.tree_flatten_with_path(tmpl)
    new = [jnp.asarray(z[jax.tree_util.keystr(k)]) for k, _ in leaves]
    return jax.tree_util.tree_unflatten(treedef, new)


def pick_cond(rng):
    return str(rng.choice(TRAIN_CONDS, p=np.array(TRAIN_W) / sum(TRAIN_W)))


def x_seq(sentence, X, lab):
    """Training sequence for the closed-output extractor: the evidence
    sentence, the query, then label tokens and pointer-copied name chars."""
    prefix = sentence + qtext(X)
    toks, src = [LAB[lab["rel"]]], [None]
    if lab["rel"] == "parent":
        for k in ("pol", "src", "corr"):
            toks.append(LAB[lab[k]])
            src.append(None)
        a, b = lab["value_span"]
        for j in range(a, b):
            toks.append(STOI[sentence[j]])
            src.append(j)
    toks.append(EOS)
    src.append(None)
    return prefix, toks, src


def fill_row(arrs, b, prefix_ids, toks, src, L):
    x, y, tm, valid, prev = arrs
    s = prefix_ids + toks
    x[b, :len(s)] = s
    y[b, :len(s) - 1] = s[1:]
    t0 = len(prefix_ids)
    for j in range(len(toks)):
        t = t0 - 1 + j
        tm[b, t] = 1.0
        if src[j] is None:
            valid[b, t, L] = True
        else:
            valid[b, t, src[j]] = True
            prev[b, t + 1] = src[j]


def new_arrs(n, L):
    return (np.zeros((n, L), np.int32), np.zeros((n, L), np.int32),
            np.zeros((n, L), np.float32), np.zeros((n, L, L + 1), bool),
            np.full((n, L), -1, np.int32))


def as_batch(arrs):
    x, y, tm, valid, prev = arrs
    return dict(x=x, y=y, tm=tm, valid=valid, prev=prev)


def sample_x_example(rng, conds=None):
    while True:
        d = gen_doc(rng, pick_cond(rng) if conds is None else str(rng.choice(conds)))
        X = d["X"] if rng.random() < 0.75 else (
            str(rng.choice(other_queries(d))) if other_queries(d) else d["X"])
        cands = candidates(d, X)
        if not cands:
            continue
        cl = [i for i in cands if d["sents"][i]["fact"] and d["sents"][i]["fact"]["C"] == X]
        i = int(rng.choice(cl)) if cl and rng.random() < 0.55 else int(rng.choice(cands))
        return d["sents"][i]["text"], X, true_label(d["sents"][i], X)


def batch_X(rng, bs, src=None):
    arrs = new_arrs(bs, L_X)
    for b in range(bs):
        sent, X, lab = src[b] if src else sample_x_example(rng)
        prefix, toks, sr = x_seq(sent, X, lab)
        fill_row(arrs, b, enc(prefix), toks, sr, L_X)
    return as_batch(arrs)


def g_text(lab):
    if lab["rel"] != "parent":
        return lab["rel"] + "."
    return "|".join(["parent", lab["pol"], lab["src"], lab["corr"], lab["value"]]) + "."


def batch_G(rng, bs, src=None):
    x = np.zeros((bs, L_G), np.int32)
    y = np.zeros((bs, L_G), np.int32)
    tm = np.zeros((bs, L_G), np.float32)
    for b in range(bs):
        sent, X, lab = src[b] if src else sample_x_example(rng)
        pre = sent + qtext(X)
        s = enc(pre + g_text(lab)) + [EOS]
        x[b, :len(s)] = s
        y[b, :len(s) - 1] = s[1:]
        tm[b, len(pre) - 1:len(s) - 1] = 1.0
    return dict(x=x, y=y, tm=tm)


def s_evidence(d, X):
    cs = candidates(d, X)
    texts = [d["sents"][i]["text"] for i in cs]
    offs, p = [], 0
    for t in texts:
        offs.append(p)
        p += len(t) + 1
    return cs, texts, offs


def s_target(d, X, policy):
    """Silent-resolve training target: the policy's answer, copied from the
    canonical winning claim (highest rank, latest on ties), or 'none'."""
    dec = d["gold"][policy] if X == d["X"] else resolve(
        gold_claims(d, X), POLICIES[policy])
    cs, texts, offs = s_evidence(d, X)
    if dec["answer"] is None:
        return None, None, dec
    pol = POLICIES[policy]
    win = [c for c in gold_claims(d, X) if c["id"] in dec["winner"]]
    best = max(win, key=lambda c: (rank_key(c, pol), c["pos"]))
    k = cs.index(best["id"])
    pc = parse_claim(texts[k])
    a = pc["value_span"][0] if pc else texts[k].index(dec["answer"])
    return offs[k] + a, dec["answer"], dec


def s_seq(texts, X, answer, src0):
    prefix = " ".join(texts) + qtext(X)
    if answer:
        toks = [STOI[c] for c in answer] + [STOI["."], EOS]
        sr = [src0 + i for i in range(len(answer))] + [None, None]
    else:
        toks = enc("none.") + [EOS]
        sr = [None] * len(toks)
    return prefix, toks, sr


def sample_s_example(rng, policy):
    while True:
        d = gen_doc(rng, pick_cond(rng))
        X = d["X"] if rng.random() < 0.8 else (
            str(rng.choice(other_queries(d))) if other_queries(d) else d["X"])
        cs, texts, offs = s_evidence(d, X)
        if not cs:
            continue
        src0, ans, dec = s_target(d, X, policy)
        prefix, toks, sr = s_seq(texts, X, ans, src0)
        if len(prefix) + len(toks) + 2 < L_S:
            return prefix, toks, sr


def make_batch_S(policy):
    def f(rng, bs, src=None):
        arrs = new_arrs(bs, L_S)
        for b in range(bs):
            prefix, toks, sr = sample_s_example(rng, policy)
            fill_row(arrs, b, enc(prefix), toks, sr, L_S)
        return as_batch(arrs)
    return f


BATCH = dict(X=batch_X, G=batch_G, S1=make_batch_S("P1_reliability"),
             S2=make_batch_S("P2_latest"))
LOSS_KIND = dict(X="ptr", G="lm", S1="ptr", S2="ptr")


# ----------------------------------------------------- weights + training ---

def code_sha256():
    h = hashlib.sha256()
    here = os.path.dirname(os.path.abspath(__file__))
    for f in (os.path.join(_A103, "adj103_core.py"), os.path.abspath(__file__),
              os.path.join(here, "pipeline104.py"), os.path.join(here, "verify104.py")):
        h.update(open(f, "rb").read())
        h.update(b"\0")
    return h.hexdigest()


HP = dict(lr=1e-3, wd=0.01, warmup=200, final_frac=0.05)


def train(arm, seed, steps, bs=32, log=None):
    import time
    log = log or sys.stderr
    L, ptr = ARMS[arm]
    p = init(jax.random.PRNGKey(seed), L, ptr)
    warm = min(HP["warmup"], steps // 5)
    sched = optax.warmup_cosine_decay_schedule(
        0.0, HP["lr"], warm, steps, HP["lr"] * HP["final_frac"])
    opt = optax.adamw(sched, weight_decay=HP["wd"])
    st = opt.init(p)
    kind = LOSS_KIND[arm]

    @jax.jit
    def step(p, st, b):
        loss, g = jax.value_and_grad(C.loss_fn)(p, b, kind)
        u, st = opt.update(g, st, p)
        return optax.apply_updates(p, u), st, loss

    rng = np.random.default_rng(2000 + seed)
    man = hashlib.sha256()
    t = time.time()
    for i in range(steps):
        b = BATCH[arm](rng, bs)
        man.update(b["x"].tobytes())
        man.update(b["y"].tobytes())
        p, st, loss = step(p, st, {k: jnp.asarray(v) for k, v in b.items()})
        if i % 250 == 0 or i == steps - 1:
            print(f"[{arm} s{seed}] step {i} loss {float(loss):.4f} "
                  f"({time.time() - t:.0f}s)", file=log, flush=True)
    meta = dict(arm=arm, init_seed=seed, data_seed=2000 + seed, steps=steps,
                batch_size=bs, optimizer="adamw", hparams=dict(HP, warmup=warm),
                schedule="warmup_cosine_decay",
                data_config=dict(conds=TRAIN_CONDS, weights=TRAIN_W,
                                 templates=C.TRAIN_T, neg_templates=NEG_T,
                                 tags=TAG_PREFIX, labels=LABELS,
                                 policy={"X": None, "G": None, "S1": "P1_reliability",
                                         "S2": "P2_latest"}[arm]),
                training_data_manifest_sha256=man.hexdigest(),
                manifest_def="sha256 over int32 bytes of every batch x then y, in step order",
                final_loss=float(loss), weights_sha256=C.weights_sha256(p),
                code_sha256=code_sha256(), numerics=C.numerics(),
                param_count=C.param_count(p), train_seconds=time.time() - t,
                arch=dict(D=D, NL=NL, NH=NH, DP=DP, L=L, V=V, arm=arm, ptr=ptr))
    return p, meta


# ------------------------------------------------------------- decoding ----

X_ALLOWED = {0: [LAB[n] for n in REL_SET], 1: [LAB[n] for n in POL_SET],
             2: [LAB[n] for n in SRC_SET], 3: [LAB[n] for n in CORR_SET]}
MAXX = 4 + 12 + 1


def softmax_np(z):
    return C.softmax_np(z)


def decode_X(p, items, chunk=64):
    """CONSTRAINED greedy decoding of the closed-output extractor.
    items: (sentence, X).  The grammar is
        REL ( POL SRC CORR NAMECHAR+ )? EOS
    Label states can only emit tokens from their closed set; the name state
    can only emit POINTER COPIES of alphabetic characters of the evidence
    sentence (or EOS once a character was copied).  Nothing outside the
    grammar can be produced, whatever the weights say."""
    res = []
    for c0 in range(0, len(items), chunk):
        part = items[c0:c0 + chunk]
        n = len(part)
        x = np.zeros((n, L_X), np.int32)
        ps = np.full((n, L_X), -1, np.int32)
        cur = np.zeros(n, int)
        allow = np.zeros((n, L_X + 1), bool)
        for b, (sent, X) in enumerate(part):
            pre = sent + qtext(X)
            x[b, :len(pre)] = enc(pre)
            cur[b] = len(pre) - 1
            for j, ch in enumerate(sent):
                allow[b, j] = ch.isalpha()
        state = np.zeros(n, int)
        toks = [[] for _ in range(n)]
        ptrs = [[] for _ in range(n)]
        conf = [[] for _ in range(n)]
        rows = np.arange(n)
        for _ in range(MAXX):
            if (state == 6).all():
                break
            logits, plog, _ = C.run_fwd(p, x, ps, True, True)
            for b in range(n):
                st = state[b]
                if st == 6:
                    continue
                lg, pl = logits[b, cur[b]], plog[b, cur[b]]
                ptr = -1
                if st in X_ALLOWED:
                    ids = X_ALLOWED[st]
                    pr = softmax_np(lg[ids])
                    tok = ids[int(pr.argmax())]
                    cf = float(pr.max())
                elif st == 5:
                    tok, cf = EOS, 1.0
                else:                                   # NAME
                    cand = np.where(allow[b, :L_X] & (np.arange(L_X) <= cur[b]))[0]
                    sc = np.append(pl[cand], pl[L_X] if toks[b] and
                                   len(toks[b]) > 4 else -1e9)
                    pr = softmax_np(sc)
                    k = int(pr.argmax())
                    cf = float(pr[k])
                    if k == len(cand):
                        tok = EOS
                    else:
                        ptr = int(cand[k])
                        tok = int(x[b, ptr])
                toks[b].append(int(tok))
                ptrs[b].append(ptr)
                conf[b].append(cf)
                nxt = min(cur[b] + 1, L_X - 1)
                x[b, nxt] = tok
                ps[b, nxt] = ptr
                cur[b] = nxt
                if tok == EOS:
                    state[b] = 6
                elif st == 0:
                    state[b] = 1 if tok == LAB["parent"] else 5
                elif st == 4:
                    state[b] = 4
                else:
                    state[b] = st + 1
        for b in range(n):
            sent, X = part[b]
            t0 = len(sent + qtext(X))
            res.append(dict(toks=toks[b], ptrs=ptrs[b], score=float(min(conf[b] or [0.0])),
                            x=x[b].copy(), prev=ps[b].copy(), start=t0 - 1,
                            end=t0 - 1 + len(toks[b]), t0=t0, rows=rows))
    return res


def parse_X(r, sent):
    """Token ids -> label dict (+ value) ; always parseable by construction,
    returns None if the token list is not a complete grammar word (e.g. cut off)."""
    t = r["toks"]
    if not t or t[-1] != EOS:
        return None
    names = [LABN.get(i) for i in t[:-1]]
    if names[:1] in (["none"], ["unmapped"]) and len(t) == 2:
        return dict(rel=names[0])
    if len(t) >= 6 and names[0] == "parent" and names[1] in POL_SET and \
            names[2] in SRC_SET and names[3] in CORR_SET:
        chars = [ITOS.get(i) for i in t[4:-1]]
        if all(chars):
            ptrs = r["ptrs"][4:-1]
            return dict(rel="parent", pol=names[1], src=names[2], corr=names[3],
                        value="".join(chars), ptrs=ptrs)
    return None


def logits_hash(p, r, ptr, L):
    logits, plog, _ = C.run_fwd(p, r["x"][None], r["prev"][None], ptr, True)
    h = hashlib.sha256()
    sl = slice(r["start"], r["end"])
    h.update(np.ascontiguousarray(logits[0, sl]).tobytes())
    if plog is not None:
        h.update(np.ascontiguousarray(plog[0, sl]).tobytes())
    return h.hexdigest()


def decode_free(p, prefixes, L, ptr, maxsteps, chunk=64):
    """Unconstrained greedy decoding (arms S and G).  ptr: copy-or-generate
    (as ADJ103's stage 2); otherwise a plain character LM."""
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
            logits, plog, _ = C.run_fwd(p, x, ps, ptr, True)
            tp = softmax_np(logits[rows, cur])
            tok = tp.argmax(-1)
            if ptr:
                pp = softmax_np(plog[rows, cur])
                pt = pp.argmax(-1)
                gen = pt == L
                copied = np.take_along_axis(x, np.minimum(pt, L - 1)[:, None], 1)[:, 0]
                e = np.where(gen, tok, copied)
                cf = np.where(gen, pp[rows, pt] * tp[rows, tok], pp[rows, pt])
            else:
                pt = np.full(n, -1)
                e = tok
                cf = tp[rows, tok]
            nxt = np.minimum(cur + 1, L - 1)
            w = ~done
            x[rows[w], nxt[w]] = e[w]
            if ptr:
                ps[rows[w], nxt[w]] = np.where(pt[w] == L, -1, pt[w])
            for b in np.where(w)[0]:
                ptrs[b].append(-1 if pt[b] == L else int(pt[b]))
                conf[b].append(float(cf[b]))
            done |= e == EOS
            cur = np.where(done, cur, nxt)
            if done.all():
                break
        for b in range(n):
            s0 = len(pf[b])
            ids = list(x[b, s0:s0 + len(ptrs[b])])
            ids = ids[:ids.index(EOS)] if EOS in ids else ids
            text = "".join(ITOS.get(int(i), "�") for i in ids)
            res.append(dict(text=text, ptrs=ptrs[b][:len(ids)], eos=EOS in
                            list(x[b, s0:s0 + len(ptrs[b])]),
                            score=float(min(conf[b][:len(ids) + 1] or [0.0])),
                            x=x[b].copy(), prev=ps[b].copy(), start=s0 - 1,
                            end=s0 + len(ids)))
    return res


# ------------------------------------------------- G: parse + hallucination -

G_RE = re.compile(r"^(?:(none|unmapped)|parent\|(pos|neg)\|(registry|diary|plain|rumor)"
                  r"\|(corr|base)\|([A-Z][a-z]+))\.$")
LABEL_WORDS = set(LABELS)


def parse_G(text):
    m = G_RE.match(text)
    if not m:
        return None
    if m.group(1):
        return dict(rel=m.group(1))
    return dict(rel="parent", pol=m.group(2), src=m.group(3), corr=m.group(4),
                value=m.group(5))


def hallucinated_chars(text, evidence):
    """Output characters that are neither a closed-label word / delimiter nor
    part of a substring copied from the evidence.  Tokenise into alphabetic
    runs and single other characters; a run is licensed if it is a label word
    or occurs verbatim in the evidence.  (An exact copy from the WRONG place is
    not counted here: that is the admissibility check's job.)"""
    bad = 0
    for tk in re.findall(r"[A-Za-z]+|.", text):
        if tk in LABEL_WORDS or tk in ("|", ".") or (tk.isalpha() and tk in evidence):
            continue
        bad += len(tk)
    return bad


def hallucinated_chars_X(r):
    """For arm X every output token is a label id from the closed set, EOS, or a
    pointer copy; count tokens that are none of these (must be 0)."""
    bad = 0
    for tok, ptr in zip(r["toks"], r["ptrs"]):
        if ptr >= 0:
            continue
        if tok == EOS or tok in LABN:
            continue
        bad += 1
    return bad


# ----------------------------------------------------------- reporting -----

def sha_bytes(b):
    return hashlib.sha256(b).hexdigest()


def dump(o, path):
    with open(path, "w") as f:
        json.dump(o, f, indent=1, sort_keys=True)


ASCII = string.ascii_letters
