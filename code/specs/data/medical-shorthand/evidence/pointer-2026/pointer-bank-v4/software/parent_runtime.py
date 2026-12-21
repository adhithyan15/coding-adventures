"""Explicit host adapter for the existing ADJ executables and replay bundles.

Only this boundary reads files or starts the CPU engine. The pure emitter never
opens a file, calls a model or evaluates a medical rule. A bundle is immutable
after its manifest is published; replay creates a new scratch workspace.
"""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path, PurePosixPath

import core

MAX_FILE = 32 * 1024 * 1024
CODE_FILES = ("core.py", "runtime.py", "model.py", "demo.py", "synth.py", "extract.prompt.md", "render.prompt.md", "teacher_pins.json")


def read(path: Path) -> bytes:
    if path.is_symlink() or not path.is_file():
        raise core.Invalid(f"not a regular file: {path.name}")
    with path.open("rb") as stream:
        data = stream.read(MAX_FILE + 1)
    if len(data) > MAX_FILE:
        raise core.Invalid(f"file too large: {path.name}")
    return data


def file_digest(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as stream:
        while chunk := stream.read(1024 * 1024):
            h.update(chunk)
    return h.hexdigest()


def software_identity() -> dict:
    here = Path(__file__).resolve().parent
    return {name: core.digest(read(here / name)) for name in CODE_FILES}


class Native:
    """Binding to exactly two selected local executables; no shell invocation."""

    def __init__(self, cli: Path, verify: Path):
        self.paths = {"cli": cli.resolve(strict=True), "verify": verify.resolve(strict=True)}
        self.identity = {name: file_digest(path) for name, path in self.paths.items()}
        self.software = software_identity()

    def check_software(self) -> None:
        if software_identity() != self.software:
            raise core.Invalid("application implementation changed during run")

    def call(self, name: str, *arguments: str) -> bytes:
        path = self.paths[name]
        if file_digest(path) != self.identity[name]:
            raise core.Invalid("native executable changed during run")
        completed = subprocess.run(
            [str(path), *arguments], capture_output=True, timeout=60, check=False,
            # Inherited redaction/debug flags must not change replay. No model
            # endpoint or credentials enter this process's environment.
            env={"PATH": os.defpath, "LANG": "C", "LC_ALL": "C"},
        )
        if completed.returncode:
            raise core.Invalid(f"{name} exited {completed.returncode}: {completed.stderr[:500]!r} {completed.stdout[:500]!r}")
        return completed.stdout

    def evaluate(self, root: Path) -> dict[str, bytes]:
        self.check_software()
        program = str(root / "program.adj")
        verified = self.call("verify", "--snapshots", str(root / "snapshots"), program)
        report = json.loads(verified)
        if report.get("verified") is not True or report.get("fully_verified") is not True:
            raise core.Invalid("native provenance/derivation verification is incomplete")
        if report.get("truncated_queries"):
            raise core.Invalid("native query search was truncated")
        return {"verification.json": verified, "result.json": self.call("cli", program),
                "explanation.txt": self.call("cli", "--explain", program)}


def inputs(source: bytes, completion: bytes, producer: dict) -> tuple[dict[str, bytes], dict]:
    obj = json.loads(completion)
    interpreted = core.validate(source, obj)
    files = {"source.bin": source, "completion.json": completion, "producer.json": core.canonical(producer),
             "interpretation.json": core.canonical(interpreted), "policy.txt": core.POLICY,
             "program.adj": core.emit(interpreted)}
    for data in (source, core.POLICY):
        files[f"snapshots/{core.digest(data)}"] = data
    return files, interpreted


def write_files(root: Path, files: dict[str, bytes]) -> None:
    for name, data in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
        descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(descriptor, "wb") as stream:
            stream.write(data)


def create(root: Path, source: bytes, completion: bytes, producer: dict, native: Native) -> dict:
    native.check_software()
    files, interpreted = inputs(source, completion, producer)
    root.mkdir(parents=True, exist_ok=False, mode=0o700)
    write_files(root, files)
    outputs = native.evaluate(root)
    write_files(root, outputs)
    native.check_software()
    manifest = {"version": core.VERSION, "software": native.software, "binaries": native.identity,
                "files": {name: core.digest(data) for name, data in (files | outputs).items()}}
    write_files(root, {"manifest.json": core.canonical(manifest)})
    return {"bundle": str(root), "items": len(interpreted["items"]), "complete": interpreted["complete"],
            "uninterpreted": len(interpreted["uninterpreted"]), "fully_verified": True,
            "producer": producer.get("kind"), "manifest_sha256": core.digest(core.canonical(manifest))}


def inspect(root: Path, native: Native) -> tuple[dict, dict[str, bytes]]:
    """Verify the record before interpreting any saved programme as executable."""
    manifest = json.loads(read(root / "manifest.json"))
    if set(manifest) != {"version", "software", "binaries", "files"} or manifest["version"] != core.VERSION:
        raise core.Invalid("unsupported bundle manifest")
    if manifest["software"] != software_identity() or manifest["binaries"] != native.identity:
        raise core.Invalid("software or native executable pin differs")
    if not isinstance(manifest["files"], dict) or len(manifest["files"]) > 32:
        raise core.Invalid("invalid bundle file manifest")
    files = {}
    root = root.resolve(strict=True)
    for name, expected in manifest["files"].items():
        rel = PurePosixPath(name)
        if rel.is_absolute() or ".." in rel.parts or "\\" in name or str(rel) != name:
            raise core.Invalid("unsafe manifest path")
        path = root / name
        if not path.resolve().is_relative_to(root) or any(p.is_symlink() for p in path.parents if p != root):
            raise core.Invalid("manifest path escapes bundle")
        data = read(path)
        if core.digest(data) != expected:
            raise core.Invalid(f"bundle content changed: {name}")
        files[name] = data
    required = {"source.bin", "completion.json", "producer.json", "interpretation.json", "policy.txt",
                "program.adj", "result.json", "verification.json", "explanation.txt"}
    if not required.issubset(files):
        raise core.Invalid("incomplete replay bundle")
    reconstructed, _ = inputs(files["source.bin"], files["completion.json"], json.loads(files["producer.json"]))
    if set(files) != set(reconstructed) | {"result.json", "verification.json", "explanation.txt"}:
        raise core.Invalid("unexpected bundle files")
    for name, data in reconstructed.items():
        if files[name] != data:
            raise core.Invalid(f"record is inconsistent with original extraction: {name}")
    return manifest, files


def replay(root: Path, native: Native) -> dict:
    manifest, files = inspect(root, native)
    with tempfile.TemporaryDirectory(prefix="adj-replay-", dir=root.resolve().parent) as directory:
        scratch = Path(directory)
        write_files(scratch, {k: v for k, v in files.items() if k not in {"result.json", "verification.json", "explanation.txt"}})
        outputs = native.evaluate(scratch)
    for name, data in outputs.items():
        if data != files[name]:
            raise core.Invalid(f"CPU replay differs: {name}")
    return {"replayed": True, "model_calls": 0, "outputs_identical": sorted(outputs),
            "manifest_sha256": core.digest(core.canonical(manifest))}


def default_binaries() -> tuple[Path, Path]:
    # medical-shorthand -> data -> specs -> code
    target = Path(__file__).resolve().parents[3] / "packages/rust/target/debug"
    return target / "adj-lang-cli", target / "adj-verify"
