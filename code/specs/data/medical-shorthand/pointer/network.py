"""Small byte encoder with factorized meaning heads and a separate pointer head.

Only training imports JAX. The same equations execute with NumPy at deployment;
parameters and caller-selected numerical backend are explicit inputs. There is
no filesystem, process, network, environment or global-random dependency here.
"""
from __future__ import annotations

from dataclasses import asdict, dataclass

import numpy as np

import core
from .contract import ATTRIBUTES, check_schema, checked_record


@dataclass(frozen=True)
class Config:
    width: int = 96
    layers: int = 2
    heads: int = 4
    feedforward: int = 288
    context: int = 256
    feedforward_bias: bool = False

    def validate(self):
        if (type(self.feedforward_bias) is not bool
                or any(type(v) is not int for k, v in asdict(self).items() if k != "feedforward_bias")
                or not 8 <= self.width <= 512 or not 1 <= self.layers <= 8
                or not 1 <= self.heads <= 16 or self.width % self.heads
                or not 8 <= self.feedforward <= 2048 or not 8 <= self.context <= 2048):
            raise core.Invalid("unsupported byte encoder configuration")


def parameter_count(config: Config, vocabulary: dict) -> int:
    """Check an architecture's allocation budget without allocating its arrays."""
    config.validate()
    check_schema(vocabulary)
    if config.heads * config.context * config.context > 8 * 1024 * 1024:
        raise core.Invalid("attention allocation exceeds the deployment budget")
    if config.context * (3 + sum(len(vocabulary[name]) for name in ATTRIBUTES)) > 2 * 1024 * 1024:
        raise core.Invalid("output allocation exceeds the deployment budget")
    d = config.width
    return (d * (257 + config.context + 7)
            + config.layers * (4 * d + 4 * d * d + 2 * d * config.feedforward)
            + (config.layers * (config.feedforward + d) if config.feedforward_bias else 0)
            + (d + 1) * (3 + sum(len(vocabulary[name]) for name in ATTRIBUTES)))


def initialize(config: Config, vocabulary: dict, seed: int) -> dict:
    config.validate()
    check_schema(vocabulary)
    if parameter_count(config, vocabulary) * 4 > 32 * 1024 * 1024:
        raise core.Invalid("architecture exceeds the numeric allocation budget")
    rng = np.random.default_rng(seed)
    d = config.width
    def normal(shape, scale=0.02):
        return (rng.standard_normal(shape) * scale).astype(np.float32)
    p = {"token": normal((257, d)), "position": normal((config.context, d)),
         "conv": normal((5, d), 0.1), "final_g": np.ones(d, np.float32), "final_b": np.zeros(d, np.float32)}
    for layer in range(config.layers):
        prefix = f"l{layer}_"
        for name in ("a", "f"):
            p[prefix + name + "g"] = np.ones(d, np.float32)
            p[prefix + name + "b"] = np.zeros(d, np.float32)
        for name, shape in (("qkv", (d, 3 * d)), ("out", (d, d)),
                            ("f1", (d, config.feedforward)), ("f2", (config.feedforward, d))):
            p[prefix + name] = normal(shape)
        if config.feedforward_bias:
            p[prefix + "b1"] = np.zeros(config.feedforward, np.float32)
            p[prefix + "b2"] = np.zeros(d, np.float32)
    for name, classes in [("bio", 3), *((name, len(vocabulary[name])) for name in ATTRIBUTES)]:
        p[name + "_w"] = normal((d, classes))
        p[name + "_b"] = np.zeros(classes, np.float32)
    return p


def normalize(x, gain, bias, xp):
    centered = x - xp.mean(x, axis=-1, keepdims=True)
    return centered / xp.sqrt(xp.mean(centered * centered, axis=-1, keepdims=True) + 1e-5) * gain + bias


def forward(p: dict, x, config: Config, xp=np) -> dict:
    """Byte IDs 0..255, padding 256; return one logit vector per input byte."""
    batch, length = x.shape
    d, nh = config.width, config.heads
    h = p["token"][x] + p["position"][:length]
    padded = xp.pad(h, ((0, 0), (2, 2), (0, 0)))
    h = h + sum(padded[:, k:k + length] * p["conv"][k] for k in range(5))
    key_ok = (x != 256)[:, None, None, :]
    for layer in range(config.layers):
        pre = f"l{layer}_"
        a = normalize(h, p[pre + "ag"], p[pre + "ab"], xp)
        q, k, v = xp.split(a @ p[pre + "qkv"], 3, axis=-1)
        def reshape(z):
            return z.reshape(batch, length, nh, d // nh).transpose(0, 2, 1, 3)
        q, k, v = reshape(q), reshape(k), reshape(v)
        score = q @ k.transpose(0, 1, 3, 2) / (d // nh) ** 0.5
        score = xp.where(key_ok, score, -1e9)
        weight = xp.exp(score - xp.max(score, axis=-1, keepdims=True))
        weight = weight / xp.sum(weight, axis=-1, keepdims=True)
        h = h + (weight @ v).transpose(0, 2, 1, 3).reshape(batch, length, d) @ p[pre + "out"]
        a = normalize(h, p[pre + "fg"], p[pre + "fb"], xp) @ p[pre + "f1"]
        if config.feedforward_bias:
            a = a + p[pre + "b1"]
        # The explicit tanh GELU approximation is identical in both backends.
        a = 0.5 * a * (1 + xp.tanh((2 / np.pi) ** 0.5 * (a + 0.044715 * a ** 3)))
        h = h + a @ p[pre + "f2"]
        if config.feedforward_bias:
            h = h + p[pre + "b2"]
    h = normalize(h, p["final_g"], p["final_b"], xp)
    return {name: h @ p[name + "_w"] + p[name + "_b"] for name in ("bio", *ATTRIBUTES)}


def encode(row: dict, vocabulary: dict, config: Config) -> tuple[np.ndarray, dict]:
    checked_record(row)
    source = row["text"].encode()
    if len(source) > config.context:
        raise core.Invalid("source exceeds model context; no silent truncation")
    x = np.full(config.context, 256, np.int32)
    x[:len(source)] = np.frombuffer(source, np.uint8)
    labels = {name: np.full(config.context, -1, np.int32) for name in ("bio", *ATTRIBUTES)}
    labels["bio"][:len(source)] = 0
    for item in row["items"]:
        start, end = item["start"], item["end"]
        labels["bio"][start:end] = 2
        labels["bio"][start] = 1
        for name in ATTRIBUTES:
            if item[name] not in vocabulary[name]:
                raise core.Invalid(f"training label outside schema: {name}")
            labels[name][start:end] = vocabulary[name].index(item[name])
    return x, labels


def loss(parameters, x, labels, config, xp):
    outputs = forward(parameters, x, config, xp)
    total = 0.0
    for name, logits in outputs.items():
        y = labels[name]
        maximum = xp.max(logits, axis=-1, keepdims=True)
        log_z = xp.log(xp.sum(xp.exp(logits - maximum), axis=-1)) + maximum[..., 0]
        picked = xp.take_along_axis(logits, xp.maximum(y, 0)[..., None], axis=-1)[..., 0]
        weight = (y >= 0).astype(logits.dtype)
        if name == "bio":
            weight = weight * xp.where(y == 1, 8.0, 1.0)
        total = total + xp.sum((log_z - picked) * weight) / xp.maximum(xp.sum(weight), 1)
    return total
