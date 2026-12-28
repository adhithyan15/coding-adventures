"""Prospective paired semantic/source-dependency uncertainty; no acceptance gate.

Records from every population are joined before computing any subset interval.
Row IDs identify records, never independent statistical groups. A shared meaning
or an original source dependency joins transitively, including single/mixed notes.
The caller supplies qualified semantic descriptors, never model-predicted gold.
"""

import json
from collections import defaultdict
from hashlib import sha256

ROUNDS = 2000


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def groups(records):
    if type(records) is not tuple or not 1 <= len(records) <= 20000:
        raise ValueError("bounded complete grouping census required")
    parent = list(range(len(records)))
    owners = {}
    ids = set()

    def root(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    for i, row in enumerate(records):
        if (
            type(row) is not dict
            or len(row) != 4
            or set(row) != {"role", "id", "meaning", "dependencies"}
        ):
            raise ValueError("closed qualified grouping descriptor required")
        if any(
            type(row[k]) is not str or not 1 <= len(row[k]) <= 256
            for k in ("role", "id", "meaning")
        ):
            raise ValueError("bounded role/id/meaning required")
        key = row["role"], row["id"]
        if key in ids:
            raise ValueError("duplicate population identity")
        ids.add(key)
        dependencies = row["dependencies"]
        if (
            type(dependencies) is not tuple
            or len(dependencies) > 2
            or any(type(d) is not str or not 1 <= len(d) <= 256 for d in dependencies)
            or len(set(dependencies)) != len(dependencies)
        ):
            raise ValueError("closed original source dependencies required")
        # Tokens have distinct namespaces; meaning cannot collide with source IDs.
        tokens = (("meaning", row["meaning"]),) + tuple(("source", d) for d in dependencies)
        for token in tokens:
            if token in owners:
                a, b = root(i), root(owners[token])
                parent[max(a, b)] = min(a, b)
            else:
                owners[token] = i
    components = defaultdict(list)
    dependency_sets = defaultdict(set)
    for i, row in enumerate(records):
        components[root(i)].append(row["meaning"])
        dependency_sets[root(i)].update(row["dependencies"])
    # Hash semantics/dependencies, not input row IDs or order, for stable grouping.
    labels = {}
    for key, meanings in components.items():
        sources = sorted(dependency_sets[key])
        labels[key] = sha256(
            canonical({"meanings": sorted(set(meanings)), "sources": sources})
        ).hexdigest()
    return tuple(labels[root(i)] for i in range(len(records)))


def paired_f1(parent, candidate, labels, *, draw):
    """Report grouped paired F1 delta; the frozen R1 gates do not use its sign."""
    if (
        type(parent) is not tuple
        or type(candidate) is not tuple
        or type(labels) is not tuple
        or not 1 <= len(parent) <= 20000
        or len(parent) != len(candidate)
        or len(parent) != len(labels)
        or not callable(draw)
    ):
        raise ValueError("complete matched count population required")
    aggregate = defaultdict(lambda: [0] * 6)
    for p, c, group in zip(parent, candidate, labels, strict=True):
        if (
            type(group) is not str
            or len(group) != 64
            or any(x not in "0123456789abcdef" for x in group)
        ):
            raise ValueError("qualified semantic/source group required")
        if any(
            type(v) is not tuple
            or len(v) != 3
            or any(type(n) is not int or not 0 <= n <= 4096 for n in v)
            for v in (p, c)
        ):
            raise ValueError("bounded strict joint TP/FP/FN counts required")
        if p[0] + p[2] != c[0] + c[2]:
            raise ValueError("paired parent/candidate gold count differs")
        for j, n in enumerate(p + c):
            aggregate[group][j] += n
    rows = tuple(aggregate[k] for k in sorted(aggregate))

    def f1(tp, fp, fn):
        return 2 * tp / (2 * tp + fp + fn) if 2 * tp + fp + fn else 1.0

    def delta(counts):
        return f1(*counts[3:]) - f1(*counts[:3])

    total = [sum(r[j] for r in rows) for j in range(6)]
    samples = []
    for round_index in range(ROUNDS):
        indices = draw(len(rows), round_index)
        if (
            type(indices) is not tuple
            or len(indices) != len(rows)
            or any(type(i) is not int or not 0 <= i < len(rows) for i in indices)
        ):
            raise ValueError("complete bounded cluster draw required")
        selected = [rows[i] for i in indices]
        samples.append(delta([sum(r[j] for r in selected) for j in range(6)]))
    samples.sort()
    return {
        "delta": delta(total),
        "percentile_95": [samples[49], samples[1949]],
        "groups": len(rows),
        "records": len(labels),
        "rounds": ROUNDS,
        "promotion_gate": False,
    }
