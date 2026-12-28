"""Gold-only byte loss weights with an explicitly injected numerical consumer.

BIO identifies whole fact clauses; attributes identify the typed source fact.
Neither these masks nor a neural reader supplies downstream ADJ reasoning.
"""

from dataclasses import dataclass
from math import isfinite
from typing import Callable, TypeVar

HEADS = ("bio", "kind", "subject", "predicate", "value", "polarity", "certainty", "time")
T = TypeVar("T")


def boundary_weights(source, labels, alpha=1.0):
    if (
        type(source) is not bytes
        or not 1 <= len(source) <= 128
        or type(labels) is not tuple
        or not len(source) <= len(labels) <= 128
        or any(type(x) is not int for x in labels)
        or any(x not in (0, 1, 2) for x in labels[: len(source)])
        or any(x != -1 for x in labels[len(source) :])
        or type(alpha) not in (int, float)
        or not isfinite(alpha)
        or not 0 <= alpha <= 8
    ):
        raise ValueError("bounded source/gold labels/alpha required")
    chars = []
    offset = 0
    for char in source.decode("utf-8"):
        end = offset + len(char.encode())
        chars.append((offset, end))
        offset = end
    active = None
    spans = []
    for index, (start, end) in enumerate(chars):
        part = labels[start:end]
        if part not in (
            (0,) * (end - start),
            (2,) * (end - start),
            (1,) + (2,) * (end - start - 1),
        ):
            raise ValueError("gold BIO splits a UTF8 character")
        state = part[0]
        if state == 2 and active is None:
            raise ValueError("gold I cannot follow O")
        if state in (0, 1) and active is not None:
            spans.append((active, index))
            active = None
        if state == 1:
            active = index
    if active is not None:
        spans.append((active, len(chars)))
    endpoint = [0] * len(labels)
    for begin, end in spans:
        a, b = chars[end - 1]
        for byte in range(a, b):
            endpoint[byte] = 1
        if end < len(chars) and labels[chars[end][0]] == 0:
            a, b = chars[end]
            for byte in range(a, b):
                endpoint[byte] = 1
    base = tuple(0.0 if x < 0 else 8.0 if x == 1 else 1.0 for x in labels)
    return tuple(w + alpha * m for w, m in zip(base, endpoint, strict=True)), tuple(endpoint)


@dataclass(frozen=True)
class LossWeights:
    """Immutable eight-head value, not a grant of model or host authority."""

    heads: tuple

    def __post_init__(self):
        if (
            type(self.heads) is not tuple
            or len(self.heads) != 8
            or any(type(x) is not tuple or len(x) != 2 for x in self.heads)
            or tuple(x[0] for x in self.heads) != HEADS
        ):
            raise ValueError("exact ordered eight-head weights required")
        shape = None
        for name, rows in self.heads:
            if type(rows) is not tuple or not 1 <= len(rows) <= 128:
                raise ValueError("bounded tuple batch required")
            for row in rows:
                if (
                    type(row) is not tuple
                    or not 1 <= len(row) <= 128
                    or any(
                        type(x) not in (int, float)
                        or not isfinite(x)
                        or not 0 <= x <= (16 if name == "bio" else 1)
                        or (name != "bio" and x not in (0, 1))
                        for x in row
                    )
                ):
                    raise ValueError("bounded finite weight rows required")
            actual = (len(rows), tuple(map(len, rows)))
            if shape is not None and actual != shape:
                raise ValueError("head weight shapes differ")
            shape = actual


def prepare(sources: tuple, labels: dict, alpha: float = 1.0) -> LossWeights:
    """Gold source/labels -> weights, before any traced numerical operations.

    Attribute labels remain unit-weighted exactly where original encode supplies
    them. No extra head, self-prediction label, parameter or backend is created.
    """
    if (
        type(sources) is not tuple
        or not 1 <= len(sources) <= 128
        or type(labels) is not dict
        or len(labels) != len(HEADS)
        or set(labels) != set(HEADS)
    ):
        raise ValueError("bounded sources and exact label heads required")
    for rows in labels.values():
        if type(rows) is not tuple or len(rows) != len(sources):
            raise ValueError("gold batch population differs")
    bio = tuple(
        boundary_weights(s, y, alpha)[0] for s, y in zip(sources, labels["bio"], strict=True)
    )
    result = [("bio", bio)]
    for head in HEADS[1:]:
        rows = []
        for gold, tags in zip(labels[head], labels["bio"], strict=True):
            if (
                type(gold) is not tuple
                or len(gold) != len(tags)
                or any(
                    type(y) is not int or not (-1 <= y < 4096) or ((y >= 0) != (tag > 0))
                    for y, tag in zip(gold, tags, strict=True)
                )
            ):
                raise ValueError("attribute labels must exactly cover gold span bytes")
            rows.append(tuple(float(y >= 0) for y in gold))
        result.append((head, tuple(rows)))
    return LossWeights(tuple(result))


def head_losses(
    weights: LossWeights, evaluate: Callable[[str, tuple], T]
) -> tuple[tuple[str, T], ...]:
    """Consumer owns weighted mean CE and numerical checks, including tracers.

    Returning opaque results avoids float casts that would break JAX tracing.
    A caller adds the eight results in this preserved original head order.
    """
    if type(weights) is not LossWeights or not callable(evaluate):
        raise ValueError("validated weights and explicit numerical consumer required")
    return tuple((name, evaluate(name, rows)) for name, rows in weights.heads)
