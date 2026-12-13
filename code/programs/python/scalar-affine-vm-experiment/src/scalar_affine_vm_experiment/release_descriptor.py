"""Offline NN59 release-envelope admission, with no host authority.

A descriptor is an integrity index of bytes already qualified elsewhere. It
cannot tell whether those bytes came from training, or authenticate a URL.
The public boundary accepts only a fixed dict of immutable byte strings.
"""

from __future__ import annotations

import hashlib
import json
import re

from .lifecycle import ContractError, compact_bytes, parse_json_bytes

CAPS = {
    "dataset.jsonl": 4096,
    "run-config.json": 4096,
    "graph.json": 4096,
    "resume-checkpoint.json": 32768,
    "instruction-trace.json": 8192,
    "vm-state.json": 4096,
    "inventory.json": 4096,
    "inference-input.json": 4096,
    "inference-output.json": 4096,
    "run_receipt.json": 32768,
}
KEYS = ("format", "source_revision", "run_id", "tag", "licenses", "assets", "intended_use", "limitations", "producer_evidence")
LICENSES = {"code_and_bundle": "MIT", "dataset": "CC0-1.0", "blog": "CC-BY-SA-4.0"}
RECEIPT_KEYS = (
    "format",
    "status",
    "run_id",
    "context",
    "context_sha256",
    "dataset_id",
    "dataset_sha256",
    "generator_id",
    "generator_source_sha256",
    "partition_ids",
    "config_sha256",
    "graph_sha256",
    "model_id",
    "parameter_ids",
    "sequence_id",
    "schedule_version",
    "epochs",
    "training_steps",
    "next_step",
    "instruction_trace_sha256",
    "instruction_count",
    "vm_executor_id",
    "vm_executor_source_sha256",
    "training_curve",
    "baseline",
    "train_metrics",
    "validation_metrics",
    "test_metrics",
    "checkpoint_sha256",
    "inference_bundle_inventory_sha256",
    "acceptance",
    "failure",
)
CONTEXT_KEYS = ("format", "run_id", "source_revision", "source_files", "runtime", "packages", "platform")
PREFIX = "https://github.com/adhithyan15/coding-adventures/blob/"


def _require(condition: bool, message: str) -> None:
    if not condition:
        raise ContractError(message)


def _keys(value: object, keys: tuple[str, ...]) -> dict:
    _require(type(value) is dict and tuple(value) == keys, "wrong ordered object keys")
    return value


def _sha(raw: bytes) -> str:
    return hashlib.sha256(raw).hexdigest()


def _hex(value: object, count: int) -> None:
    _require(type(value) is str and re.fullmatch("[0-9a-f]{" + str(count) + "}", value) is not None, "invalid lowercase digest/revision")


def _identity(source: object, run: object) -> None:
    _hex(source, 40)
    _require(type(run) is str and re.fullmatch(r"[a-z0-9][a-z0-9-]{0,31}", run) is not None, "invalid run ID")


def _files(files: object) -> list[dict]:
    _require(type(files) is dict and len(files) == 10 and set(files) == set(CAPS), "exact ten byte assets required")
    for name, cap in CAPS.items():
        _require(type(files[name]) is bytes and 0 < len(files[name]) <= cap, "asset type/size violation")
    _require(sum(len(raw) for raw in files.values()) <= 102400, "run aggregate exceeds cap")
    _require(sum(len(files[n]) for n in ("graph.json", "vm-state.json", "inventory.json")) <= 16384, "bundle exceeds cap")
    return [{"name": name, "bytes": len(files[name]), "sha256": _sha(files[name])} for name in sorted(CAPS)]


def _crosslinks(files: dict, source: str, run: str) -> None:
    receipt = _keys(parse_json_bytes(files["run_receipt.json"], 32768), RECEIPT_KEYS)
    _require(compact_bytes(receipt) == files["run_receipt.json"], "noncanonical receipt")
    _require(receipt["format"] == "NN59-receipt-v1" and receipt["status"] == "complete" and receipt["run_id"] == run, "receipt identity/status mismatch")
    context = _keys(receipt["context"], CONTEXT_KEYS)
    _require(context["format"] == "NN59-context-v1" and context["source_revision"] == source and context["run_id"] == run, "context identity mismatch")
    _require(receipt["context_sha256"] == _sha(compact_bytes(context)), "context digest mismatch")
    acceptance = _keys(receipt["acceptance"], ("test_accuracy", "minimum_accuracy_delta", "passed"))
    _require(acceptance["passed"] is True and receipt["failure"] is None, "receipt acceptance failed")
    for key, expected in (("test_accuracy", 1.0), ("minimum_accuracy_delta", 0.25)):
        _require(type(acceptance[key]) in (int, float) and acceptance[key] == expected, "acceptance projection mismatch")
    for key, name in (
        ("dataset_sha256", "dataset.jsonl"),
        ("config_sha256", "run-config.json"),
        ("graph_sha256", "graph.json"),
        ("instruction_trace_sha256", "instruction-trace.json"),
        ("checkpoint_sha256", "resume-checkpoint.json"),
        ("inference_bundle_inventory_sha256", "inventory.json"),
    ):
        _require(receipt[key] == _sha(files[name]), "receipt payload digest mismatch")
    inventory = _keys(parse_json_bytes(files["inventory.json"]), ("format", "files"))
    _require(compact_bytes(inventory) == files["inventory.json"] and inventory["format"] == "NN59-inventory-v1", "invalid inventory format")
    _require(type(inventory["files"]) is list and len(inventory["files"]) == 2, "invalid inventory count")
    for record, name in zip(inventory["files"], ("graph.json", "vm-state.json"), strict=True):
        _keys(record, ("name", "bytes", "sha256"))
        _require(
            record["name"] == name and type(record["bytes"]) is int and record["bytes"] == len(files[name]) and record["sha256"] == _sha(files[name]),
            "inventory payload mismatch",
        )


def _pairs(pairs: list) -> dict:
    _require(len(pairs) <= 32, "too many object keys")
    result = {}
    for key, value in pairs:
        _require(key not in result, "duplicate JSON key")
        result[key] = value
    return result


def _constant(_token: str) -> None:
    raise ContractError("nonfinite JSON token")


def _decode(raw: bytes) -> dict:
    _require(type(raw) is bytes and 0 < len(raw) <= 8192, "descriptor byte limit/type")
    try:
        text = raw.decode("utf-8")
        # Bound nesting before json.loads can recurse. Strings do not add depth.
        depth = 0
        string = escaped = False
        for char in text:
            if string:
                if escaped:
                    escaped = False
                elif char == "\\":
                    escaped = True
                elif char == '"':
                    string = False
            elif char == '"':
                string = True
            elif char in "[{":
                depth += 1
                _require(depth <= 6, "descriptor nesting exceeds six")
            elif char in "]}":
                depth -= 1
                _require(depth >= 0, "descriptor structure mismatch")
        _require(not string and depth == 0, "descriptor unterminated structure")
        doc = json.loads(text, object_pairs_hook=_pairs, parse_constant=_constant)
        _require(compact_bytes(doc) == raw, "noncanonical descriptor")
        return _keys(doc, KEYS)
    except (ValueError, UnicodeError, RecursionError) as exc:
        raise ContractError("invalid descriptor JSON: " + str(exc)) from exc


def _metadata(intended_use: object, limitations: object, evidence_url: object, evidence_sha256: object) -> None:
    for name in ("intended_use", "limitations"):
        value = {"intended_use": intended_use, "limitations": limitations}[name]
        try:
            _require(type(value) is str and 0 < len(value) <= 1024 and len(value.encode("utf-8")) <= 1024, "invalid text field")
        except UnicodeError as exc:
            raise ContractError("invalid text encoding") from exc
    _hex(evidence_sha256, 64)
    url = evidence_url
    _require(type(url) is str and len(url) <= len(PREFIX) + 41 + 128 and url.startswith(PREFIX), "evidence URL origin")
    tail = url[len(PREFIX) :]
    _require(len(tail) >= 42 and tail[40] == "/", "evidence URL commit/path")
    _hex(tail[:40], 40)
    path = tail[41:]
    _require(
        len(path) <= 128 and re.fullmatch(r"[A-Za-z0-9_./-]+", path) is not None and all(part not in ("", ".", "..") for part in path.split("/")),
        "evidence URL path",
    )


def validate_release_descriptor(raw: bytes, files: dict[str, bytes]) -> None:
    """Check the offline envelope only; no producer/model authenticity claim."""
    expected_assets = _files(files)
    doc = _decode(raw)
    _identity(doc["source_revision"], doc["run_id"])
    _require(doc["format"] == "NN59-release-v1", "unknown descriptor version")
    _require(doc["tag"] == "nn59-affine-v1-" + doc["source_revision"] + "-" + doc["run_id"], "tag mismatch")
    _keys(doc["licenses"], tuple(LICENSES))
    _require(doc["licenses"] == LICENSES, "license mismatch")
    assets = doc["assets"]
    _require(type(assets) is list and len(assets) == 10, "descriptor asset count")
    for record, expected in zip(assets, expected_assets, strict=True):
        _keys(record, ("name", "bytes", "sha256"))
        _require(type(record["bytes"]) is int and record == expected, "descriptor asset mismatch")
    evidence = _keys(doc["producer_evidence"], ("url", "sha256"))
    _metadata(doc["intended_use"], doc["limitations"], evidence["url"], evidence["sha256"])
    _crosslinks(files, doc["source_revision"], doc["run_id"])


def build_release_descriptor(
    files: dict[str, bytes], *, source_revision: str, run_id: str, intended_use: str, limitations: str, evidence_url: str, evidence_sha256: str
) -> bytes:
    """Build exact deterministic descriptor bytes, then validate all cross-links."""
    _identity(source_revision, run_id)
    _metadata(intended_use, limitations, evidence_url, evidence_sha256)
    doc = dict(
        zip(
            KEYS,
            (
                "NN59-release-v1",
                source_revision,
                run_id,
                "nn59-affine-v1-" + source_revision + "-" + run_id,
                dict(LICENSES),
                _files(files),
                intended_use,
                limitations,
                {"url": evidence_url, "sha256": evidence_sha256},
            ),
            strict=True,
        )
    )
    raw = compact_bytes(doc)
    validate_release_descriptor(raw, files)
    return raw
