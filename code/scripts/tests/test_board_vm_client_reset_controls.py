import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch


SCRIPT = Path(__file__).resolve().parents[1] / "board_vm_client_reset_controls.py"
sys.path.insert(0, str(SCRIPT.parent))
SPEC = importlib.util.spec_from_file_location("board_vm_client_reset_controls", SCRIPT)
MODULE = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(MODULE)


class ResetControlSourceTests(unittest.TestCase):
    def test_subject_anchors_are_unique_and_tested(self):
        source = (MODULE.RUST_SOURCE / "board-vm-client/src/lib.rs").read_bytes()
        self.assertEqual(source.count(b"if !payload.is_empty() {\n            return Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch));"), 1)
        self.assertEqual(source.count(b"return Err(ClientError::Board(error.into()));"), 1)
        self.assertIn(b"a nonempty RESET_VM ACK must be refused", source)
        self.assertIn(b"a correlated cleanup ERROR must remain a board error", source)

    def test_controller_uses_locked_workspace_and_persistent_isolated_evidence(self):
        controller = SCRIPT.read_text(encoding="utf-8")
        self.assertIn('"--locked"', controller)
        self.assertIn('"--manifest-path"', controller)
        self.assertIn('"--target-dir"', controller)
        self.assertIn('RECEIPT_ROOT / f"{timestamp}-{os.getpid()}"', controller)
        self.assertIn('"stdout.bin"', controller)
        self.assertIn('"stderr.bin"', controller)
        self.assertNotIn("TemporaryDirectory", controller)
        self.assertNotIn("os.chdir", controller)
        self.assertNotIn('"17 passed"', controller)

    def test_mutant_gate_checks_named_libtest_outcome_and_typed_assertion(self):
        controller = SCRIPT.read_text(encoding="utf-8")
        self.assertIn('outcomes == {selected: "FAILED"}', controller)
        self.assertIn('mutant["left"] in output', controller)
        self.assertIn('mutant["right"] in output', controller)
        self.assertIn('record["status"] == 101', controller)

    def test_environment_receipt_is_a_strict_allowlist(self):
        receipt = MODULE.RECEIPT_ROOT / "environment-sentinel-test"
        synthetic = {
            "CARGO_NET_OFFLINE": "true",
            "RUSTUP_HOME": str(MODULE.RUSTUP_HOME_PATH),
            "CARGO_HOME": str(receipt / "cargo-home"),
            "CARGO_TARGET_DIR": str(receipt / "targets" / "baseline"),
            "DEMO_API_KEY": "synthetic-api-key-sentinel",
            "DATABASE_URL": "postgres://synthetic-db-sentinel",
            "HTTPS_PROXY": "http://synthetic-proxy-sentinel",
            "HTTP_PROXY": "http://synthetic-http-proxy-sentinel",
            "RUSTFLAGS": "synthetic-rustflags-sentinel",
            "PATH": "/synthetic/path/sentinel",
        }
        encoded = json.dumps(MODULE.effective_environment(receipt, synthetic), sort_keys=True)
        self.assertEqual(
            json.loads(encoded),
            {
                "CARGO_NET_OFFLINE": "true",
                "RUSTUP_HOME": str(MODULE.RUSTUP_HOME_PATH),
                "CARGO_HOME": "cargo-home",
                "CARGO_TARGET_DIR": "targets/baseline",
            },
        )
        for sentinel in synthetic:
            if sentinel not in {"CARGO_NET_OFFLINE", "RUSTUP_HOME", "CARGO_HOME", "CARGO_TARGET_DIR"}:
                self.assertNotIn(sentinel, encoded)
        for sentinel in synthetic.values():
            if sentinel not in {"true", str(MODULE.RUSTUP_HOME_PATH), str(receipt / "cargo-home"), str(receipt / "targets" / "baseline")}:
                self.assertNotIn(sentinel, encoded)
        with self.assertRaisesRegex(RuntimeError, "CARGO_NET_OFFLINE=true"):
            MODULE.effective_environment(receipt, {"CARGO_NET_OFFLINE": "false"})
        with self.assertRaisesRegex(RuntimeError, "under the retained receipt"):
            MODULE.effective_environment(receipt, {"CARGO_TARGET_DIR": "/tmp/external-target"})
        with self.assertRaisesRegex(RuntimeError, "under the retained receipt"):
            MODULE.effective_environment(receipt, {"CARGO_HOME": "/tmp/external-cargo-home"})
        with self.assertRaisesRegex(RuntimeError, "pinned toolchain"):
            MODULE.effective_environment(receipt, {"RUSTUP_HOME": "/tmp/synthetic-rustup-home"})

    def test_saved_command_record_omits_synthetic_ambient_sentinels(self):
        sentinels = {
            "DEMO_API_KEY": "synthetic-api-key-sentinel",
            "DATABASE_URL": "postgres://synthetic-db-sentinel",
            "HTTPS_PROXY": "http://synthetic-proxy-sentinel",
            "RUSTFLAGS": "synthetic-rustflags-sentinel",
        }
        with tempfile.TemporaryDirectory(prefix="reset-command-record-") as temporary:
            receipt = Path(temporary)
            overlay = dict(sentinels)
            overlay.update({
                "CARGO_NET_OFFLINE": "true",
                "RUSTUP_HOME": str(MODULE.RUSTUP_HOME_PATH),
                "CARGO_HOME": str(receipt / "cargo-home"),
                "CARGO_TARGET_DIR": str(receipt / "targets" / "case"),
            })
            with patch.dict(MODULE.os.environ, overlay, clear=False):
                MODULE.TOOL_PATHS = {"cargo": {"path": "/tool/cargo", "sha256": "tool-digest"}}
                record = MODULE.save_result(receipt, "sentinel", ["tool"], (0, "", "", None, False))
            persisted = json.dumps(record, sort_keys=True)
            for key, value in sentinels.items():
                self.assertNotIn(key, persisted)
                self.assertNotIn(value, persisted)
            command_doc = json.loads((receipt / "commands/sentinel/command.json").read_text())
            self.assertEqual(
                command_doc["effective_environment"],
                {
                    "CARGO_NET_OFFLINE": "true",
                    "RUSTUP_HOME": str(MODULE.RUSTUP_HOME_PATH),
                    "CARGO_HOME": "cargo-home",
                    "CARGO_TARGET_DIR": "targets/case",
                },
            )

    def test_legacy_records_drop_ambient_environment_and_secret_digests(self):
        synthetic = {
            "CARGO_NET_OFFLINE": "true",
            "RUSTUP_HOME": str(MODULE.RUSTUP_HOME_PATH),
            "DEMO_API_KEY": "synthetic-api-key-sentinel",
            "DATABASE_URL": "postgres://synthetic-db-sentinel",
            "HTTPS_PROXY": "http://synthetic-proxy-sentinel",
        }
        record = {
            "environment": synthetic,
            "environment_sha256": {key: "synthetic-digest-sentinel" for key in synthetic},
            "environment_capture": "old unrestricted capture",
        }
        sanitized = MODULE.sanitize_legacy_command_record(record, MODULE.RECEIPT_ROOT)
        serialized = json.dumps(sanitized, sort_keys=True)
        self.assertNotIn("environment", sanitized)
        self.assertNotIn("environment_sha256", serialized)
        self.assertNotIn("synthetic-", serialized)
        self.assertNotIn("DEMO_API_KEY", serialized)
        self.assertNotIn("DATABASE_URL", serialized)
        self.assertNotIn("HTTPS_PROXY", serialized)
        self.assertNotIn("RUSTUP_HOME", serialized)
        self.assertEqual(sanitized["effective_environment"], {"CARGO_NET_OFFLINE": "true"})
        self.assertEqual(sanitized["qualification_status"], "SUPERSEDED_BY_PRIVACY_REMEDIATION")

    def test_selected_projection_is_bounded_to_actual_locked_local_closure(self):
        resolver, local, resolved, edges, features, projection = MODULE.selected_manifest_projection()
        self.assertIn(resolver, {"1", "2", "3"})
        self.assertEqual(local, sorted((name, "0.1.0") for name in MODULE.LOCAL_CLOSURE))
        self.assertEqual(resolved, sorted((name, "0.1.0", None) for name in MODULE.LOCAL_CLOSURE))
        self.assertEqual({package["name"] for package in projection["packages"]}, set(MODULE.LOCAL_CLOSURE))
        self.assertEqual(features, {name: [] for name in MODULE.LOCAL_CLOSURE})
        self.assertEqual(projection["edges"], edges)
        self.assertTrue(edges)
        self.assertTrue(all(edge["from"] in MODULE.LOCAL_CLOSURE and edge["to"] in MODULE.LOCAL_CLOSURE for edge in edges))
        self.assertTrue(all(edge["features"] == [] and edge["optional"] is False for edge in edges))
        self.assertTrue(all("manifest_sha256" in package for package in projection["packages"]))
        self.assertIn("lockfile_sha256", projection)

    def test_tool_metadata_preserves_rustup_dispatch_symlink(self):
        with tempfile.TemporaryDirectory(prefix="reset-tool-shims-") as temporary:
            root = Path(temporary)
            executable = root / "rustup"
            executable.write_bytes(b"synthetic-rustup-binary")
            cargo = root / "cargo"
            rustc = root / "rustc"
            cargo.symlink_to(executable)
            rustc.symlink_to(executable)
            paths = {"cargo": str(cargo), "rustc": str(rustc)}
            with patch.object(MODULE.shutil, "which", side_effect=lambda name: paths[name]):
                metadata = MODULE.tool_paths_metadata()
            self.assertEqual(metadata["cargo"]["path"], str(cargo))
            self.assertEqual(metadata["rustc"]["path"], str(rustc))
            expected_digest = MODULE.sha256(b"synthetic-rustup-binary")
            self.assertEqual(metadata["cargo"]["sha256"], expected_digest)
            self.assertEqual(metadata["rustc"]["sha256"], expected_digest)


if __name__ == "__main__":
    unittest.main()
