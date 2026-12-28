"""Mutation controls for the offline Rust simulator closure receipt."""

from __future__ import annotations

import copy
import sys
import tempfile
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(REPO / "code" / "scripts"))

import rust_dependency_closure_receipt as receipt


class DeclaredEdgeTests(unittest.TestCase):
    def setUp(self) -> None:
        self.root = Path("/repo")
        self.manifest_path = Path(
            "code/packages/rust/manchester-baby-gatelevel/Cargo.toml"
        )
        self.metadata = [
            {
                "name": "manchester-baby-simulator",
                "rename": None,
                "kind": "dev",
                "target": None,
                "optional": False,
                "req": "*",
                "path": "/repo/code/packages/rust/manchester-baby-simulator",
            }
        ]

    def test_baby_simulator_edge_is_direct_dev_only(self) -> None:
        document = {
            "dev-dependencies": {
                "manchester-baby-simulator": {"path": "../manchester-baby-simulator"}
            }
        }
        edges = receipt.collect_declared_edges(document, self.manifest_path)
        self.assertEqual(len(edges), 1)
        self.assertEqual(edges[0]["role"], "dev")
        self.assertEqual(edges[0]["relative_sibling_path"], "../manchester-baby-simulator")
        self.assertIsNone(edges[0]["version_requirement"])
        self.assertIs(edges[0]["version_requirement_explicit"], False)
        receipt.check_metadata_edges(edges, self.metadata, self.root)

    def test_dev_to_normal_role_drift_is_specific_even_with_same_lock_name(self) -> None:
        dev_document = {
            "dev-dependencies": {
                "manchester-baby-simulator": {"path": "../manchester-baby-simulator"}
            }
        }
        document = {
            "dependencies": {
                "manchester-baby-simulator": {"path": "../manchester-baby-simulator"}
            }
        }
        lock_projection = lambda doc: sorted(
            key
            for section in ("dependencies", "build-dependencies", "dev-dependencies")
            for key in doc.get(section, {})
        )
        self.assertEqual(lock_projection(dev_document), lock_projection(document))
        edges = receipt.collect_declared_edges(document, self.manifest_path)
        self.assertEqual(edges[0]["package_name"], "manchester-baby-simulator")
        with self.assertRaisesRegex(receipt.ReceiptError, "role.*normal.*dev"):
            receipt.check_metadata_edges(edges, self.metadata, self.root)

    def test_wrong_sibling_path_is_specific(self) -> None:
        document = {
            "dependencies": {"arithmetic": {"path": "../wrong-package"}}
        }
        metadata = [
            {
                "name": "arithmetic",
                "rename": None,
                "kind": None,
                "target": None,
                "optional": False,
                "req": "*",
                "path": "/repo/code/packages/rust/arithmetic",
            }
        ]
        edges = receipt.collect_declared_edges(document, self.manifest_path)
        with self.assertRaisesRegex(receipt.ReceiptError, "path.*wrong-package"):
            receipt.check_metadata_edges(edges, metadata, self.root)

    def test_target_specific_build_edge_cannot_be_ignored(self) -> None:
        document = {
            "target": {
                'cfg(target_os = "not-the-host")': {
                    "build-dependencies": {"transistors": {"path": "../transistors"}}
                }
            }
        }
        edges = receipt.collect_declared_edges(document, self.manifest_path)
        self.assertEqual(edges[0]["role"], "build")
        self.assertEqual(edges[0]["target"], 'cfg(target_os = "not-the-host")')
        with self.assertRaisesRegex(receipt.ReceiptError, "missing metadata edge.*build"):
            receipt.check_metadata_edges(edges, [], self.root)

    def test_matching_path_with_explicit_version_changes_only_requirement_finding(self) -> None:
        document = {
            "dependencies": {
                "manchester-baby-simulator": {
                    "path": "../manchester-baby-simulator",
                    "version": "0.1.0",
                }
            }
        }
        metadata = copy.deepcopy(self.metadata)
        metadata[0]["req"] = "^0.1.0"
        metadata[0]["kind"] = None
        edges = receipt.collect_declared_edges(document, self.manifest_path)
        self.assertIs(edges[0]["version_requirement_explicit"], True)
        self.assertEqual(edges[0]["version_requirement"], "0.1.0")
        receipt.check_metadata_edges(edges, metadata, self.root)
        self.assertEqual(
            receipt.shipping_edges_from_manifest(
                '[dependencies]\nmanchester-baby-simulator = { path = "../manchester-baby-simulator", version = "0.1.0" }\n'
            ),
            ["dependencies: manchester-baby-simulator"],
        )


class ReceiptValidationTests(unittest.TestCase):
    def test_resolved_version_must_match_scoped_lock_identity(self) -> None:
        metadata_package = {"name": "arithmetic", "version": "0.1.0", "source": None}
        lock_entry = {"name": "arithmetic", "version": "0.2.0", "source": None}
        with self.assertRaisesRegex(receipt.ReceiptError, "lock identity.*version"):
            receipt.check_lock_identity(metadata_package, lock_entry)

    def test_parent_lock_edges_must_match_exact_resolved_identity_set(self) -> None:
        child = {"name": "simulator", "version": "0.1.0", "source": None}
        parent = {"name": "gate", "version": "0.1.0", "source": None, "dependencies": ["simulator"]}
        lock_index = receipt.lock_index([parent, child])
        expected = {("simulator", "0.1.0", None)}
        receipt.check_parent_lock_edges(expected, parent, lock_index, "gate")

        missing = copy.deepcopy(parent)
        missing["dependencies"] = []
        with self.assertRaisesRegex(receipt.ReceiptError, "gate.*missing.*simulator"):
            receipt.check_parent_lock_edges(expected, missing, lock_index, "gate")

        extra = copy.deepcopy(parent)
        extra["dependencies"] = ["simulator", "stray"]
        lock_index_with_extra = receipt.lock_index([parent, child, {"name": "stray", "version": "1.0.0", "source": None}])
        with self.assertRaisesRegex(receipt.ReceiptError, "gate.*extra.*stray"):
            receipt.check_parent_lock_edges(expected, extra, lock_index_with_extra, "gate")

    def test_shipping_closure_rejects_undeclared_target_and_separates_dev_endpoint(self) -> None:
        packages = [
            {
                "name": "gate",
                "edges": [
                    {"role": "normal", "resolved_name": "simulator"},
                    {"role": "dev", "resolved_name": "test-bootstrap", "resolved_version": "0.1.0", "resolved_manifest_path": "code/packages/rust/test-bootstrap/Cargo.toml"},
                ],
            },
            {"name": "simulator", "edges": []},
        ]
        shipping_nodes, endpoints = receipt.validate_shipping_closure(packages, ["gate"])
        self.assertEqual(shipping_nodes, ["gate", "simulator"])
        self.assertEqual([endpoint["name"] for endpoint in endpoints], ["test-bootstrap"])

        mutated = copy.deepcopy(packages)
        mutated[0]["edges"][0]["resolved_name"] = "undeclared-simulator"
        with self.assertRaisesRegex(receipt.ReceiptError, "undeclared shipping node.*undeclared-simulator"):
            receipt.validate_shipping_closure(mutated, ["gate"])

    def test_duplicate_json_keys_and_symlinked_receipt_path_are_rejected(self) -> None:
        with self.assertRaisesRegex(receipt.ReceiptError, "duplicate JSON key"):
            receipt.parse_receipt_bytes(b'{"format":"one","format":"two"}')

        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            outside = root / "outside"
            outside.mkdir()
            (root / "link").symlink_to(outside, target_is_directory=True)
            with self.assertRaisesRegex(receipt.ReceiptError, "symlink"):
                receipt.safe_receipt_path(root, Path("link/receipt.json"))
            sentinel = outside / "sentinel"
            sentinel.write_bytes(b"leave this file alone")
            (root / "receipt-link.json").symlink_to(sentinel)
            with self.assertRaisesRegex(receipt.ReceiptError, "symlink"):
                receipt.safe_receipt_path(root, Path("receipt-link.json"))
            self.assertEqual(sentinel.read_bytes(), b"leave this file alone")

            (root / "receipt.json").write_text('{"format": "one"}\n')
            parsed = receipt.parse_receipt_bytes((root / "receipt.json").read_bytes())
            with self.assertRaisesRegex(receipt.ReceiptError, "canonical"):
                receipt.check_canonical_receipt_bytes((root / "receipt.json").read_bytes(), parsed)

    def test_atomic_writer_preserves_old_receipt_on_failure_and_other_hard_link(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            destination = root / "receipt.json"
            destination.write_bytes(b"old receipt")

            def fail_before_replace() -> None:
                raise OSError("injected pre-replace write failure")

            with self.assertRaisesRegex(receipt.ReceiptError, "injected pre-replace"):
                receipt.write_receipt_bytes(
                    root,
                    b"new receipt",
                    Path("receipt.json"),
                    before_replace=fail_before_replace,
                )
            self.assertEqual(destination.read_bytes(), b"old receipt")
            self.assertEqual([path.name for path in root.iterdir()], ["receipt.json"])

            alias = root / "receipt-alias.json"
            alias.hardlink_to(destination)
            receipt.write_receipt_bytes(root, b"new receipt", Path("receipt.json"))
            self.assertEqual(destination.read_bytes(), b"new receipt")
            self.assertEqual(alias.read_bytes(), b"old receipt")

    def test_missing_edge_fields_report_the_specific_receipt_path(self) -> None:
        expected = {
            "edges": [
                {
                    "role": "dev",
                    "relative_sibling_path": "../simulator",
                    "version_requirement": None,
                    "version_requirement_explicit": False,
                }
            ]
        }
        for missing in ("role", "relative_sibling_path", "version_requirement_explicit"):
            actual = copy.deepcopy(expected)
            del actual["edges"][0][missing]
            with self.subTest(missing=missing), self.assertRaisesRegex(
                receipt.ReceiptError, f"edges\\[0\\]\\.{missing}"
            ):
                receipt.check_receipt_equal(expected, actual)

    def test_reproducible_receipt_and_current_gate_reporting(self) -> None:
        first = receipt.build_receipt(REPO)
        second = receipt.build_receipt(REPO)
        self.assertEqual(receipt.serialize_receipt(first), receipt.serialize_receipt(second))
        with tempfile.TemporaryDirectory() as left, tempfile.TemporaryDirectory() as right:
            left_path = Path(left) / "receipt.json"
            right_path = Path(right) / "receipt.json"
            left_path.write_bytes(receipt.serialize_receipt(first))
            right_path.write_bytes(receipt.serialize_receipt(second))
            self.assertEqual(left_path.read_bytes(), right_path.read_bytes())
            self.assertNotIn(left.encode(), left_path.read_bytes())
            self.assertNotIn(right.encode(), right_path.read_bytes())

        self.assertEqual(len(first["packages"]), 7)
        self.assertEqual(first["edge_counts"], {"normal": 7, "build": 0, "dev": 7})
        packages = {item["name"]: item for item in first["packages"]}
        for name in (
            "edsac-gatelevel",
            "manchester-baby-gatelevel",
            "arithmetic",
            "logic-gates",
        ):
            self.assertEqual(packages[name]["f8"]["status"], "fail")
        for name in ("transistors", "edsac-simulator", "manchester-baby-simulator"):
            self.assertEqual(packages[name]["f8"]["status"], "pass")
        self.assertTrue(all(item["f8b"]["status"] == "not-run" for item in first["packages"]))
        self.assertEqual(
            first["shipping_nodes"],
            ["arithmetic", "edsac-gatelevel", "edsac-simulator", "logic-gates", "manchester-baby-gatelevel", "transistors"],
        )
        self.assertEqual(
            [endpoint["name"] for endpoint in first["dev_endpoints"]],
            ["capability-runtime-conformance", "coding_adventures_sha256", "coding_adventures_test_bootstrap", "manchester-baby-simulator"],
        )

    def test_both_functional_builds_keep_the_offline_artifact_smoke(self) -> None:
        command = "python3 ../../../scripts/rust_package_artifact_smoke.py --manifest-path Cargo.toml"
        for package in ("manchester-baby-simulator", "edsac-simulator"):
            build = (REPO / "code/packages/rust" / package / "BUILD").read_text()
            self.assertEqual(sum(line.strip() == command for line in build.splitlines()), 1)


if __name__ == "__main__":
    unittest.main()
