"""groups.py -- group duplicate and near-duplicate narratives before splitting (README 5.1).

Why: a manufacturer can file thousands of reports from one template ("This spontaneous
case was reported by a consumer and describes the occurrence of ... in a ...-year-old
patient who received ..."). If one copy lands in train and a near-copy in test, the test
score measures memory, not reading. So reports are grouped first, and a whole group goes
to one split.

The method is MinHash with locality-sensitive hashing (LSH), the standard near-duplicate
detector:

    narrative --normalise--> word 5-gram shingles --hash--> set of 31-bit integers
    128 seeded hash functions h_k(x) = (a_k * x + b_k) mod p, p = 2^31 - 1
    signature[k] = min over shingles of h_k(x)

For two sets A, B the chance that their signatures agree at position k equals the Jaccard
similarity |A & B| / |A | B|, so the fraction of agreeing positions estimates it.

LSH avoids comparing all ~1.3 billion pairs: the 128 positions are cut into 32 bands of 4,
and two reports become *candidates* only if some band matches exactly. A pair with Jaccard
0.8 collides in at least one band with probability 1 - (1 - 0.8^4)^32 > 0.9999.

Candidates are confirmed when the estimated Jaccard is at least 0.8, and confirmed pairs
are merged with union-find. Within one band bucket each member is compared with the
bucket's *first* member only (one vectorised comparison per bucket). That keeps a large
template bucket linear instead of quadratic. Members that do not match the first member
still meet each other in the other 31 bands. This is an approximation of exact connected
components, and it is deterministic.

The randomness is a fixed seed string, so the groups are a pure function of the input.
"""

from __future__ import annotations

import hashlib
import random
import re

import numpy as np

P = (1 << 31) - 1
N_PERM, BANDS, ROWS = 128, 32, 4
THRESHOLD = 0.8
SEED = "adj107-minhash-v1"
SHINGLE = 5

_WS = re.compile(r"\s+")
_WORD = re.compile(r"[a-z0-9]+")


def normalise(text: str) -> str:
    """Lower case, whitespace collapsed (README 5.1: the identical-narrative key)."""
    return _WS.sub(" ", text.lower()).strip()


def shingles(text: str) -> list[int]:
    """31-bit hashes of the word 5-grams; a text of fewer than 5 words is one shingle."""
    words = _WORD.findall(text.lower())
    if len(words) < SHINGLE:
        grams = [" ".join(words)]
    else:
        grams = [" ".join(words[i:i + SHINGLE]) for i in range(len(words) - SHINGLE + 1)]
    out = set()
    for g in grams:
        h = int.from_bytes(hashlib.blake2b(g.encode(), digest_size=8).digest(), "big") % P
        out.add(h)
    return sorted(out)


def _coefficients() -> tuple[np.ndarray, np.ndarray]:
    rng = random.Random(SEED)
    a = np.array([rng.randrange(1, P) for _ in range(N_PERM)], dtype=np.uint64)
    b = np.array([rng.randrange(0, P) for _ in range(N_PERM)], dtype=np.uint64)
    return a, b


def signature(sh: list[int], a: np.ndarray, b: np.ndarray) -> np.ndarray:
    """The 128 minimum hashes. a*x < 2^62, so uint64 never overflows."""
    x = np.array(sh, dtype=np.uint64)[:, None]
    return ((a[None, :] * x + b[None, :]) % np.uint64(P)).min(axis=0)


class UnionFind:
    def __init__(self, n: int) -> None:
        self.parent = list(range(n))

    def find(self, i: int) -> int:
        while self.parent[i] != i:
            self.parent[i] = self.parent[self.parent[i]]
            i = self.parent[i]
        return i

    def union(self, i: int, j: int) -> None:
        ri, rj = self.find(i), self.find(j)
        if ri != rj:
            # the smaller index becomes the root, so the result does not depend on order
            if rj < ri:
                ri, rj = rj, ri
            self.parent[rj] = ri


def group_keys(ids: list[str], texts: list[str], bases: list[str] | None = None) -> list[str]:
    """For each row, its group key: the smallest base id (VAERS_ID) in its group (README 5.1).

    ids must be unique (a row id, VAERS_ID#ORDER). Rows sharing a base id are versions of
    one report (README 3.6) and are always in the same group. Rows are processed in
    sorted-id order so the output does not depend on input order.
    """
    if len(set(ids)) != len(ids):
        raise ValueError("duplicate row ids")
    bases = list(ids) if bases is None else bases
    if len(bases) != len(ids):
        raise ValueError("bases and ids differ in length")
    order = sorted(range(len(ids)), key=lambda i: ids[i])
    sid = [bases[i] for i in order]
    stx = [texts[i] for i in order]
    n = len(sid)
    uf = UnionFind(n)

    # 0. versions of one report
    first_base: dict[str, int] = {}
    for i, bid in enumerate(sid):
        if bid in first_base:
            uf.union(first_base[bid], i)
        else:
            first_base[bid] = i

    # 1. identical normalised narratives
    first: dict[str, int] = {}
    for i, t in enumerate(stx):
        k = normalise(t)
        if k in first:
            uf.union(first[k], i)
        else:
            first[k] = i

    # 2. MinHash + LSH near-duplicates
    if n:
        a, b = _coefficients()
        sig = np.stack([signature(shingles(t), a, b) for t in stx])
        for band in range(BANDS):
            cols = sig[:, band * ROWS:(band + 1) * ROWS]
            buckets: dict[bytes, list[int]] = {}
            for i in range(n):
                buckets.setdefault(cols[i].tobytes(), []).append(i)
            for members in buckets.values():
                if len(members) < 2:
                    continue
                rep = members[0]
                rest = np.array(members[1:])
                est = (sig[rest] == sig[rep]).mean(axis=1)
                for j in rest[est >= THRESHOLD]:
                    uf.union(rep, int(j))

    key_of_root: dict[int, str] = {}
    for i in range(n):
        r = uf.find(i)
        if r not in key_of_root or sid[i] < key_of_root[r]:
            key_of_root[r] = sid[i]
    keys_sorted = [key_of_root[uf.find(i)] for i in range(n)]
    out = [""] * n
    for pos, i in enumerate(order):
        out[i] = keys_sorted[pos]
    return out


SPLIT_SALT = "adj107-split-v1"


def split_of(group_key: str) -> str:
    """README 5.2: train 0-79, dev 80-89, test 90-99."""
    bucket = int(hashlib.sha256(f"{SPLIT_SALT}|{group_key}".encode()).hexdigest()[:8], 16) % 100
    return "train" if bucket < 80 else "dev" if bucket < 90 else "test"
