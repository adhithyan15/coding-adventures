#!/usr/bin/env python3
"""Build and execute isolated source-bound negative controls for RESET_VM."""

from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

from warrant_negctl import run_command


CODE_ROOT = Path(__file__).resolve().parents[2] / "code"
RUST_SOURCE = CODE_ROOT / "packages/rust"
PACKAGE_COPIES = (
    "board-vm-client",
    "board-vm-device",
    "board-vm-host",
    "board-vm-ir",
    "board-vm-loopback",
    "board-vm-protocol",
    "board-vm-runtime",
)
BASELINE_ASSERTIONS = (
    "reset_vm_rejects_nonempty_ack_and_uses_next_request_id_after_refusal",
    "reset_vm_returns_correlated_cleanup_error_and_can_retry",
)
MUTANTS = (
    (
        "nonempty_ack_acceptance",
        BASELINE_ASSERTIONS[0],
        "a nonempty RESET_VM ACK must be refused",
        b"if !payload.is_empty() {\n            return Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch));",
        b"if payload.is_empty() {\n            return Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch));",
    ),
    (
        "correlated_error_success",
        BASELINE_ASSERTIONS[1],
        "a correlated cleanup ERROR must remain a board error",
        b"return Err(ClientError::Board(error.into()));",
        b"return Ok(&[]);",
    ),
)


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def tree_digest(root: Path) -> str:
    digest = hashlib.sha256()
    for path in sorted(p for p in root.rglob("*") if p.is_file()):
        relative = path.relative_to(root).as_posix().encode()
        contents = path.read_bytes()
        digest.update(len(relative).to_bytes(8, "big"))
        digest.update(relative)
        digest.update(len(contents).to_bytes(8, "big"))
        digest.update(contents)
    return digest.hexdigest()


def make_workspace(root: Path, mutant: tuple[str, str, str, bytes, bytes] | None) -> tuple[Path, str]:
    rust = root / "code/packages/rust"
    rust.mkdir(parents=True)
    for package in PACKAGE_COPIES:
        shutil.copytree(RUST_SOURCE / package, rust / package)
    manifest = rust / "Cargo.toml"
    manifest.write_text(
        "[workspace]\nresolver = \"2\"\nmembers = [\n"
        + "".join(f'    "{p}",\n' for p in PACKAGE_COPIES)
        + "]\n",
        encoding="utf-8",
    )
    subject = rust / "board-vm-client/src/lib.rs"
    if mutant is not None:
        _, _, _, anchor, replacement = mutant
        source = subject.read_bytes()
        count = source.count(anchor)
        if count != 1:
            raise RuntimeError(f"source anchor must be unique in isolated copy; found {count}")
        subject.write_bytes(source.replace(anchor, replacement, 1))
    return rust, tree_digest(root / "code")


def cargo_test_binary(rust: Path, target: Path) -> tuple[Path, str, str]:
    if target.exists() and any(target.iterdir()):
        raise RuntimeError(f"control target was not initially empty: {target}")
    target.mkdir(parents=True, exist_ok=True)
    os.environ["CARGO_TARGET_DIR"] = str(target)
    os.environ["CARGO_NET_OFFLINE"] = "true"
    status, stdout, stderr, launch_error, timed_out = run_command(
        ["cargo", "test", "--offline", "-p", "board-vm-client", "--lib", "--no-run", "--message-format=json"],
        timeout=240,
    )
    if launch_error or timed_out or status != 0:
        raise RuntimeError(f"isolated compile failed status={status} timeout={timed_out} launch={launch_error}\n{stderr[-12000:]}\n{stdout[-4000:]}")
    artifacts = []
    for line in stdout.splitlines():
        try:
            record = json.loads(line)
        except json.JSONDecodeError:
            continue
        if record.get("reason") != "compiler-artifact":
            continue
        package = record.get("package_id", "")
        target_info = record.get("target", {})
        if package.startswith("path+file:") and target_info.get("name") == "board_vm_client" and target_info.get("test"):
            executable = record.get("executable")
            if executable:
                artifacts.append(Path(executable))
    if len(artifacts) != 1 or not artifacts[0].is_file():
        raise RuntimeError(f"expected exactly one board-vm-client test executable, found {artifacts}")
    return artifacts[0], stdout, stderr


def execute(binary: Path, args: list[str]) -> tuple[int, str, str, str | None, bool]:
    return run_command([str(binary), *args], timeout=60)


def main() -> int:
    original_cwd = Path.cwd()
    old_target = os.environ.get("CARGO_TARGET_DIR")
    old_offline = os.environ.get("CARGO_NET_OFFLINE")
    records: list[str] = []
    ok = True
    try:
        with tempfile.TemporaryDirectory(prefix="board-vm-reset-controls-") as temp:
            root = Path(temp)
            baseline_rust, baseline_tree_hash = make_workspace(root / "baseline", None)
            baseline_target = root / "targets/baseline"
            os.chdir(baseline_rust)
            baseline_binary, compile_out, compile_err = cargo_test_binary(baseline_rust, baseline_target)
            source_hash = sha256((baseline_rust / "board-vm-client/src/lib.rs").read_bytes())
            binary_hash = sha256(baseline_binary.read_bytes())
            status, stdout, stderr, launch_error, timed_out = execute(baseline_binary, ["--nocapture"])
            baseline_pass = not launch_error and not timed_out and status == 0 and "17 passed" in stdout
            records.append(
                f"baseline source_tree_sha256={baseline_tree_hash} subject_sha256={source_hash} "
                f"target_initially_empty=true binary_sha256_preexec={binary_hash} "
                f"status={status} timeout={timed_out} tests={'17 passed' if baseline_pass else 'see output'}"
            )
            if not baseline_pass:
                records.append(f"baseline stdout:\n{stdout[-12000:]}\nbaseline stderr:\n{stderr[-4000:]}")
                ok = False

            for index, mutant in enumerate(MUTANTS, start=1):
                name, test_name, assertion, _, _ = mutant
                variant_root = root / name
                rust, tree_hash = make_workspace(variant_root, mutant)
                target = root / f"targets/{name}"
                os.chdir(rust)
                binary, compile_out, compile_err = cargo_test_binary(rust, target)
                variant_subject_hash = sha256((rust / "board-vm-client/src/lib.rs").read_bytes())
                binary_hash = sha256(binary.read_bytes())
                status, stdout, stderr, launch_error, timed_out = execute(
                    binary, ["--exact", f"tests::{test_name}", "--nocapture"]
                )
                output = stdout + "\n" + stderr
                caught = (
                    not launch_error
                    and not timed_out
                    and status != 0
                    and test_name in output
                    and assertion in output
                )
                records.append(
                    f"{name} source_tree_sha256={tree_hash} subject_sha256={variant_subject_hash} "
                    f"target_initially_empty=true compile_status=0 binary_sha256_preexec={binary_hash} "
                    f"test={test_name} named_assertion_caught={caught} status={status} timeout={timed_out}"
                )
                if not caught:
                    records.append(f"{name} stdout:\n{stdout[-12000:]}\n{name} stderr:\n{stderr[-4000:]}")
                    ok = False
        for record in records:
            print(record)
        return 0 if ok else 1
    except Exception as error:
        print(f"reset controls failed: {error}", file=sys.stderr)
        return 1
    finally:
        os.chdir(original_cwd)
        if old_target is None:
            os.environ.pop("CARGO_TARGET_DIR", None)
        else:
            os.environ["CARGO_TARGET_DIR"] = old_target
        if old_offline is None:
            os.environ.pop("CARGO_NET_OFFLINE", None)
        else:
            os.environ["CARGO_NET_OFFLINE"] = old_offline


if __name__ == "__main__":
    raise SystemExit(main())
