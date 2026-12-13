"""Retain the existing BVMS-58 controller's bounded CI receipts.

This workflow adapter never launches the native controller. BUILD remains the
single owner of that invocation; this script only records a freshness boundary,
stages existing JSON evidence, and checks that the uploaded success records
belong to the selected controller attempt and checked-out commit.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import stat
import sys
from pathlib import Path
from typing import Any

RECEIPT_ROOT = Path(".tools/receipts/board-vm-bluetooth-write-controls")
BOUNDARY_SCHEMA = "BVMS58-CI-RECEIPT-BOUNDARY-v1"
PASS_MARKER = "BVMS58_DEADLINE_EXIT_CONTROL=PASS"
FAIL_MARKER = (
    "BVMS58_DEADLINE_EXIT_CONTROL=FAIL assertion="
    "late success did not drain the abandoned flight"
)
ATTEMPT_RE = re.compile(r"^run-([0-9a-f]{32})$")
HEAD_RE = re.compile(r"^[0-9a-f]{40}$")
HASH_RE = re.compile(r"^[0-9a-f]{64}$")
RECEIPT_JSON = {
    "admitted-supervisor.json",
    "artifact-baseline.json",
    "artifact-mutant.json",
    "control-baseline.json",
    "control-mutant.json",
    "input-manifest-prebuild.json",
    "latest.json",
    "metadata-baseline.json",
    "metadata-canonical.json",
    "metadata-mutant.json",
    "phase-inputs-before-cargo.json",
    "run-state.json",
    "source-manifest-baseline-prebuild.json",
    "source-manifest-canonical-prebuild.json",
    "source-manifest-mutant-prebuild.json",
    "source-manifest-baseline.json",
    "source-manifest-mutant.json",
}
CONTROL_FIELDS = (
    "run_label",
    "argv",
    "status",
    "returncode",
    "timed_out",
    "launch_error",
    "stdout",
    "stderr",
    "executable_sha256_before_execution",
    "executable_sha256_after_execution",
    "binary_unchanged_during_execution",
    "mutant",
)


class ReceiptError(RuntimeError):
    pass


def _read_json_value(path: Path) -> Any:
    if path.is_symlink() or not path.is_file():
        raise ReceiptError(f"receipt is not a regular file: {path.name}")
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ReceiptError(f"receipt is unreadable JSON: {path.name}: {error}") from error
    return value


def _read_json(path: Path) -> dict[str, Any]:
    value = _read_json_value(path)
    if not isinstance(value, dict):
        raise ReceiptError(f"receipt root is not an object: {path.name}")
    return value


def _attempt_dirs(repo: Path) -> list[Path]:
    root = repo / RECEIPT_ROOT
    for component in reversed((root, *root.parents)):
        if component.exists() and component.is_symlink():
            raise ReceiptError("controller receipt path contains a symlink ancestor")
    if not root.exists():
        return []
    if root.is_symlink() or not root.is_dir():
        raise ReceiptError("controller receipt root is not a regular directory")
    return sorted(
        (path for path in root.iterdir() if path.name.startswith("run-") and path.is_dir() and not path.is_symlink()),
        key=lambda path: path.name,
    )


def _plan_selection(
    plan_path: Path,
    full_build: bool,
    shard_index: int,
) -> tuple[str, str | None]:
    try:
        raw = plan_path.read_bytes()
        plan = json.loads(raw)
    except (OSError, UnicodeDecodeError, json.JSONDecodeError):
        return "indeterminate", None
    if not isinstance(plan, dict):
        return "indeterminate", hashlib.sha256(raw).hexdigest()
    if type(plan.get("schema_version")) is not int or plan.get("schema_version") != 1:
        return "indeterminate", hashlib.sha256(raw).hexdigest()
    package_entries = plan.get("packages")
    if not isinstance(package_entries, list):
        return "indeterminate", hashlib.sha256(raw).hexdigest()
    known = {
        item.get("name")
        for item in package_entries
        if isinstance(item, dict) and isinstance(item.get("name"), str)
    }
    if (
        len(known) != len(package_entries)
        or "affected_packages" not in plan
        or type(plan.get("force")) is not bool
    ):
        return "indeterminate", hashlib.sha256(raw).hexdigest()
    top_level_packages = plan.get("affected_packages")
    if top_level_packages is not None and (
        not isinstance(top_level_packages, list)
        or any(not isinstance(item, str) for item in top_level_packages)
        or len(set(top_level_packages)) != len(top_level_packages)
        or not set(top_level_packages) <= known
    ):
        return "indeterminate", hashlib.sha256(raw).hexdigest()
    if shard_index >= 0:
        if full_build or plan.get("force") is True:
            if plan.get("force") is not True:
                return "indeterminate", hashlib.sha256(raw).hexdigest()
            shard_key = "shards"
        else:
            if plan.get("pr_sharding_selected") is not True:
                return "indeterminate", hashlib.sha256(raw).hexdigest()
            packages = plan.get("affected_packages")
            if not isinstance(packages, list) or any(not isinstance(item, str) for item in packages):
                return "indeterminate", hashlib.sha256(raw).hexdigest()
            shard_key = "pr_shards"
        shards = plan.get(shard_key)
        if not isinstance(shards, list):
            return "indeterminate", hashlib.sha256(raw).hexdigest()
        matching = [
            shard for shard in shards
            if isinstance(shard, dict) and type(shard.get("index")) is int and shard.get("index") == shard_index
        ]
        if len(matching) != 1:
            return "indeterminate", hashlib.sha256(raw).hexdigest()
        package_names = matching[0].get("package_names")
        if (
            not isinstance(package_names, list)
            or any(not isinstance(item, str) for item in package_names)
            or len(set(package_names)) != len(package_names)
            or not set(package_names) <= known
        ):
            return "indeterminate", hashlib.sha256(raw).hexdigest()
        selection = "selected" if "rust/board-vm-bluetooth" in package_names else "none"
    elif full_build or shard_index != -1:
        return "indeterminate", hashlib.sha256(raw).hexdigest()
    else:
        packages = top_level_packages
        overrides = plan.get("platform_overrides", {})
        if not isinstance(overrides, dict):
            return "indeterminate", hashlib.sha256(raw).hexdigest()
        if "darwin" in overrides:
            state = overrides["darwin"]
            if not isinstance(state, dict) or "affected_packages" not in state:
                return "indeterminate", hashlib.sha256(raw).hexdigest()
            packages = state["affected_packages"]
        if packages is not None and (
            not isinstance(packages, list)
            or any(not isinstance(item, str) for item in packages)
            or len(set(packages)) != len(packages)
            or not set(packages) <= known
        ):
            return "indeterminate", hashlib.sha256(raw).hexdigest()
        if plan.get("force") is True or packages is None:
            selection = "selected" if "rust/board-vm-bluetooth" in known else "none"
        else:
            selection = "selected" if "rust/board-vm-bluetooth" in packages else "none"
    return selection, hashlib.sha256(raw).hexdigest()


def inventory(
    repo: Path,
    plan_path: Path,
    checkout_head: str,
    full_build: str,
    shard_index: str,
    boundary_path: Path,
    github_output: Path | None,
) -> int:
    if not HEAD_RE.fullmatch(checkout_head):
        raise ReceiptError("actual checkout HEAD is not a full 40-character object ID")
    if full_build not in {"true", "false"}:
        raise ReceiptError("full-build selector must be exactly true or false")
    try:
        parsed_shard_index = int(shard_index)
    except ValueError:
        raise ReceiptError("matrix shard index must be an integer") from None
    selection, plan_sha256 = _plan_selection(plan_path, full_build == "true", parsed_shard_index)
    existing = [path.name for path in _attempt_dirs(repo)]
    boundary = {
        "schema": BOUNDARY_SCHEMA,
        "checkout_head": checkout_head,
        "selection": selection,
        "plan_path": str(plan_path),
        "plan_sha256": plan_sha256,
        "full_build": full_build == "true",
        "preexisting_attempts": existing,
    }
    boundary_path.parent.mkdir(parents=True, exist_ok=True)
    boundary_path.write_text(json.dumps(boundary, sort_keys=True) + "\n", encoding="utf-8")
    if github_output is not None:
        with github_output.open("a", encoding="utf-8") as handle:
            handle.write(f"selection={selection}\n")
    print(f"BLE waiter controller selection: {selection}")
    return 0


def _copy_regular(source: Path, destination: Path) -> bool:
    if source.is_symlink() or not source.is_file():
        return False
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)
    return True


def _stage_attempt(attempt: Path, destination: Path) -> None:
    if attempt.is_symlink() or not attempt.is_dir():
        raise ReceiptError(f"fresh attempt is not a regular directory: {attempt.name}")
    for name in sorted(RECEIPT_JSON):
        _copy_regular(attempt / name, destination / name)
    commands = attempt / "commands"
    if commands.exists():
        if commands.is_symlink() or not commands.is_dir():
            raise ReceiptError("controller commands path is not a regular directory")
        for command in sorted(commands.iterdir(), key=lambda path: path.name):
            if command.suffix == ".json" and not command.is_symlink() and command.is_file():
                _copy_regular(command, destination / "commands" / command.name)


def _correlate_control(
    direct: dict[str, Any],
    nested: dict[str, Any],
    outer: dict[str, Any],
    label: str,
    expected_marker: str,
    expected_code: int,
    mutant: bool,
) -> None:
    for field in CONTROL_FIELDS:
        if direct.get(field) != nested.get(field):
            raise ReceiptError(f"{label} control fields disagree between direct and latest receipts: {field}")
    if direct.get("run_label") != label or direct.get("mutant") is not mutant:
        raise ReceiptError(f"{label} control label or mutant role is inconsistent")
    argv = direct.get("argv")
    if not isinstance(argv, list) or len(argv) != 2 or argv[1] != "--deadline-exit-control":
        raise ReceiptError(f"{label} control argv does not invoke the existing native test target")
    if not isinstance(argv[0], str) or argv[0] != outer.get("artifact_path"):
        raise ReceiptError(f"{label} control argv does not match its selected Cargo artifact")
    if direct.get("executable_sha256_before_execution") != outer.get("artifact_sha256_before_execution"):
        raise ReceiptError(f"{label} control hash does not match its selected Cargo artifact")
    if direct.get("status") != "completed" or direct.get("returncode") != expected_code:
        raise ReceiptError(f"{label} child exit status is not the expected ordinary completion")
    if direct.get("timed_out") is not False or direct.get("launch_error") is not None:
        raise ReceiptError(f"{label} child timed out or failed to launch")
    if direct.get("binary_unchanged_during_execution") is not True:
        raise ReceiptError(f"{label} executable changed during control execution")
    before = direct.get("executable_sha256_before_execution")
    after = direct.get("executable_sha256_after_execution")
    if not isinstance(before, str) or not HASH_RE.fullmatch(before) or before != after:
        raise ReceiptError(f"{label} executable hash is absent or inconsistent")
    stdout = direct.get("stdout")
    stderr = direct.get("stderr")
    if not isinstance(stdout, str) or not isinstance(stderr, str):
        raise ReceiptError(f"{label} child stdout or stderr is missing")
    marker_lines = [
        line for line in stdout.splitlines()
        if "BVMS58_DEADLINE_EXIT_CONTROL=" in line
    ]
    if marker_lines != [expected_marker]:
        raise ReceiptError(f"{label} control did not emit exactly its expected marker")
    if "BVMS58_DEADLINE_EXIT_CONTROL=" in stderr:
        raise ReceiptError(f"{label} emitted a control marker on stderr")


def _qualify_attempt(attempt: Path, checkout_head: str) -> None:
    run_state = _read_json(attempt / "run-state.json")
    latest = _read_json(attempt / "latest.json")
    input_manifest = _read_json(attempt / "input-manifest-prebuild.json")
    match = ATTEMPT_RE.fullmatch(attempt.name)
    if match is None or run_state.get("attempt") != match.group(1):
        raise ReceiptError("run-state attempt does not match the fresh directory basename")
    if run_state.get("status") != "pass":
        raise ReceiptError("controller run-state is not pass")
    if input_manifest.get("candidate_commit") != checkout_head:
        raise ReceiptError("prebuild source manifest does not name the actual checkout HEAD")
    input_status_hash = input_manifest.get("candidate_checkout_status_sha256")
    before_status_hash = latest.get("candidate_checkout_status_sha256_before")
    after_status_hash = latest.get("candidate_checkout_status_sha256_after")
    if (
        not isinstance(input_status_hash, str)
        or input_status_hash != before_status_hash
        or input_status_hash != after_status_hash
    ):
        raise ReceiptError("candidate checkout status hashes do not agree across retained receipts")
    status_bytes = input_manifest.get("candidate_checkout_status")
    if (
        not isinstance(status_bytes, str)
        or status_bytes
        or hashlib.sha256(status_bytes.encode("utf-8")).hexdigest() != input_status_hash
    ):
        raise ReceiptError("prebuild candidate checkout status does not match its retained hash")
    if latest.get("schema") != "BVMS58-native-waiter-control-v2" or latest.get("status") != "PASS":
        raise ReceiptError("latest controller receipt is not a passing native waiter control")
    if latest.get("candidate_commit") != checkout_head:
        raise ReceiptError("latest controller receipt does not name the actual checkout HEAD")
    runs = latest.get("runs")
    if not isinstance(runs, list) or len(runs) != 2:
        raise ReceiptError("latest controller receipt does not contain exactly two controls")
    by_name: dict[str, dict[str, Any]] = {}
    for run in runs:
        if not isinstance(run, dict) or not isinstance(run.get("name"), str):
            raise ReceiptError("latest controller run entry is malformed")
        name = run["name"]
        if name in by_name:
            raise ReceiptError("latest controller receipt repeats a control label")
        by_name[name] = run
    if set(by_name) != {"baseline", "mutant"}:
        raise ReceiptError("latest controller receipt is missing baseline or mutant")
    required = {
        "admitted-supervisor.json",
        "artifact-baseline.json",
        "artifact-mutant.json",
        "input-manifest-prebuild.json",
        "latest.json",
        "metadata-baseline.json",
        "metadata-canonical.json",
        "metadata-mutant.json",
        "phase-inputs-before-cargo.json",
        "run-state.json",
        "source-manifest-baseline-prebuild.json",
        "source-manifest-canonical-prebuild.json",
        "source-manifest-mutant-prebuild.json",
        "source-manifest-baseline.json",
        "source-manifest-mutant.json",
    }
    missing = sorted(name for name in required if not (attempt / name).is_file())
    if missing:
        raise ReceiptError("fresh passing attempt is missing retained source/tool receipts: " + ", ".join(missing))
    postbuild_manifests = {}
    for label in ("canonical", "baseline", "mutant"):
        _read_json(attempt / f"metadata-{label}.json")
        prebuild_rows = _read_json_value(attempt / f"source-manifest-{label}-prebuild.json")
        if not isinstance(prebuild_rows, list) or not prebuild_rows:
            raise ReceiptError(f"{label} prebuild source manifest is not a row list")
    for label in ("baseline", "mutant"):
        postbuild_rows = _read_json_value(attempt / f"source-manifest-{label}.json")
        if not isinstance(postbuild_rows, list) or not postbuild_rows:
            raise ReceiptError(f"{label} source manifest is not a row list")
        postbuild_manifests[label] = postbuild_rows
    phase_inputs = _read_json(attempt / "phase-inputs-before-cargo.json")
    if phase_inputs.get("candidate_commit") != checkout_head:
        raise ReceiptError("Cargo command plan does not name the actual checkout HEAD")
    command_dir = attempt / "commands"
    if command_dir.is_symlink() or not command_dir.is_dir():
        raise ReceiptError("successful attempt is missing its command receipts")
    command_files = [path for path in command_dir.iterdir() if path.suffix == ".json" and not path.is_symlink()]
    if not command_files:
        raise ReceiptError("successful attempt has no retained command receipts")
    for path in command_files:
        _read_json(path)
    baseline = _read_json(attempt / "control-baseline.json")
    mutant = _read_json(attempt / "control-mutant.json")
    artifact_baseline = _read_json(attempt / "artifact-baseline.json")
    artifact_mutant = _read_json(attempt / "artifact-mutant.json")
    for label, artifact, control in (
        ("baseline", artifact_baseline, baseline),
        ("mutant", artifact_mutant, mutant),
    ):
        copy_info = by_name[label].get("copy")
        if not isinstance(copy_info, dict) or copy_info.get("source_manifest") != postbuild_manifests[label]:
            raise ReceiptError(f"{label} retained source manifest differs from latest receipt")
        if artifact.get("feature_argument") != "macos-no-radio-tests":
            raise ReceiptError(f"{label} artifact does not name the existing no-radio feature")
        if "board-vm-bluetooth" not in str(artifact.get("package_id", "")):
            raise ReceiptError(f"{label} Cargo artifact belongs to another package")
        target = artifact.get("target")
        if not isinstance(target, dict) or target.get("name") != "macos_no_radio":
            raise ReceiptError(f"{label} artifact does not name the existing native test target")
        if artifact.get("sha256_before_execution") != control.get("executable_sha256_before_execution"):
            raise ReceiptError(f"{label} artifact and control hashes do not agree")
        if artifact.get("package_id") != by_name[label].get("artifact_package_id"):
            raise ReceiptError(f"{label} retained artifact package differs from latest receipt")
        if artifact.get("retained_sha256") != artifact.get("sha256_before_execution"):
            raise ReceiptError(f"{label} retained Cargo artifact hash is inconsistent")
    _correlate_control(
        baseline,
        by_name["baseline"].get("control", {}),
        by_name["baseline"],
        "baseline",
        PASS_MARKER,
        0,
        False,
    )
    _correlate_control(
        mutant,
        by_name["mutant"].get("control", {}),
        by_name["mutant"],
        "mutant",
        FAIL_MARKER,
        1,
        True,
    )


def stage(
    repo: Path,
    boundary_path: Path,
    checkout_head: str,
    build_outcome: str,
    output_dir: Path,
    github_output: Path | None = None,
) -> int:
    if not HEAD_RE.fullmatch(checkout_head):
        raise ReceiptError("actual checkout HEAD is not a full 40-character object ID")
    boundary = _read_json(boundary_path)
    if boundary.get("schema") != BOUNDARY_SCHEMA:
        raise ReceiptError("workflow boundary schema is missing or invalid")
    if boundary.get("checkout_head") != checkout_head:
        raise ReceiptError("workflow boundary HEAD differs from the actual checkout")
    selection = boundary.get("selection")
    if selection == "none":
        print("BLE waiter controller was not selected; no native receipt is required.")
        return 0
    if selection not in {"selected", "indeterminate"}:
        raise ReceiptError("workflow selection is missing or malformed")
    parent = output_dir.parent
    if parent.is_symlink() or not parent.is_dir():
        raise ReceiptError("staging directory parent must be an existing real directory")
    try:
        output_dir.mkdir(mode=0o700)
    except FileExistsError as error:
        raise ReceiptError("staging directory must be newly created for this job") from error
    info = output_dir.lstat()
    if (
        not stat.S_ISDIR(info.st_mode)
        or info.st_uid != os.geteuid()
        or stat.S_IMODE(info.st_mode) != 0o700
    ):
        raise ReceiptError("staging directory is not private to the current runner user")
    if not _copy_regular(boundary_path, output_dir / "workflow-boundary.json"):
        raise ReceiptError("cannot stage workflow boundary as a regular file")
    preexisting = boundary.get("preexisting_attempts")
    if not isinstance(preexisting, list) or any(not isinstance(item, str) for item in preexisting):
        raise ReceiptError("workflow boundary attempt inventory is malformed")
    old = set(preexisting)
    fresh = [path for path in _attempt_dirs(repo) if path.name not in old]
    staged_attempts = []
    for attempt in fresh:
        staged = output_dir / "attempts" / attempt.name
        _stage_attempt(attempt, staged)
        staged_attempts.append(staged)
    _set_upload_ready(github_output)
    if selection == "indeterminate":
        raise ReceiptError("build-plan selection is indeterminate; cannot treat it as a no-match")
    if build_outcome != "success":
        print(f"BLE waiter receipts staged as partial because the build outcome was {build_outcome}.")
        return 0
    if len(staged_attempts) != 1 or ATTEMPT_RE.fullmatch(staged_attempts[0].name) is None:
        raise ReceiptError("selected successful build must produce exactly one fresh run-<uuid> attempt")
    _qualify_attempt(staged_attempts[0], checkout_head)
    print("Selected successful macOS BLE build has matching baseline and mutant receipts.")
    return 0


def _set_upload_ready(github_output: Path | None) -> None:
    """Expose only a fully written, private stage to the workflow uploader."""
    if github_output is None:
        return
    try:
        with github_output.open("a", encoding="utf-8") as handle:
            handle.write("upload_ready=true\n")
    except OSError as error:
        raise ReceiptError(f"cannot record upload readiness: {error}") from error


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)
    before = subparsers.add_parser("inventory")
    before.add_argument("--repo", type=Path, required=True)
    before.add_argument("--plan", type=Path, required=True)
    before.add_argument("--checkout-head", required=True)
    before.add_argument("--full-build", required=True)
    before.add_argument("--shard-index", required=True)
    before.add_argument("--boundary", type=Path, required=True)
    before.add_argument("--github-output", type=Path, required=True)
    after = subparsers.add_parser("stage")
    after.add_argument("--repo", type=Path, required=True)
    after.add_argument("--boundary", type=Path, required=True)
    after.add_argument("--checkout-head", required=True)
    after.add_argument("--build-outcome", required=True)
    after.add_argument("--output-dir", type=Path, required=True)
    after.add_argument("--github-output", type=Path)
    return parser


def main(argv: list[str] | None = None) -> int:
    args = _parser().parse_args(argv)
    try:
        if args.command == "inventory":
            return inventory(
                args.repo,
                args.plan,
                args.checkout_head,
                args.full_build,
                args.shard_index,
                args.boundary,
                args.github_output,
            )
        return stage(
            args.repo,
            args.boundary,
            args.checkout_head,
            args.build_outcome,
            args.output_dir,
            args.github_output,
        )
    except ReceiptError as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())

