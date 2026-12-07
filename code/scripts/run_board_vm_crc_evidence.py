#!/usr/bin/env python3
"""Run Board VM CRC Warrant evidence into a fresh temp manifest and compare it.

The checked-in manifest is the reviewed baseline. A successful cargo process is
not enough: this driver requires a newly created output file and compares its
raw bytes to the exact manifest committed at HEAD. The tracked receipt is never
opened for writing by this command.
"""
from __future__ import annotations

import argparse
import os
import sys
import tempfile
from collections.abc import Sequence
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from warrant_negctl import run_command

MANIFEST_REL = "code/packages/rust/board-vm-protocol/evidence/test-manifest.json"
PACKAGE = "board-vm-protocol"


def evidence_argv(package: str = PACKAGE) -> list[str]:
    return ["cargo", "test", "--locked", "-q", "-p", package, "--test", "warrant_evidence"]


def fresh_manifest_run(
    baseline: bytes,
    argv: Sequence[str],
    cwd: Path,
    *,
    temp_parent: Path | None = None,
    runner=run_command,
    prefix: str = "board-vm-crc-evidence-",
) -> tuple[bool, str]:
    """Run with an absent unique output and accept only exact newly written bytes."""
    try:
        # Some CI system-temp spellings contain symlinked ancestors (notably
        # macOS /var/folders). The Rust manifest writer correctly refuses such
        # parents, so give it the canonical spelling of the selected temp root.
        # The temporary child remains unique and exclusively owned as before.
        selected_temp_parent = (
            Path(tempfile.gettempdir()) if temp_parent is None else temp_parent
        )
        canonical_temp_parent = selected_temp_parent.resolve(strict=True)
        if not canonical_temp_parent.is_dir():
            return False, "temporary parent is not an existing directory"
        with tempfile.TemporaryDirectory(
            prefix=prefix,
            dir=canonical_temp_parent,
        ) as temp_name:
            output = Path(temp_name) / "test-manifest.json"
            if output.exists():
                return False, "fresh output unexpectedly existed before child launch"
            env = os.environ.copy()
            env.pop("WARRANT_EVIDENCE_FAULT", None)
            env.pop("WARRANT_EVIDENCE_FILTER", None)
            env["WARRANT_EVIDENCE_OUT"] = str(output)
            code, stdout, stderr, launch_error, timed_out = runner(
                argv,
                timeout=300,
                cwd=str(cwd),
                env=env,
            )
            if launch_error is not None:
                return False, f"could not launch evidence command: {launch_error}"
            if timed_out:
                return False, "evidence command timed out; process tree was terminated"
            if code != 0:
                return False, f"evidence command exited {code}\n{stdout}\n{stderr}"
            if not output.is_file() or output.is_symlink():
                return False, "evidence command did not create a regular fresh manifest"
            actual = output.read_bytes()
            if actual != baseline:
                return False, "fresh run manifest bytes differ from the committed HEAD baseline"
            return True, "fresh run manifest matches the committed HEAD baseline byte-for-byte"
    except (OSError, RuntimeError) as error:
        return False, f"cannot create, read, or clean fresh evidence output: {error}"


def exact_baseline_bytes(decoded: str) -> bytes | None:
    """Fail closed unless run_command's text decode is losslessly ASCII."""
    try:
        return decoded.encode("ascii", errors="strict")
    except UnicodeEncodeError:
        return None


def committed_baseline(
    repo_root: Path,
    manifest_rel: str = MANIFEST_REL,
) -> tuple[bytes | None, str]:
    code, stdout, stderr, launch_error, timed_out = run_command(
        ["git", "show", f"HEAD:{manifest_rel}"],
        timeout=30,
        cwd=str(repo_root),
        env=os.environ.copy(),
    )
    if launch_error is not None:
        return None, f"cannot read committed baseline: {launch_error}"
    if timed_out:
        return None, "git show timed out while reading committed baseline"
    if code != 0:
        return None, f"git show failed ({code}): {stderr.strip()}"
    baseline = exact_baseline_bytes(stdout)
    if baseline is None:
        return None, "committed evidence manifest is not strict ASCII; raw baseline bytes cannot be reconstructed"
    return baseline, ""


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args()
    repo_root = Path(__file__).resolve().parents[2]
    rust_root = repo_root / "code" / "packages" / "rust"
    baseline, error = committed_baseline(repo_root)
    if baseline is None:
        print(error, file=sys.stderr)
        return 1
    ok, detail = fresh_manifest_run(baseline, evidence_argv(), rust_root)
    print(f"CRC Warrant evidence: {detail}", file=sys.stdout if ok else sys.stderr)
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
