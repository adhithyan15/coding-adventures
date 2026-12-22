"""Install compact specialty readers as verified numeric assets in the same CAS.

Model and rulebook packages have distinct formats. A digest proves identity;
neither installing a checkpoint nor loading it confers clinical validation.
"""
from __future__ import annotations

import json
from pathlib import Path

import core
from runtime import read


def install_reader(store, root: Path, specialty: str) -> str:
    if not isinstance(specialty, str) or not core.ATOM.fullmatch(specialty):
        raise core.Invalid("invalid reader specialty")
    store.check_binding()
    from .experiment import load_student_bytes
    manifest_raw, weights_raw = read(root / "manifest.json"), read(root / "weights.npz")
    _, _, vocabulary, manifest = load_student_bytes(manifest_raw, weights_raw)
    package = {"format": 1, "kind": "byte_pointer_reader", "status": "research_checkpoint", "specialty": specialty,
               "manifest": store.put(manifest_raw), "weights": store.put(weights_raw),
               "schema_sha256": core.digest(core.canonical(vocabulary))}
    if package["weights"] != manifest["weights_sha256"]:
        raise core.Invalid("reader changed during installation")
    store.check_binding()
    return store.put(core.canonical(package))


def load_reader(store, identity: str):
    package = json.loads(store.get(identity))
    if (not isinstance(package, dict) or set(package) != {"format", "kind", "status", "specialty", "manifest", "weights", "schema_sha256"}
            or package["format"] != 1 or package["kind"] != "byte_pointer_reader" or package["status"] != "research_checkpoint"
            or not isinstance(package["specialty"], str) or not core.ATOM.fullmatch(package["specialty"])):
        raise core.Invalid("unsupported reader asset")
    from .experiment import load_student_bytes
    parameters, config, vocabulary, manifest = load_student_bytes(store.get(package["manifest"]), store.get(package["weights"]))
    if core.digest(core.canonical(vocabulary)) != package["schema_sha256"]:
        raise core.Invalid("reader schema differs from its package")
    return parameters, config, vocabulary, manifest, package
