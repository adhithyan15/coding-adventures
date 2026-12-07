#!/usr/bin/env python3
"""Run the real CRC Warrant table/examples against an isolated source mutant.

This is a bounded semantic negative control, not a verifier. It copies the
protocol package and its local test dependencies into an exclusively owned
system-temporary directory, changes exactly one polynomial literal, and runs
the unchanged generated public-export harness. Success requires the actual run
manifest and named TAP failures to establish semantic discrimination.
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
import tempfile
from pathlib import Path
from collections.abc import Sequence

sys.path.insert(0, str(Path(__file__).resolve().parent))
from warrant_negctl import judge, run_command  # existing strict TAP/process-tree support

MANIFEST_REL = "code/packages/rust/board-vm-protocol/evidence/test-manifest.json"
SPEC_REL = "code/specs/board-vm-protocol.warrant"
PACKAGE = "board-vm-protocol"
EXPECTED_TABLE = "warrant/board_vm_protocol/table/crc16_singletons"
EXPECTED_EXAMPLE = "warrant/board_vm_protocol/example/crc16_check"
SOURCE_OLD = "crc = (crc << 1) ^ 0x1021;"
SOURCE_NEW = "crc = (crc << 1) ^ 0x1020;"
APPROVED_TABLE_SHA256 = "cc1e0a9f302806adf37ef49a5038eda063bea2402b034ae3472766d8dffa3ba1"
MANIFEST_WRITE_DIAGNOSTIC = "warrant: cannot write evidence manifest"


def mutate_source(source: str) -> str:
    """Change exactly the production polynomial assignment or refuse safely."""
    count = source.count(SOURCE_OLD)
    if count != 1:
        raise ValueError(f"expected one CRC polynomial anchor, found {count}")
    return source.replace(SOURCE_OLD, SOURCE_NEW, 1)


def named_failure(output: str, test_id: str) -> bool:
    """Require a specific TAP semantic failure in stdout."""
    pattern = re.compile(rf"^not ok [0-9]+ - {re.escape(test_id)}\s*$", re.MULTILINE)
    return pattern.search(output) is not None


def semantic_problems(returncode: int, stdout: str, stderr: str) -> list[str]:
    """Use the established strict example judge and exact stdout table point."""
    problems = judge(returncode, stdout, stderr, EXPECTED_EXAMPLE)
    if not named_failure(stdout, EXPECTED_TABLE):
        problems.append("required named table TAP failure was absent from stdout")
    return problems


def assertion_failure_problems(returncode: int, stdout: str, stderr: str) -> list[str]:
    """Require the generated executable's assertion-failure status and path-free stderr."""
    problems = []
    if returncode != 1:
        problems.append(f"generated harness assertion failure exited {returncode}, expected 1")
    if MANIFEST_WRITE_DIAGNOSTIC in stderr:
        problems.append("ordinary assertion failure emitted the manifest-write error diagnostic")
    problems.extend(semantic_problems(returncode, stdout, stderr))
    return problems


def valid_source_hash(value: object) -> bool:
    return isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value) is not None



def _is_link_or_reparse(metadata: os.stat_result) -> bool:
    if stat.S_ISLNK(metadata.st_mode):
        return True
    reparse = getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0x400)
    attributes = getattr(metadata, "st_file_attributes", 0)
    return bool(attributes & reparse)


def require_owned_regular_file(root: Path, target: Path) -> None:
    """Refuse links/reparse points in root, target, or any parent component."""
    root = Path(os.path.abspath(root))
    target = Path(os.path.abspath(target))
    try:
        relative = target.relative_to(root)
    except ValueError as error:
        raise ValueError("write target escapes its owned scratch root") from error
    root_metadata = root.lstat()
    if _is_link_or_reparse(root_metadata) or not stat.S_ISDIR(root_metadata.st_mode):
        raise ValueError("owned scratch package root is not a regular directory")
    current = root
    parts = relative.parts
    if not parts:
        raise ValueError("owned write target cannot be the package root")
    for index, part in enumerate(parts):
        current = current / part
        metadata = current.lstat()
        if _is_link_or_reparse(metadata):
            raise ValueError(f"scratch write path contains a symlink or reparse point: {current}")
        if index < len(parts) - 1:
            if not stat.S_ISDIR(metadata.st_mode):
                raise ValueError(f"scratch write parent is not a regular directory: {current}")
        elif not stat.S_ISREG(metadata.st_mode):
            raise ValueError(f"scratch write target is not a regular file: {current}")


def _replace_owned_file(root: Path, target: Path, content: bytes) -> None:
    """Atomically replace one validated owned regular file without following it."""
    require_owned_regular_file(root, target)
    parent = target.parent
    temporary: str | None = None
    try:
        with tempfile.NamedTemporaryFile(mode="wb", prefix=".board-vm-owned-", dir=parent, delete=False) as stream:
            temporary = stream.name
            stream.write(content)
            stream.flush()
            os.fsync(stream.fileno())
        # Recheck after the temporary file is written; os.replace replaces the
        # final directory entry rather than opening/following a final symlink.
        require_owned_regular_file(root, target)
        os.replace(temporary, target)
        temporary = None
    finally:
        if temporary is not None:
            try:
                os.unlink(temporary)
            except FileNotFoundError:
                pass


def copy_mutant_package(
    crate_dir: Path, mutant: Path, rust_root: Path, *,
    dependencies: Sequence[str] = ("sha256", "zeroize", "test-bootstrap"),
    source_mutator=mutate_source,
) -> None:
    """Copy the package and rewrite only validated, owned regular files."""
    shutil.copytree(crate_dir, mutant, ignore=shutil.ignore_patterns("target", ".git"), symlinks=True)
    for dependency in dependencies:
        shutil.copytree(
            rust_root / dependency,
            mutant.parent / dependency,
            ignore=shutil.ignore_patterns("target", ".git"),
            symlinks=True,
        )
    source_path = mutant / "src" / "lib.rs"
    manifest_path = mutant / "Cargo.toml"
    # Validate both targets and all their parent components before reading or
    # writing either one. This rejects links preserved by copytree(symlinks=True).
    require_owned_regular_file(mutant, source_path)
    require_owned_regular_file(mutant, manifest_path)
    source = source_path.read_text(encoding="utf-8")
    manifest = manifest_path.read_text(encoding="utf-8")
    rewritten_source = source_mutator(source).encode("utf-8")
    rewritten_manifest = (manifest + "\n[workspace]\n").encode("utf-8")
    _replace_owned_file(mutant, source_path, rewritten_source)
    _replace_owned_file(mutant, manifest_path, rewritten_manifest)


def source_sha256(src_dir: Path) -> str:
    """Reproduce `warrant-src-v1` framing over every regular `src/**/*.rs` file."""
    if src_dir.is_symlink() or not src_dir.is_dir():
        raise ValueError("src root must be a regular directory")
    pairs: list[tuple[bytes, bytes]] = []
    for current, dirs, files in os.walk(src_dir, followlinks=False):
        current_path = Path(current)
        for name in dirs + files:
            entry = current_path / name
            if entry.is_symlink():
                raise ValueError(f"source tree contains symlink: {entry}")
        for name in files:
            path = current_path / name
            if not name.endswith(".rs"):
                continue
            if not path.is_file():
                raise ValueError(f"Rust source is not a regular file: {path}")
            relative = path.relative_to(src_dir).as_posix().encode("utf-8", errors="strict")
            pairs.append((relative, path.read_bytes()))
    pairs.sort(key=lambda pair: pair[0])
    framed = bytearray(b"warrant-src-v1\0")
    framed.extend(len(pairs).to_bytes(8, "little"))
    for relative, content in pairs:
        framed.extend(len(relative).to_bytes(8, "little"))
        framed.extend(relative)
        framed.extend(len(content).to_bytes(8, "little"))
        framed.extend(content)
    return hashlib.sha256(framed).hexdigest()


def cargo_compile_argv(manifest_path: Path) -> list[str]:
    """Compile the generated target without letting Cargo run and remap its status."""
    return [
        "cargo", "test", "--offline", "--manifest-path", str(manifest_path),
        "--test", "warrant_evidence", "--no-run", "--message-format=json",
    ]


def evidence_executable(stdout: str) -> str | None:
    """Read Cargo's compiler-artifact stream and select the named test executable."""
    for line in stdout.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        target = message.get("target", {})
        executable = message.get("executable")
        if (
            message.get("reason") == "compiler-artifact"
            and target.get("name") == "warrant_evidence"
            and isinstance(executable, str)
        ):
            return executable
    return None


def _one_row(manifest: dict, test_id: str) -> dict | None:
    tests = manifest.get("tests")
    if not isinstance(tests, list):
        return None
    matches = [row for row in tests if isinstance(row, dict) and row.get("id") == test_id]
    return matches[0] if len(matches) == 1 else None


def manifest_problems(
    baseline: dict,
    mutant: dict,
    expected_source_hash: str,
    expected_spec_hash: str,
    table_keys: set[str],
) -> list[str]:
    """Require the mutant run to contain exact source and semantic table evidence."""
    problems: list[str] = []
    for key in ("schema", "warrant_version", "module", "spec", "spec_sha256", "evidence_seed"):
        if mutant.get(key) != baseline.get(key):
            problems.append(f"mutant manifest {key} differs from committed baseline")
    if mutant.get("spec_sha256") != expected_spec_hash:
        problems.append("mutant manifest spec_sha256 does not match the current Warrant bytes")
    actual_hash = mutant.get("source_sha256")
    if actual_hash != expected_source_hash or actual_hash == baseline.get("source_sha256"):
        problems.append("mutant manifest source_sha256 does not match independently framed mutant src/")

    table = _one_row(mutant, EXPECTED_TABLE)
    if table is None:
        problems.append("mutant manifest has no unique CRC singleton table row")
    else:
        if table.get("verdict") != "fail":
            problems.append("mutant table manifest row is not fail")
        if table.get("cases") != 256 or table.get("rows_pinned") != 256:
            problems.append("mutant table manifest does not report 256 cases and pinned rows")
        if table.get("table_sha256") != APPROVED_TABLE_SHA256:
            problems.append("mutant table manifest has the wrong pinned TFV SHA-256")
        failed_rows = table.get("failed_rows")
        if not isinstance(failed_rows, int) or isinstance(failed_rows, bool) or not 0 < failed_rows <= 256:
            problems.append("mutant table manifest has no positive failed_rows count")
        failed_ids = table.get("failed_ids")
        if not isinstance(failed_ids, list):
            problems.append("mutant table manifest failed_ids is missing or malformed")
        elif any(
            not isinstance(row_id, str)
            or (match := re.fullmatch(r"vectors/crc16_singletons/(byte-[0-9a-f]{2})", row_id)) is None
            or match.group(1) not in table_keys
            for row_id in failed_ids
        ):
            problems.append("mutant table manifest contains failed_ids outside the pinned fixture")

    example = _one_row(mutant, EXPECTED_EXAMPLE)
    if example is None:
        problems.append("mutant manifest has no unique published CRC example row")
    elif example.get("verdict") != "fail" or example.get("cases") != 1:
        problems.append("mutant published example manifest row is not a one-case failure")
    return problems


def _read_json(path: Path) -> dict:
    value = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(value, dict):
        raise ValueError("manifest top level must be an object")
    return value


def _table_keys(table_path: Path) -> set[str]:
    keys: set[str] = set()
    for line in table_path.read_text(encoding="ascii").splitlines()[2:]:
        key, separator, _rest = line.partition(" ")
        if not separator or not key or key in keys:
            raise ValueError("pinned TFV keys are missing or duplicated")
        keys.add(key)
    if len(keys) != 256:
        raise ValueError(f"expected 256 unique TFV keys, found {len(keys)}")
    return keys


def _committed_manifest(repo_root: Path, manifest_rel: str = MANIFEST_REL) -> dict:
    code, stdout, stderr, launch_error, timed_out = run_command(
        ["git", "show", f"HEAD:{manifest_rel}"],
        timeout=30,
        cwd=str(repo_root),
        env=os.environ.copy(),
    )
    if launch_error is not None or timed_out or code != 0:
        raise RuntimeError(f"cannot read committed baseline manifest: {launch_error or stderr or code}")
    value = json.loads(stdout)
    if not isinstance(value, dict):
        raise ValueError("committed manifest top level must be an object")
    return value


def canonical_owned_scratch_root(temp_name: str | Path) -> Path:
    """Resolve aliases on a unique temporary directory created by this helper."""
    root = Path(temp_name)
    if root.is_symlink() or not root.is_dir():
        raise ValueError("temporary scratch root is not a regular directory")
    try:
        return root.resolve(strict=True)
    except OSError as error:
        raise ValueError(f"temporary scratch root cannot be resolved: {error}") from error


def run_mutant(crate_dir: Path, *, temp_parent: Path | None = None) -> tuple[bool, str]:
    repo_root = crate_dir.parents[3]
    rust_root = repo_root / "code" / "packages" / "rust"
    try:
        baseline = _committed_manifest(repo_root)
        baseline_source = baseline.get("source_sha256")
        if not valid_source_hash(baseline_source):
            return False, "committed baseline source_sha256 is not 64 lowercase hexadecimal characters"
        if source_sha256(crate_dir / "src") != baseline_source:
            return False, "current production source differs from committed baseline; refresh the reviewed manifest first"
        spec_path = repo_root / SPEC_REL
        spec_hash = hashlib.sha256(spec_path.read_bytes()).hexdigest()
        if baseline.get("spec_sha256") != spec_hash:
            return False, "committed baseline spec_sha256 does not match current Warrant bytes"
        fixture = repo_root / "code" / "specs" / "fixtures" / "board-vm-crc16-v1" / "crc16-singletons.tfv"
        table_keys = _table_keys(fixture)
        if hashlib.sha256(fixture.read_bytes()).hexdigest() != APPROVED_TABLE_SHA256:
            return False, "singleton TFV bytes do not match the approved pin"
        baseline_table = _one_row(baseline, EXPECTED_TABLE)
        if (
            baseline_table is None
            or baseline_table.get("verdict") != "pass"
            or baseline_table.get("cases") != 256
            or baseline_table.get("rows_pinned") != 256
            or baseline_table.get("table_sha256") != APPROVED_TABLE_SHA256
        ):
            return False, "committed baseline manifest does not have the approved passing 256-row table"
        baseline_example = _one_row(baseline, EXPECTED_EXAMPLE)
        if baseline_example is None or baseline_example.get("verdict") != "pass":
            return False, "committed baseline manifest does not have one passing published example"
    except (OSError, ValueError, KeyError, TypeError, RuntimeError) as error:
        return False, f"cannot validate committed evidence inputs: {error}"

    with tempfile.TemporaryDirectory(prefix="board-vm-crc-mutant-", dir=temp_parent) as scratch_name:
        try:
            scratch = canonical_owned_scratch_root(scratch_name)
            mutant = scratch / "board-vm-protocol"
            copy_mutant_package(crate_dir, mutant, rust_root)
            mutant_source_hash = source_sha256(mutant / "src")
            manifest_path = mutant / "Cargo.toml"
            output_manifest = scratch / "mutant-test-manifest.json"
            if output_manifest.exists():
                return False, "mutant manifest output path was not fresh"
            env = os.environ.copy()
            env["CARGO_TARGET_DIR"] = str(scratch / "target")
            env["WARRANT_EVIDENCE_OUT"] = str(output_manifest)
            env.pop("WARRANT_EVIDENCE_FAULT", None)
            env.pop("WARRANT_EVIDENCE_FILTER", None)
            code, stdout, stderr, launch_error, timed_out = run_command(
                cargo_compile_argv(manifest_path),
                timeout=300,
                cwd=str(rust_root),
                env=env,
            )
            if launch_error is not None or timed_out:
                return False, f"mutant cargo process did not complete safely: {launch_error or 'timeout'}"
            if code != 0:
                return False, f"mutant evidence target did not compile (exit {code})\n{stdout}\n{stderr}"
            executable = evidence_executable(stdout)
            if executable is None:
                return False, f"Cargo did not report the generated evidence executable\n{stdout}\n{stderr}"
            code, stdout, stderr, launch_error, timed_out = run_command(
                [executable],
                timeout=30,
                cwd=str(rust_root),
                env=env,
            )
            if launch_error is not None or timed_out:
                return False, f"mutant executable did not complete safely: {launch_error or 'timeout'}"
            combined = stdout + "\n" + stderr
            tap_problems = assertion_failure_problems(code, stdout, stderr)
            if tap_problems:
                return False, "; ".join(tap_problems) + "\n" + combined[-6000:]
            if not output_manifest.is_file() or output_manifest.is_symlink():
                return False, "mutant run did not create a fresh regular manifest"
            mutant_manifest = _read_json(output_manifest)
            manifest_errors = manifest_problems(
                baseline,
                mutant_manifest,
                mutant_source_hash,
                spec_hash,
                table_keys,
            )
            if manifest_errors:
                return False, "; ".join(manifest_errors) + "\n" + combined[-6000:]
        except (OSError, ValueError, KeyError, TypeError, RuntimeError) as error:
            return False, f"isolated mutation run failed closed: {error}"
    return True, "mutant run hash matches independent source framing; table manifest and strict TAP show named semantic failures"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="run the isolated semantic mutant control")
    args = parser.parse_args()
    if not args.check:
        parser.error("--check is required")
    crate_dir = Path(__file__).resolve().parents[1] / "packages" / "rust" / "board-vm-protocol"
    ok, detail = run_mutant(crate_dir)
    print(f"CRC source mutation: {detail}", file=sys.stdout if ok else sys.stderr)
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
