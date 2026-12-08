#!/usr/bin/env python3
"""Kill focused mutations to live-table admission and ownership transfer."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SET_SOURCE = PACKAGE / "set.go"
CANDIDATE_SOURCE = PACKAGE / "candidate.go"
GO = os.environ.get("GO", "go")


def mutation(
	name: str,
	old: str,
	new: str,
	test: str,
	marker: str,
	source_path: Path = SET_SOURCE,
) -> None:
	source = source_path.read_text(encoding="utf-8")
	if source.count(old) != 1:
		raise SystemExit(f"{name}: source anchor is not unique")
	with tempfile.TemporaryDirectory(prefix="leveldb-live-set-mutant-") as temporary:
		root = Path(temporary)
		mutant = root / source_path.name
		overlay = root / "overlay.json"
		mutant.write_text(source.replace(old, new, 1), encoding="utf-8")
		overlay.write_text(json.dumps({"Replace": {str(source_path): str(mutant)}}), encoding="utf-8")
		result = subprocess.run(
			[GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{test}$", "./..."],
			cwd=PACKAGE,
			text=True,
			stdout=subprocess.PIPE,
			stderr=subprocess.STDOUT,
			check=False,
			timeout=90,
		)
		if result.returncode == 0 or marker not in result.stdout:
			print(result.stdout, file=sys.stderr)
			raise SystemExit(f"{name}: focused witness did not kill mutant")
		print(f"PASS {name}")


mutation(
	"skip-number-and-size-bound-before-read",
	"if file.FileSize != entry.binding.DeclaredSize {",
	"if false && file.FileSize != entry.binding.DeclaredSize {",
	"TestOpenAndLookupUseHeldOwnersAndCheckExtentBeforeReads",
	"extent error=",
)
mutation(
	"close-forward-instead-of-reverse",
	"func closeReverse(ordered []heldTable) error {\n\tvar first error\n\tfor index := len(ordered) - 1; index >= 0; index-- {\n\t\tif err := ordered[index].table.Close(); err != nil && first == nil {\n\t\t\tfirst = err\n\t\t}\n\t}\n\treturn first\n}",
	"func closeReverse(ordered []heldTable) error {\n\tvar first error\n\tfor index := 0; index < len(ordered); index++ {\n\t\tif err := ordered[index].table.Close(); err != nil && first == nil {\n\t\t\tfirst = err\n\t\t}\n\t}\n\treturn first\n}",
	"TestCloseContinuesAndMemoizesFirstReverseError",
	"first close result=",
)
mutation(
	"admit-lookups-after-set-close",
	"if state.closed {\n\t\treturn storageleveldbtablepoint.Result{}, fs.ErrClosed\n\t}",
	"if false && state.closed {\n\t\treturn storageleveldbtablepoint.Result{}, fs.ErrClosed\n\t}",
	"TestOpenAndLookupUseHeldOwnersAndCheckExtentBeforeReads",
	"closed lookup error=",
)
mutation(
	"replace-primary-add-refusal-with-abort-error",
	"if _, exists := owner.byNumber[binding.Number]; exists {\n\t\towner.mu.RUnlock()\n\t\t_ = candidate.Abort()\n\t\treturn Candidate{}, ErrDuplicateFileNumber\n\t}",
	"if _, exists := owner.byNumber[binding.Number]; exists {\n\t\towner.mu.RUnlock()\n\t\treturn Candidate{}, candidate.Abort()\n\t}",
	"TestAddDuplicateRefusalSurvivesLosingCandidateCloseError",
	"duplicate refusal replaced by candidate close error:",
	CANDIDATE_SOURCE,
)
mutation(
	"skip-set-recheck-before-candidate-install",
	"if _, exists := owner.byNumber[prepared.binding.Number]; exists {\n\t\treturn ErrDuplicateFileNumber\n\t}",
	"if false {\n\t\treturn ErrDuplicateFileNumber\n\t}",
	"TestConcurrentPreparedDuplicatesHaveOneCustodianAfterInstall",
	"duplicate candidate install=",
	CANDIDATE_SOURCE,
)
mutation(
	"adopt-candidate-after-set-close",
	"if owner.closed {\n\t\treturn fs.ErrClosed\n\t}",
	"if false {\n\t\treturn fs.ErrClosed\n\t}",
	"TestInstallRefusalLeavesCandidateForCallerAbort",
	"closed install=",
	CANDIDATE_SOURCE,
)
mutation(
	"accept-candidate-from-another-set",
	"if candidate.state.owner != set.state {\n\t\treturn ErrCandidateOwner\n\t}",
	"if false {\n\t\treturn ErrCandidateOwner\n\t}",
	"TestCandidateForAnotherSetDoesNotGetConsumed",
	"cross-set install=",
	CANDIDATE_SOURCE,
)
mutation(
	"perform-file-read-during-install",
	"owner := set.state\n\towner.mu.Lock()",
	"_, _ = prepared.table.Lookup(nil, 0)\n\towner := set.state\n\towner.mu.Lock()",
	"TestPrepareHoldsVerifiedTableUntilInstallAndInstallDoesNoFileIO",
	"Install performed file I/O:",
	CANDIDATE_SOURCE,
)
mutation(
	"abort-installed-candidate-owned-by-set",
	"if prepared.disposition != candidatePending {\n\t\t\tprepared.mu.Unlock()\n\t\t\treturn\n\t\t}",
	"if prepared.disposition == candidateInstalled {\n\t\t\tprepared.owner.mu.RLock()\n\t\t\tindex := prepared.owner.byNumber[prepared.binding.Number]\n\t\t\ttable := prepared.owner.ordered[index].table\n\t\t\tprepared.owner.mu.RUnlock()\n\t\t\tprepared.mu.Unlock()\n\t\t\tprepared.abortErr = table.Close()\n\t\t\treturn\n\t\t}\n\t\tif prepared.disposition != candidatePending {\n\t\t\tprepared.mu.Unlock()\n\t\t\treturn\n\t\t}",
	"TestPrepareHoldsVerifiedTableUntilInstallAndInstallDoesNoFileIO",
	"installed table closed by candidate Abort:",
	CANDIDATE_SOURCE,
)
