#!/usr/bin/env python3
"""Retain independently built source-bound RESET client negative controls."""

from __future__ import annotations

from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sys
import tomllib

from warrant_negctl import run_command


SCRIPT_PATH = Path(__file__).resolve()
REPOSITORY_ROOT = next(
    (parent for parent in SCRIPT_PATH.parents if (parent / ".git").exists()),
    None,
)
if REPOSITORY_ROOT is None:
    raise RuntimeError("cannot locate repository root from RESET control script")
CODE_ROOT = REPOSITORY_ROOT / "code"
RUST_SOURCE = CODE_ROOT / "packages/rust"
TOOLS_CANDIDATES = [
    parent / ".coding-adventures-tools"
    for parent in REPOSITORY_ROOT.parents
    if (parent / ".coding-adventures-tools").is_dir()
]
TOOLS_ROOT = TOOLS_CANDIDATES[-1] if TOOLS_CANDIDATES else REPOSITORY_ROOT.parent / ".coding-adventures-tools"
RECEIPT_ROOT = Path(
    os.environ.get(
        "BOARD_VM_CLIENT_RESET_RECEIPT_DIR",
        str(TOOLS_ROOT / "receipts/board-vm-client-reset-controls"),
    )
)
LOCAL_CLOSURE = (
    "board-vm-client",
    "board-vm-device",
    "board-vm-host",
    "board-vm-ir",
    "board-vm-loopback",
    "board-vm-protocol",
    "board-vm-runtime",
)
TESTS = (
    "reset_vm_emits_the_literal_empty_request_and_accepts_only_empty_ack",
    "reset_vm_rejects_nonempty_ack_and_uses_next_request_id_after_refusal",
    "reset_vm_keeps_wrong_envelopes_as_typed_refusals",
    "reset_vm_returns_correlated_cleanup_error_and_can_retry",
    "reset_vm_cleans_up_device_runtime_and_reports_retryable_cleanup_failure",
)
MUTANTS = (
    {
        "name": "nonempty_ack_acceptance",
        "test": "reset_vm_rejects_nonempty_ack_and_uses_next_request_id_after_refusal",
        "assertion": "a nonempty RESET_VM ACK must be refused",
        "left": "left: Ok(())",
        "right": "right: Err(Protocol(PayloadLengthMismatch))",
        "anchor": b"if !payload.is_empty() {\n            return Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch));",
        "replacement": b"if payload.is_empty() {\n            return Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch));",
    },
    {
        "name": "correlated_error_success",
        "test": "reset_vm_returns_correlated_cleanup_error_and_can_retry",
        "assertion": "a correlated cleanup ERROR must remain a board error",
        "left": "left: Ok(())",
        "right": 'right: Err(Board(BoardError { code: 7, request_id: 1, program_id: 42, bytecode_offset: 4294967295, message: "close failed" }))',
        "anchor": b"return Err(ClientError::Board(error.into()));",
        "replacement": b"return Ok(&[]);",
    },
)


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def tree_digest(root: Path) -> str:
    digest = hashlib.sha256()
    for path in sorted(p for p in root.rglob("*") if p.is_file()):
        relative = path.relative_to(root).as_posix().encode("utf-8")
        data = path.read_bytes()
        digest.update(len(relative).to_bytes(8, "big"))
        digest.update(relative)
        digest.update(len(data).to_bytes(8, "big"))
        digest.update(data)
    return digest.hexdigest()


def effective_environment() -> dict[str, str]:
    secret_fragments = ("TOKEN", "SECRET", "PASSWORD", "CREDENTIAL", "PRIVATE_KEY")
    result: dict[str, str] = {}
    for key, value in sorted(os.environ.items()):
        if any(fragment in key.upper() for fragment in secret_fragments):
            result[key] = "<redacted sha256=" + sha256(value.encode()) + ">"
        else:
            result[key] = value
    return result


def save_result(receipt: Path, name: str, argv: list[str], result: tuple[int, str, str, str | None, bool]) -> dict:
    status, stdout, stderr, launch_error, timed_out = result
    command_dir = receipt / "commands" / name
    command_dir.mkdir(parents=True, exist_ok=True)
    stdout_bytes = stdout.encode("utf-8", errors="replace")
    stderr_bytes = stderr.encode("utf-8", errors="replace")
    (command_dir / "stdout.bin").write_bytes(stdout_bytes)
    (command_dir / "stderr.bin").write_bytes(stderr_bytes)
    env = effective_environment()
    record = {
        "argv": argv,
        "cwd": str(Path.cwd().resolve()),
        "environment": env,
        "environment_sha256": sha256(json.dumps(env, sort_keys=True).encode()),
        "status": status,
        "timed_out": timed_out,
        "launch_error": launch_error,
        "stdout_sha256": sha256(stdout_bytes),
        "stderr_sha256": sha256(stderr_bytes),
    }
    (command_dir / "command.json").write_text(json.dumps(record, indent=2, sort_keys=True) + "\n")
    return record


def execute(receipt: Path, name: str, argv: list[str], env_updates: dict[str, str] | None = None, timeout: int = 240) -> tuple[dict, str, str]:
    previous = {key: os.environ.get(key) for key in (env_updates or {})}
    try:
        for key, value in (env_updates or {}).items():
            os.environ[key] = value
        result = run_command(argv, timeout=timeout)
        record = save_result(receipt, name, argv, result)
        return record, result[1], result[2]
    finally:
        for key, value in previous.items():
            if value is None:
                os.environ.pop(key, None)
            else:
                os.environ[key] = value


def package_closure(metadata: dict) -> tuple[list[tuple[str, str]], list[tuple[str, str, str | None]]]:
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    roots = [
        package_id
        for package_id, package in packages.items()
        if package["name"] == "board-vm-client" and package.get("source") is None
    ]
    if len(roots) != 1:
        raise RuntimeError(f"expected one workspace board-vm-client root, found {roots}")
    seen: set[str] = set()
    pending = roots[:]
    while pending:
        package_id = pending.pop()
        if package_id in seen:
            continue
        seen.add(package_id)
        node = nodes.get(package_id)
        if node is None:
            raise RuntimeError(f"resolved dependency node absent for {package_id}")
        pending.extend(dependency["pkg"] for dependency in node["deps"])
    local = sorted(
        (packages[package_id]["name"], packages[package_id]["version"])
        for package_id in seen
        if packages[package_id].get("source") is None
    )
    resolved = sorted(
        (packages[package_id]["name"], packages[package_id]["version"], packages[package_id].get("source"))
        for package_id in seen
    )
    return local, resolved


def canonical_metadata(receipt: Path) -> tuple[dict, str, list[tuple[str, str]], list[tuple[str, str, str | None]], str]:
    root_manifest = RUST_SOURCE / "Cargo.toml"
    command = ["cargo", "metadata", "--locked", "--offline", "--manifest-path", str(root_manifest), "--format-version", "1"]
    result, stdout, stderr = execute(receipt, "canonical-metadata", command, {"CARGO_NET_OFFLINE": "true"})
    if result["status"] != 0 or result["timed_out"] or result["launch_error"]:
        raise RuntimeError(f"canonical cargo metadata failed: {stderr[-5000:]}")
    metadata = json.loads(stdout)
    local, resolved = package_closure(metadata)
    expected_names = sorted(LOCAL_CLOSURE)
    if [name for name, _ in local] != expected_names:
        raise RuntimeError(f"canonical client local closure changed: {local}; expected names {expected_names}")
    resolver = tomllib.loads(root_manifest.read_text())["workspace"]["resolver"]
    return metadata, resolver, local, resolved, sha256(root_manifest.read_bytes())


def filtered_lockfile(lock_bytes: bytes, resolved_graph: list[tuple[str, str, str | None]]) -> bytes:
    text = lock_bytes.decode("utf-8")
    markers = list(re.finditer(r"(?m)^\[\[package\]\]\s*$", text))
    if not markers:
        raise RuntimeError("canonical Cargo.lock has no package records")
    keep = set(resolved_graph)
    selected: list[str] = []
    for index, marker in enumerate(markers):
        end = markers[index + 1].start() if index + 1 < len(markers) else len(text)
        block = text[marker.start():end].strip() + "\n"
        parsed = tomllib.loads(block)["package"][0]
        identity = (parsed["name"], parsed["version"], parsed.get("source"))
        if identity in keep:
            selected.append(block)
    found = set()
    for block in selected:
        parsed = tomllib.loads(block)["package"][0]
        found.add((parsed["name"], parsed["version"], parsed.get("source")))
    if found != keep:
        raise RuntimeError(f"filtered lock graph differs: found {sorted(found)}, expected {sorted(keep)}")
    header = text[:markers[0].start()].strip()
    return (header + "\n\n" + "\n".join(selected)).encode("utf-8")


def write_reduced_workspace(root: Path, source_variant: str, canonical_resolver: str, canonical_resolved: list[tuple[str, str, str | None]], expected_local: list[tuple[str, str]], mutant: dict | None) -> dict:
    rust = root / "code/packages/rust"
    rust.mkdir(parents=True)
    copied_packages = []
    for package_name, version in expected_local:
        source = RUST_SOURCE / package_name
        destination = rust / package_name
        shutil.copytree(source, destination)
        copied_packages.append({"name": package_name, "version": version, "source_tree_sha256": tree_digest(destination)})
    canonical_lock = RUST_SOURCE / "Cargo.lock"
    canonical_lock_bytes = canonical_lock.read_bytes()
    reduced_lock = filtered_lockfile(canonical_lock_bytes, canonical_resolved)
    (rust / "Cargo.lock").write_bytes(reduced_lock)
    members = [name for name, _ in expected_local]
    canonical_manifest_bytes = (RUST_SOURCE / "Cargo.toml").read_bytes()
    workspace_manifest = canonical_manifest_bytes.decode("utf-8")
    member_blocks = list(re.finditer(r"(?ms)^members\s*=\s*\[.*?^\]", workspace_manifest))
    if len(member_blocks) != 1:
        raise RuntimeError(f"expected one canonical workspace members list; found {len(member_blocks)}")
    reduced_members = (
        "members = [\n"
        + "".join(f"    {json.dumps(name)},\n" for name in members)
        + "]"
    )
    match = member_blocks[0]
    workspace_manifest = workspace_manifest[:match.start()] + reduced_members + workspace_manifest[match.end():]
    (rust / "Cargo.toml").write_text(workspace_manifest)
    if mutant is not None:
        subject = rust / "board-vm-client/src/lib.rs"
        source = subject.read_bytes()
        count = source.count(mutant["anchor"])
        if count != 1:
            raise RuntimeError(f"{source_variant}: mutation anchor count {count}, expected 1")
        subject.write_bytes(source.replace(mutant["anchor"], mutant["replacement"], 1))
    return {
        "source_variant": source_variant,
        "rust_root": str(rust),
        "resolver": canonical_resolver,
        "members": members,
        "canonical_resolved_graph": canonical_resolved,
        "canonical_workspace_manifest_sha256": sha256(canonical_manifest_bytes),
        "package_source_trees": copied_packages,
        "canonical_cargo_lock_sha256": sha256(canonical_lock_bytes),
        "reduced_locked_graph_sha256": sha256(reduced_lock),
        "workspace_manifest_sha256": sha256((rust / "Cargo.toml").read_bytes()),
        "workspace_tree_sha256": tree_digest(root / "code"),
        "subject_sha256": sha256((rust / "board-vm-client/src/lib.rs").read_bytes()),
    }


def isolated_metadata(receipt: Path, variant: dict, expected_local: list[tuple[str, str]], expected_resolved: list[tuple[str, str, str | None]]) -> None:
    manifest = Path(variant["rust_root"]) / "Cargo.toml"
    argv = ["cargo", "metadata", "--locked", "--offline", "--manifest-path", str(manifest), "--format-version", "1"]
    record, stdout, stderr = execute(receipt, variant["source_variant"] + "-metadata", argv, {"CARGO_NET_OFFLINE": "true"})
    if record["status"] != 0:
        raise RuntimeError(f"isolated locked metadata failed for {variant['source_variant']}: {stderr[-4000:]}")
    actual_local, actual_resolved = package_closure(json.loads(stdout))
    if actual_local != expected_local or actual_resolved != expected_resolved:
        raise RuntimeError(
            f"isolated dependency closure differs for {variant['source_variant']}: "
            f"local={actual_local}, graph={actual_resolved}; expected {expected_local}, {expected_resolved}"
        )
    variant["isolated_local_closure"] = actual_local
    variant["isolated_resolved_graph"] = actual_resolved
    variant["locked_metadata_sha256"] = record["stdout_sha256"]


def rust_test_outcomes(output: str) -> dict[str, str]:
    matches = re.findall(r"^test (tests::[A-Za-z0-9_]+) \.\.\. (ok|FAILED|ignored)$", output, re.MULTILINE)
    outcomes: dict[str, str] = {}
    for test, outcome in matches:
        if test in outcomes:
            raise RuntimeError(f"duplicate libtest outcome for {test}")
        outcomes[test] = outcome
    return outcomes


def compile_binary(receipt: Path, variant: dict, target: Path) -> tuple[Path, dict]:
    if target.exists() and any(target.iterdir()):
        raise RuntimeError(f"target was not initially empty: {target}")
    target.mkdir(parents=True, exist_ok=True)
    manifest = Path(variant["rust_root"]) / "Cargo.toml"
    argv = [
        "cargo", "test", "--locked", "--offline", "--manifest-path", str(manifest),
        "--target-dir", str(target), "-p", "board-vm-client", "--lib", "--no-run", "--message-format=json",
    ]
    record, stdout, stderr = execute(
        receipt,
        variant["source_variant"] + "-compile",
        argv,
        {"CARGO_NET_OFFLINE": "true", "CARGO_TARGET_DIR": str(target)},
    )
    if record["status"] != 0 or record["timed_out"] or record["launch_error"]:
        raise RuntimeError(f"isolated locked compile failed for {variant['source_variant']}: {stderr[-10000:]}\n{stdout[-4000:]}")
    artifact_paths = []
    for line in stdout.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if message.get("reason") == "compiler-artifact":
            target_data = message.get("target", {})
            if target_data.get("name") == "board_vm_client" and target_data.get("test") and message.get("executable"):
                artifact_paths.append(Path(message["executable"]))
    if len(artifact_paths) != 1 or not artifact_paths[0].is_file():
        raise RuntimeError(f"expected one Rust test executable, found {artifact_paths}")
    binary = artifact_paths[0]
    variant["source_sha256_preexec"] = sha256((Path(variant["rust_root"]) / "board-vm-client/src/lib.rs").read_bytes())
    variant["binary_path"] = str(binary)
    variant["binary_sha256_preexec"] = sha256(binary.read_bytes())
    variant["target_initially_empty"] = True
    variant["compile_status"] = record["status"]
    return binary, record


def execute_binary(receipt: Path, variant: dict, binary: Path, mutant: dict | None) -> bool:
    args = ["--nocapture"]
    label = variant["source_variant"] + "-baseline-tests"
    if mutant is not None:
        args = ["--exact", f"tests::{mutant['test']}", "--nocapture"]
        label = variant["source_variant"] + "-mutant-test"
    argv = [str(binary), *args]
    record, stdout, stderr = execute(receipt, label, argv, timeout=90)
    output = stdout + "\n" + stderr
    outcomes = rust_test_outcomes(output)
    if mutant is None:
        expected = {f"tests::{name}": "ok" for name in TESTS}
        good = (
            record["status"] == 0
            and not record["timed_out"]
            and not record["launch_error"]
            and all(outcomes.get(test) == outcome for test, outcome in expected.items())
            and "test result: ok." in output
        )
    else:
        selected = f"tests::{mutant['test']}"
        good = (
            record["status"] == 101
            and not record["timed_out"]
            and not record["launch_error"]
            and outcomes == {selected: "FAILED"}
            and mutant["assertion"] in output
            and mutant["left"] in output
            and mutant["right"] in output
        )
    variant["execution"] = {
        "command_record": str(receipt / "commands" / label / "command.json"),
        "outcomes": outcomes,
        "expected_assertion": mutant["assertion"] if mutant else None,
        "typed_expected_observed_present": good if mutant else None,
        "qualified": good,
    }
    return good


def main() -> int:
    invocation_cwd = Path.cwd().resolve()
    timestamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    receipt = RECEIPT_ROOT / f"{timestamp}-{os.getpid()}"
    receipt.mkdir(parents=True, exist_ok=False)
    (receipt / "sources").mkdir()
    (receipt / "targets").mkdir()
    receipt_data: dict = {
        "format": "board-vm-client-reset-controls-v2",
        "started_utc": timestamp,
        "controller_sha256": sha256(Path(__file__).read_bytes()),
        "supervisor_sha256": sha256((CODE_ROOT / "scripts/warrant_negctl.py").read_bytes()),
        "invocation_cwd": str(invocation_cwd),
        "receipt_directory": str(receipt),
        "qualification": False,
        "variants": [],
    }
    (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
    try:
        canonical, resolver, expected_local, expected_resolved, canonical_manifest_hash = canonical_metadata(receipt)
        shutil.copy2(RUST_SOURCE / "Cargo.lock", receipt / "canonical-Cargo.lock")
        shutil.copy2(RUST_SOURCE / "Cargo.toml", receipt / "canonical-Cargo.toml")
        receipt_data["canonical_metadata_sha256"] = sha256(json.dumps(canonical, sort_keys=True).encode())
        receipt_data["canonical_workspace_manifest_sha256"] = canonical_manifest_hash
        receipt_data["canonical_resolver"] = resolver
        receipt_data["expected_local_closure"] = expected_local
        receipt_data["expected_resolved_graph"] = expected_resolved
        variants: list[tuple[dict, dict | None]] = []
        variants.append((write_reduced_workspace(receipt / "sources/baseline", "baseline", resolver, expected_resolved, expected_local, None), None))
        for mutant in MUTANTS:
            variants.append((write_reduced_workspace(receipt / f"sources/{mutant['name']}", mutant["name"], resolver, expected_resolved, expected_local, mutant), mutant))
        overall = True
        for variant, mutant in variants:
            receipt_data["variants"].append(variant)
            (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
            isolated_metadata(receipt, variant, expected_local, expected_resolved)
            target = receipt / "targets" / variant["source_variant"]
            binary, compile_record = compile_binary(receipt, variant, target)
            # Compilation must not rewrite source; the copied lockfile and source hashes are retained.
            source_hash_after_compile = sha256((Path(variant["rust_root"]) / "board-vm-client/src/lib.rs").read_bytes())
            if source_hash_after_compile != variant["subject_sha256"]:
                raise RuntimeError(f"source changed during isolated compilation: {variant['source_variant']}")
            passed = execute_binary(receipt, variant, binary, mutant)
            variant["qualified"] = passed
            overall = overall and passed
            (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
        receipt_data["qualification"] = overall
        receipt_data["finished_utc"] = datetime.now(timezone.utc).isoformat()
        (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
        print(f"receipt: {receipt}")
        print(f"qualification: {'PASS' if overall else 'FAIL'}")
        for variant in receipt_data["variants"]:
            print(
                f"{variant['source_variant']}: source={variant.get('source_sha256_preexec', variant['subject_sha256'])} "
                f"binary={variant.get('binary_sha256_preexec', 'not-built')} "
                f"target_initially_empty={variant.get('target_initially_empty', False)} "
                f"qualified={variant.get('qualified', False)}"
            )
        return 0 if overall else 1
    except Exception as error:
        receipt_data["error"] = repr(error)
        receipt_data["finished_utc"] = datetime.now(timezone.utc).isoformat()
        (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
        print(f"receipt: {receipt}", file=sys.stderr)
        print(f"reset controls failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
