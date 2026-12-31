"""Inert checks for the protected workflow's immutable input boundaries."""

import hashlib
import importlib.util
import unittest
from pathlib import Path
from unittest.mock import patch

source = Path(__file__).with_name("mosaic_protected_24349_dispatch.py")
if not source.is_file():
    source = Path(__file__).resolve().parents[1] / source.name
spec = importlib.util.spec_from_file_location("protected_dispatch", source)
dispatch = importlib.util.module_from_spec(spec)
spec.loader.exec_module(dispatch)

BASE, HEAD, MERGE, TREE = (letter * 40 for letter in "abcd")


class ProtectedDispatchTest(unittest.TestCase):
    def test_official_snapshot_binds_explicit_head_tree_and_order(self):
        repo = {"full_name": dispatch.REPO}
        replies = {
            "git/ref/heads/main": {"object": {"sha": BASE}},
            f"pulls/{dispatch.PR}": {
                "number": dispatch.PR, "state": "open", "mergeable": True,
                "base": {"ref": "main", "repo": repo, "sha": BASE},
                "head": {"repo": repo, "sha": HEAD}, "merge_commit_sha": MERGE,
            },
            f"git/commits/{MERGE}": {
                "sha": MERGE, "tree": {"sha": TREE}, "parents": [{"sha": BASE}, {"sha": HEAD}],
            },
        }
        snapshot = dispatch.official_snapshot(BASE, HEAD, TREE, replies.__getitem__)
        self.assertEqual(snapshot, {"base": BASE, "head": HEAD, "merge": MERGE, "tree": TREE})
        dispatch.verify_native(f"{MERGE} {TREE} {BASE} {HEAD}\n".encode(), snapshot)
        for expected_head, expected_tree in ((BASE, TREE), (HEAD, BASE)):
            with self.assertRaises(dispatch.EvidenceError):
                dispatch.official_snapshot(BASE, expected_head, expected_tree, replies.__getitem__)
        with self.assertRaises(dispatch.EvidenceError):
            dispatch.verify_native(f"{MERGE} {TREE} {HEAD} {BASE}\n".encode(), snapshot)
        replies[f"git/commits/{MERGE}"]["parents"].reverse()
        with self.assertRaises(dispatch.EvidenceError):
            dispatch.official_snapshot(BASE, HEAD, TREE, replies.__getitem__)

    def test_workflow_must_be_the_authenticated_base(self):
        dispatch.verify_workflow_identity(BASE, BASE)
        for workflow in (HEAD, ""):
            with self.subTest(workflow=workflow), self.assertRaises(dispatch.EvidenceError):
                dispatch.verify_workflow_identity(BASE, workflow)

    def test_cache_receipt_binds_source_subject_plan_and_archive_counts(self):
        snapshot = {"merge": MERGE, "tree": TREE}
        plan = b'{"fixture":"approved lock plan bytes"}'
        receipt = {
            "schema": "mosaic-cargo-cache-evidence-v1", "head": MERGE, "tree": TREE,
            "lock_plan_sha256": hashlib.sha256(plan).hexdigest(),
            "locks": 5, "archives": 384, "index_names": 342, "source": "crates.io-https",
        }
        dispatch.validate_cache_receipt(receipt, snapshot, plan)
        changes = {
            "schema": "wrong", "head": HEAD, "tree": BASE, "lock_plan_sha256": "0" * 64,
            "locks": 4, "archives": 383, "index_names": 341, "source": "offline-cache",
        }
        for key, value in changes.items():
            with self.subTest(key=key), self.assertRaises(dispatch.EvidenceError):
                dispatch.validate_cache_receipt({**receipt, key: value}, snapshot, plan)
        with self.assertRaises(dispatch.EvidenceError):
            dispatch.validate_cache_receipt({**receipt, "locks": 5.0}, snapshot, plan)
        with self.assertRaises(dispatch.EvidenceError):
            dispatch.validate_cache_receipt({**receipt, "extra": True}, snapshot, plan)
        with self.assertRaises(dispatch.EvidenceError):
            dispatch.validate_cache_receipt(receipt, snapshot, plan + b"\n")

    def test_tracks_cargo_inputs_and_rejects_links(self):
        row = f"100644 blob {BASE}".encode() + b"\t"
        records = (
            row + b"code/packages/rust/Cargo.lock",
            row + b"code/programs/rust/closurec/.cargo/config.toml",
            row + b"mise.toml",
            row + b"code/programs/rust/closurec/rust-toolchain.toml",
            row + b"code/programs/rust/closurec/main.rs",
        )
        self.assertEqual(dispatch.cargo_input_map(b"\0".join(records)), (list(records[:3]), [records[3]]))
        for mode in (b"120000", b"160000", b"100755"):
            with self.assertRaises(dispatch.EvidenceError):
                dispatch.cargo_input_map(mode + records[0][6:])

    def test_approved_cargo_profiles_still_require_exact_subject_rows(self):
        manifest = f"100644 blob {BASE}".encode() + b"\tCargo.toml\0"
        lock = f"100644 blob {HEAD}".encode() + b"\tCargo.lock\0"
        extra = f"100644 blob {TREE}".encode() + b"\trust-toolchain.toml\0"
        changed_manifest = manifest.replace(BASE.encode(), MERGE.encode())
        inventories = (manifest, lock + manifest, changed_manifest, lock + changed_manifest)
        profiles = [
            (len(dispatch.cargo_input_map(inventory)[0]), hashlib.sha256(inventory).hexdigest())
            for inventory in inventories
        ]
        snapshot = {"base": BASE, "merge": MERGE}

        with patch.object(dispatch, "APPROVED_INPUT_PROFILES", frozenset(profiles)):
            for inventory, (_, expected) in zip(inventories, profiles, strict=True):
                with patch.object(dispatch, "git", side_effect=(inventory + extra, inventory + extra)):
                    self.assertEqual(dispatch.approved_inputs(Path("/issuer"), Path("/subject"), snapshot), expected)
            for issuer, subject in (
                (lock, lock),
                (manifest, lock + manifest),
                (lock + manifest, manifest),
                (manifest, changed_manifest),
                (changed_manifest, manifest),
                (lock + changed_manifest, lock + manifest),
                (lock + changed_manifest, changed_manifest),
                (manifest + extra, manifest),
                (manifest, manifest + extra),
            ):
                with self.subTest(issuer=issuer, subject=subject):
                    with patch.object(dispatch, "git", side_effect=(issuer, subject)):
                        with self.assertRaises(dispatch.EvidenceError):
                            dispatch.approved_inputs(Path("/issuer"), Path("/subject"), snapshot)

    def test_validates_exact_requested_context_set(self):
        snapshot = {"merge": MERGE}
        contexts = [
            {"resolution_manifest": f"{program}/Cargo.toml",
             "resolution_target": dispatch.HOST if program != dispatch.CRATE else None,
             "head": MERGE, "crate": dispatch.CRATE, "module_source": f"{dispatch.CRATE}/src/argv.rs"}
            for program in (dispatch.CRATE, *dispatch.PROGRAMS)
        ]
        evidence = {"issuer_commit": BASE, "subject": snapshot, "contexts": contexts,
                    "schema": "mosaic-protected-extern-evidence-v1", "scope": "requested-contexts-only"}
        dispatch.validate_envelope(evidence, BASE, snapshot)
        contexts[-1] = contexts[0]
        with self.assertRaises(dispatch.EvidenceError):
            dispatch.validate_envelope(evidence, BASE, snapshot)


if __name__ == "__main__":
    unittest.main()
