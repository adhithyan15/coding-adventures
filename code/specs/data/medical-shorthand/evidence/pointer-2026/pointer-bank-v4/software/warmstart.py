"""Reuse the existing ADJ106 encoder without importing its legacy runtime.

Only one exact known numeric artifact is accepted. Its old label heads are not
copied; new factorized semantic heads adapt the shared encoder to this task.
"""
from __future__ import annotations

import io
from pathlib import Path

import numpy as np

import core
from runtime import read
from .network import Config

SHA256 = "f46bfc3c97c0f32d0df4c47a37a76f4721310f8c1686b14222a3604c8de6470d"


def transfer(parameters: dict, config: Config, checkpoint: Path) -> tuple[dict, dict]:
    if (config.width, config.layers, config.heads, config.feedforward, config.feedforward_bias) != (128, 3, 4, 512, True) or config.context > 320:
        raise core.Invalid("ADJ106 transfer requires its exact encoder architecture and context <=320")
    raw = read(checkpoint)
    if core.digest(raw) != SHA256:
        raise core.Invalid("encoder checkpoint is not the pinned ADJ106 artifact")
    mapping = {"token": "['tok']", "position": "['pos']", "conv": "['conv']",
               "final_g": "['lnf'][0]", "final_b": "['lnf'][1]"}
    for layer in range(3):
        source = f"['layers'][{layer}]"
        for name, suffix in (("ag", "['ln1'][0]"), ("ab", "['ln1'][1]"),
                             ("fg", "['ln2'][0]"), ("fb", "['ln2'][1]"),
                             ("qkv", "['qkv']"), ("out", "['o']"),
                             ("f1", "['w1']"), ("f2", "['w2']"), ("b1", "['b1']"), ("b2", "['b2']")):
            mapping[f"l{layer}_{name}"] = source + suffix
    result = dict(parameters)
    with np.load(io.BytesIO(raw), allow_pickle=False) as archive:
        for target, source in mapping.items():
            value = archive[source]
            if target == "position":
                value = value[:config.context]
            if value.shape != parameters[target].shape or value.dtype != np.float32 or not np.isfinite(value).all():
                raise core.Invalid("pinned encoder tensor differs from architecture")
            result[target] = value.copy()
    return result, {"source": "ADJ106 v2silver byte encoder", "file_sha256": SHA256,
                    "copied_parameters": sum(result[k].size for k in mapping),
                    "label_heads": "new randomly initialized factorized heads", "encoder_update_scale": 0.1,
                    "source_data_lineage": "existing ADJ106 training metadata; not new medical pretraining"}
