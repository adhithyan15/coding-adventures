"""Trusted-main pilot correspondence entry; never execute candidate packaging.

The workflow owns source revision/version and trusted Git metadata. Matching
an artifact to an unauthorized caller's own expected source grants no authority.
This entry checks export correspondence only; F13 remains unavailable.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

# -I deliberately excludes script/cwd/PYTHONPATH imports. Only the resolved
# trusted-main sibling directory is added, never the candidate checkout.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from release_gate import GateError, inspect_artifact
from ver35_candidate import CandidateError, _validate_metadata
from ver35_export import ExportError, check_codec_export
from ver35_source import GitObjects, SourceError, admit_codec_source

SCHEMA = "ver35-export-correspondence-v1"


class JudgeError(Exception):
    """Fixed refusal without paths, payloads or underlying tool errors."""


def judge_export(*, package, version, source_revision, artifact, git_dir):
    if package != "code/packages/rust/wasm-leb128":
        raise JudgeError("unsupported data-only export profile")
    try:
        _validate_metadata("rust/wasm-leb128", version, "https://crates.io", source_revision)
        inspected = inspect_artifact(Path(artifact), expected_root=f"wasm-leb128-{version}")
        with GitObjects(git_dir) as reader:
            source = admit_codec_source(source_revision, reader)
        check_codec_export(inspected.members, source, revision=source_revision, version=version)
    except (CandidateError, GateError, SourceError, ExportError, OSError, ValueError, TypeError):
        raise JudgeError("pilot export correspondence refused") from None
    return {
        "schema": SCHEMA, "package": "rust/wasm-leb128", "version": version,
        "source_revision": source_revision,
        "artifact": {"sha256": inspected.sha256, "length": inspected.length},
        "correspondence": "matched", "eligibility": "not-evaluated",
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("package", "version", "source-revision", "artifact", "git-dir"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = judge_export(**vars(args))
    except JudgeError as error:
        print(json.dumps({"schema": SCHEMA, "correspondence": "refused",
                          "reason": str(error), "eligibility": "not-evaluated"}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
