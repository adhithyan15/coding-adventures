import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[1] / "board_vm_client_reset_controls.py"
sys.path.insert(0, str(SCRIPT.parent))
SPEC = importlib.util.spec_from_file_location("board_vm_client_reset_controls", SCRIPT)
MODULE = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(MODULE)


def init_disposable_git_repository(git, root, *, env=None):
    subprocess.run([git, "init", "--quiet"], cwd=root, check=True, env=env)
    for key, value in (("maintenance.auto", "false"), ("gc.auto", "0")):
        subprocess.run([git, "config", "--local", key, value], cwd=root, check=True, env=env)
        record = subprocess.check_output(
            [git, "config", "--show-origin", "--local", "--get", key],
            cwd=root,
            env=env,
            text=True,
        ).rstrip("\r\n")
        origin, separator, actual_value = record.partition("\t")
        if not separator or not origin.startswith("file:"):
            raise RuntimeError(f"Git did not report a file origin for local {key}")
        origin_path_text = origin.removeprefix("file:")
        if origin_path_text.startswith('"') and origin_path_text.endswith('"'):
            origin_path_text = json.loads(origin_path_text)
        origin_path = Path(origin_path_text)
        if not origin_path.is_absolute():
            origin_path = root / origin_path
        config_path = Path(subprocess.check_output(
            [git, "rev-parse", "--git-path", "config"], cwd=root, env=env, text=True
        ).strip())
        if not config_path.is_absolute():
            config_path = root / config_path
        if origin_path.resolve() != config_path.resolve() or actual_value != value:
            raise RuntimeError(f"Git fixture {key} is not set to its expected repository-local value")


class ResetControlSourceTests(unittest.TestCase):
    def test_subject_anchors_are_unique_and_tested(self):
        source = (MODULE.RUST_SOURCE / "board-vm-client/src/lib.rs").read_bytes()
        reset_anchor = MODULE.MUTANTS[0]["anchor"]
        self.assertEqual(source.count(reset_anchor), 1)
        self.assertIn(b"pub fn ping", source)
        self.assertEqual(source.count(b"return Err(ClientError::Board(error.into()));"), 1)
        self.assertIn(b"a nonempty RESET_VM ACK must be refused", source)
        self.assertIn(b"a correlated cleanup ERROR must remain a board error", source)

    def test_reset_anchor_fails_closed_on_missing_or_duplicate_context(self):
        anchor = MODULE.MUTANTS[0]["anchor"]
        self.assertIn(b"MessageType::RESET_VM", anchor)
        self.assertEqual((anchor).count(anchor), 1)
        self.assertNotEqual(b"".count(anchor), 1)
        self.assertNotEqual((anchor + anchor).count(anchor), 1)
        generic_guard = b"if !payload.is_empty() {"
        self.assertEqual((anchor + generic_guard).count(generic_guard), 2)
        self.assertEqual((anchor + generic_guard).count(anchor), 1)
        ping_guard = b"self.exchange_checked(written.request_id, written.len, MessageType::PONG)?;\n        if !payload.is_empty() {"
        self.assertNotIn(ping_guard, anchor)

    def test_controller_uses_locked_workspace_and_persistent_isolated_evidence(self):
        controller = SCRIPT.read_text(encoding="utf-8")
        self.assertIn('"--locked"', controller)
        self.assertIn('"--manifest-path"', controller)
        self.assertIn('"--config"', controller)
        self.assertIn('"--target-dir"', controller)
        self.assertIn('RECEIPT_ROOT / f"{timestamp}-{os.getpid()}"', controller)
        self.assertIn('"stdout.bin"', controller)
        self.assertIn('"stderr.bin"', controller)
        self.assertNotIn("TemporaryDirectory", controller)
        self.assertIn('os.chdir(command_cwd)', controller)
        self.assertIn('os.environ.clear()', controller)
        self.assertIn('"PATH"', controller)
        self.assertIn('"RUSTC"', controller)
        self.assertIn('"--config"', controller)
        self.assertIn('"--target"', controller)
        self.assertIn('message.get("package_id")', controller)
        self.assertIn('profile.get("test")', controller)
        self.assertIn('git_command(["show", f"{SOURCE_COMMIT}:{relative}"])', controller)
        self.assertIn('copy_committed_package(directory, destination)', controller)
        self.assertIn('code/fixtures/board-vm/protocol/v1/response-exchanges.tsv', controller)
        self.assertIn('"retained_external_inputs": retained_external_inputs', controller)
        self.assertNotIn("from warrant_negctl import", controller)
        self.assertNotIn('"17 passed"', controller)

    def test_git_queries_ignore_ambient_repository_redirects(self):
        module_state = MODULE.SOURCE_COMMIT
        try:
            MODULE.SOURCE_COMMIT = MODULE.git_command(["rev-parse", "HEAD"]).decode("ascii").strip()
            overrides = {
                "GIT_DIR": "/tmp/synthetic-git-dir-sentinel",
                "GIT_WORK_TREE": "/tmp/synthetic-git-worktree-sentinel",
                "GIT_OBJECT_DIRECTORY": "/tmp/synthetic-git-objects-sentinel",
                "GIT_CONFIG_COUNT": "1",
                "GIT_CONFIG_KEY_0": "alias.rev-parse",
                "GIT_CONFIG_VALUE_0": "status",
            }
            with patch.dict(os.environ, overrides, clear=False):
                output = MODULE.git_command(["rev-parse", MODULE.SOURCE_COMMIT]).decode("ascii").strip()
            self.assertEqual(output, MODULE.SOURCE_COMMIT)
        finally:
            MODULE.SOURCE_COMMIT = module_state

    def test_mutant_gate_checks_named_libtest_outcome_and_typed_assertion(self):
        controller = SCRIPT.read_text(encoding="utf-8")
        self.assertIn('outcomes == {selected: "FAILED"}', controller)
        self.assertIn('mutant["left"] in output', controller)
        self.assertIn('mutant["right"] in output', controller)
        self.assertIn('record["status"] == 101', controller)

    def test_environment_receipt_is_a_strict_allowlist(self):
        receipt = MODULE.RECEIPT_ROOT / "environment-sentinel-test"
        MODULE.TOOL_PATHS = {"rustc": {"path": "/tool/rustc", "sha256": "digest"}}
        MODULE.CONTROLLED_PATH_COMPONENTS = ["/tool/bin", "/usr/bin"]
        MODULE.PLATFORM_SETTINGS = {}
        if os.name == "nt":
            system_root = os.environ.get("SystemRoot") or os.environ.get("WINDIR")
            MODULE.PLATFORM_SETTINGS = {"SystemRoot": system_root}
        receipt.mkdir(parents=True, exist_ok=True)
        _, controlled = MODULE.controlled_child_environment(receipt, str(receipt / "targets" / "baseline"))
        encoded = json.dumps(MODULE.effective_environment(receipt, controlled), sort_keys=True)
        safe = json.loads(encoded)
        self.assertEqual(safe["CARGO_NET_OFFLINE"], "true")
        self.assertEqual(safe["PATH_components"], ["/tool/bin", "/usr/bin"])
        self.assertEqual(safe["CARGO_HOME"], "cargo-home")
        self.assertEqual(safe["CARGO_TARGET_DIR"], "targets/baseline")
        for sentinel in ("DEMO_API_KEY", "DATABASE_URL", "HTTPS_PROXY", "HTTP_PROXY", "RUSTFLAGS"):
            self.assertNotIn(sentinel, encoded)
        with self.assertRaisesRegex(RuntimeError, "explicit allowlist"):
            MODULE.effective_environment(receipt, {**controlled, "DEMO_API_KEY": "synthetic-api-key-sentinel"})

    def test_saved_command_record_omits_synthetic_ambient_sentinels(self):
        sentinels = {
            "DEMO_API_KEY": "synthetic-api-key-sentinel",
            "DATABASE_URL": "postgres://synthetic-db-sentinel",
            "HTTPS_PROXY": "http://synthetic-proxy-sentinel",
            "RUSTFLAGS": "synthetic-rustflags-sentinel",
        }
        with tempfile.TemporaryDirectory(prefix="reset-command-record-") as temporary:
            receipt = Path(temporary)
            MODULE.TOOL_PATHS = {
                "cargo": {"path": "/tool/cargo", "sha256": "tool-digest"},
                "rustc": {"path": "/tool/rustc", "sha256": "rustc-digest"},
            }
            MODULE.CONTROLLED_PATH_COMPONENTS = ["/tool/bin", "/usr/bin"]
            MODULE.PLATFORM_SETTINGS = {}
            if os.name == "nt":
                system_root = os.environ.get("SystemRoot") or os.environ.get("WINDIR")
                MODULE.PLATFORM_SETTINGS = {"SystemRoot": system_root}
            with patch.dict(os.environ, sentinels, clear=False):
                _, child_environment = MODULE.controlled_child_environment(receipt, str(receipt / "targets" / "case"))
                record = MODULE.save_result(receipt, "sentinel", ["tool"], (0, "", "", None, False), child_environment)
                persisted = json.dumps(record, sort_keys=True)
                for key, value in sentinels.items():
                    self.assertNotIn(value, persisted)
                    self.assertNotIn(key, record["effective_environment"])
                command_doc = json.loads((receipt / "commands/sentinel/command.json").read_text())
                self.assertEqual(command_doc["effective_environment"], MODULE.effective_environment(receipt, child_environment))
                self.assertEqual(command_doc["effective_environment"]["CARGO_HOME"], "cargo-home")
                self.assertEqual(command_doc["effective_environment"]["CARGO_TARGET_DIR"], "targets/case")

    def test_child_process_does_not_inherit_ambient_wrappers_or_flags(self):
        module_state = (MODULE.TOOL_PATHS, MODULE.CONTROLLED_PATH_COMPONENTS, MODULE.PLATFORM_SETTINGS, MODULE.run_command)
        tool_paths = MODULE.tool_paths_metadata()
        MODULE.run_command, _ = MODULE.load_verified_supervisor()
        sentinels = {
            "DEMO_API_KEY": "synthetic-api-key-sentinel",
            "DATABASE_URL": "postgres://synthetic-db-sentinel",
            "HTTPS_PROXY": "http://synthetic-proxy-sentinel",
            "RUSTFLAGS": "synthetic-rustflags-sentinel",
            "CARGO_ENCODED_RUSTFLAGS": "synthetic-encoded-rustflags-sentinel",
            "RUSTC_WRAPPER": "synthetic-rustc-wrapper-sentinel",
            "RUSTC_WORKSPACE_WRAPPER": "synthetic-workspace-wrapper-sentinel",
            "LD_PRELOAD": "synthetic-loader-sentinel",
        }
        names = sorted(sentinels)
        child = (
            "import json,os; forbidden=" + repr(names) + "; "
            "print(json.dumps({'all_absent':all(name not in os.environ for name in forbidden),"
            "'clean_cwd':os.path.basename(os.getcwd())=='command-cwd'}))"
        )
        try:
            MODULE.TOOL_PATHS = tool_paths
            with tempfile.TemporaryDirectory(prefix="reset-child-env-") as temporary:
                receipt = Path(temporary).resolve(strict=True)
                with patch.dict(os.environ, sentinels, clear=False):
                    record, stdout, stderr = MODULE.execute(
                        receipt, "ambient-sentinel-probe", [sys.executable, "-c", child], timeout=20
                    )
                result = json.loads(stdout)
                self.assertEqual(record["status"], 0, stderr)
                self.assertTrue(result["all_absent"])
                self.assertTrue(result["clean_cwd"])
                serialized = json.dumps(record, sort_keys=True)
                for value in sentinels.values():
                    self.assertNotIn(value, serialized)
                self.assertEqual(record["cwd"], str(receipt / "command-cwd"))
        finally:
            MODULE.TOOL_PATHS, MODULE.CONTROLLED_PATH_COMPONENTS, MODULE.PLATFORM_SETTINGS, MODULE.run_command = module_state

    def test_legacy_records_drop_ambient_environment_and_secret_digests(self):
        synthetic = {
            "CARGO_NET_OFFLINE": "true",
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
        MODULE.SOURCE_COMMIT = MODULE.git_command(["rev-parse", "HEAD"]).decode("ascii").strip()
        resolver, local, resolved, edges, features, projection = MODULE.selected_manifest_projection()
        self.assertIn(resolver, {"1", "2", "3"})
        expected_local = [
            ("board-vm-client", "0.1.0"),
            ("board-vm-device", "0.1.0"),
            ("board-vm-host", "0.1.0"),
            ("board-vm-ir", "0.1.0"),
            ("board-vm-link-faults", "0.1.0"),
            ("board-vm-loopback", "0.1.0"),
            ("board-vm-protocol", "0.1.0"),
            ("board-vm-runtime", "0.1.0"),
            ("coding_adventures_sha256", "0.1.0"),
            ("coding_adventures_test_bootstrap", "0.5.2"),
            ("coding_adventures_zeroize", "0.1.1"),
        ]
        self.assertEqual(local, expected_local)
        self.assertEqual(resolved, [(name, version, None) for name, version in expected_local])
        self.assertEqual({package["name"] for package in projection["packages"]}, set(MODULE.LOCAL_CLOSURE))
        self.assertEqual(features, {name: [] for name in MODULE.LOCAL_CLOSURE})
        self.assertEqual(projection["edges"], edges)
        self.assertTrue(edges)
        self.assertTrue(all(edge["from"] in MODULE.LOCAL_CLOSURE and edge["to"] in MODULE.LOCAL_CLOSURE for edge in edges))
        self.assertTrue(all(edge["features"] == [] and edge["optional"] is False for edge in edges))
        self.assertTrue(all("manifest_sha256" in package for package in projection["packages"]))
        self.assertIn("lockfile_sha256", projection)
        self.assertIn("cargo_config_sha256", projection)
        self.assertEqual(projection["cargo_config_sha256"], MODULE.sha256((MODULE.RUST_SOURCE / ".cargo/config.toml").read_bytes()))
        with tempfile.TemporaryDirectory(prefix="reset-cargo-config-projection-") as temporary:
            variant = MODULE.write_reduced_workspace(
                Path(temporary) / "baseline", "baseline", resolver, resolved, local, edges, features, None
            )
            for directory in ("sha256", "test-bootstrap", "zeroize"):
                self.assertIn(directory, variant["members"])
                self.assertTrue((Path(variant["rust_root"]) / directory / "Cargo.toml").is_file())
            expected_fixture = MODULE.committed_file_bytes(MODULE.RESPONSE_EXCHANGE_FIXTURE)
            fixture_copy = Path(variant["rust_root"]).parents[2] / MODULE.RESPONSE_EXCHANGE_FIXTURE
            self.assertEqual(fixture_copy.read_bytes(), expected_fixture)
            expected_external = [{
                "path": MODULE.RESPONSE_EXCHANGE_FIXTURE,
                "git_blob_oid": MODULE.hashlib.sha1(
                    b"blob " + str(len(expected_fixture)).encode("ascii") + b"\0" + expected_fixture
                ).hexdigest(),
                "sha256": MODULE.sha256(expected_fixture),
                "bytes": len(expected_fixture),
            }]
            self.assertEqual(variant["retained_external_inputs"], expected_external)
            config_copy = Path(variant["cargo_config_path"])
            self.assertEqual(config_copy.read_bytes(), (MODULE.RUST_SOURCE / ".cargo/config.toml").read_bytes())
            self.assertEqual(variant["copied_cargo_config_sha256"], projection["cargo_config_sha256"])
            for package in variant["package_source_trees"]:
                committed = {item["path"]: item["sha256"] for item in package["committed_files"]}
                retained = {item["path"]: item["sha256"] for item in package["retained_files"]}
                self.assertEqual(retained, committed)
            mutant = MODULE.MUTANTS[0]
            mutant_variant = MODULE.write_reduced_workspace(
                Path(temporary) / mutant["name"], mutant["name"], resolver, resolved, local, edges, features, mutant
            )
            MODULE.validate_variant_source_delta(variant, mutant_variant, mutant)
            baseline_subject = Path(variant["rust_root"]) / "board-vm-client/src/lib.rs"
            baseline_bytes = baseline_subject.read_bytes()
            self.assertIn(b"pub fn ping", baseline_bytes)
            self.assertIn(b"pub fn ping", Path(mutant_variant["rust_root"]).joinpath("board-vm-client/src/lib.rs").read_bytes())
            reset_anchor = mutant["anchor"]
            baseline_subject.write_bytes(baseline_bytes.replace(reset_anchor, b"", 1))
            try:
                with self.assertRaisesRegex(RuntimeError, "baseline mutation anchor is not unique"):
                    MODULE.validate_variant_source_delta(variant, mutant_variant, mutant)
            finally:
                baseline_subject.write_bytes(baseline_bytes)
            baseline_subject.write_bytes(baseline_bytes + reset_anchor)
            try:
                with self.assertRaisesRegex(RuntimeError, "baseline mutation anchor is not unique"):
                    MODULE.validate_variant_source_delta(variant, mutant_variant, mutant)
            finally:
                baseline_subject.write_bytes(baseline_bytes)
            mutant_fixture_copy = Path(mutant_variant["rust_root"]).parents[2] / MODULE.RESPONSE_EXCHANGE_FIXTURE
            self.assertEqual(mutant_fixture_copy.read_bytes(), expected_fixture)
            self.assertEqual(mutant_variant["retained_external_inputs"], expected_external)

    def test_only_listed_bare_features_may_be_declared_and_none_by_default(self):
        check = MODULE.declared_unselected_features
        runtime = "board-vm-runtime"
        self.assertEqual(check(runtime, {}), [])
        self.assertEqual(
            check(runtime, {"features": {"meter-in-memory": [], "hot-path-in-ram": []}}),
            ["hot-path-in-ram", "meter-in-memory"],
        )
        with self.assertRaisesRegex(RuntimeError, "unlisted feature board-vm-runtime/extra"):
            check(runtime, {"features": {"extra": []}})
        with self.assertRaisesRegex(RuntimeError, "unlisted feature board-vm-ir/meter-in-memory"):
            check("board-vm-ir", {"features": {"meter-in-memory": []}})
        for value in (["dep:sha2"], ["board-vm-ir/std"], ["hot-path-in-ram"]):
            with self.assertRaisesRegex(RuntimeError, "non-empty feature board-vm-runtime/meter-in-memory"):
                check(runtime, {"features": {"meter-in-memory": value}})
        for value in ([], ["meter-in-memory"]):
            with self.assertRaisesRegex(RuntimeError, "refuses default features"):
                check(runtime, {"features": {"default": value}})

    def test_selected_projection_applies_the_feature_allow_list(self):
        MODULE.SOURCE_COMMIT = MODULE.git_command(["rev-parse", "HEAD"]).decode("ascii").strip()
        self.assertEqual(
            MODULE.declared_unselected_feature_receipt(),
            {"board-vm-runtime": ["hot-path-in-ram", "meter-in-memory"]},
        )
        with self.assertRaisesRegex(RuntimeError, "unlisted feature board-vm-runtime/"):
            MODULE.selected_manifest_projection({})

    def test_committed_lock_guard_rejects_semantically_equivalent_dependency_reorder(self):
        relative = "code/packages/rust/Cargo.lock"
        source_commit = MODULE.git_command(["rev-parse", "HEAD"]).decode("ascii").strip()
        committed = MODULE.git_command(["show", f"{source_commit}:{relative}"])
        git = MODULE.GIT_EXECUTABLE
        self.assertIsNotNone(git)
        text = committed.decode("utf-8")
        browser_header = 'name = "board-vm-browser"\nversion = "0.1.0"\n'
        self.assertEqual(text.count(browser_header), 1)
        record_start = text.rfind("[[package]]", 0, text.index(browser_header))
        record_end = text.find("[[package]]", record_start + len("[[package]]"))
        if record_end == -1:
            record_end = len(text)
        record = text[record_start:record_end]
        dependency_prefix = "dependencies = [\n"
        dependency_start = record.index(dependency_prefix) + len(dependency_prefix)
        dependency_end = record.index("\n]", dependency_start)
        dependency_lines = record[dependency_start:dependency_end].splitlines()
        self.assertGreater(len(dependency_lines), 1)
        reordered_lines = sorted(dependency_lines, reverse=True)
        self.assertNotEqual(reordered_lines, dependency_lines)
        reordered_record = (
            record[:dependency_start]
            + "\n".join(reordered_lines)
            + record[dependency_end:]
        )
        reordered = (
            text[:record_start] + reordered_record + text[record_end:]
        ).encode("utf-8")
        self.assertNotEqual(reordered, committed)
        before_doc = MODULE.tomllib.loads(text)
        after_doc = MODULE.tomllib.loads(reordered.decode("utf-8"))
        for package in before_doc["package"]:
            package["dependencies"] = sorted(package.get("dependencies", []))
        for package in after_doc["package"]:
            package["dependencies"] = sorted(package.get("dependencies", []))
        self.assertEqual(after_doc, before_doc)

        with tempfile.TemporaryDirectory(prefix="reset-lock-byte-drift-") as temporary:
            root = Path(temporary)
            current = root / relative
            current.parent.mkdir(parents=True)
            current.write_bytes(committed)
            git_env = {
                "PATH": os.environ.get("PATH", ""),
                "HOME": str(root),
                "GIT_CONFIG_NOSYSTEM": "1",
                "GIT_CONFIG_GLOBAL": os.devnull,
                "GIT_AUTHOR_NAME": "RESET control test",
                "GIT_AUTHOR_EMAIL": "reset-control-test@example.invalid",
                "GIT_COMMITTER_NAME": "RESET control test",
                "GIT_COMMITTER_EMAIL": "reset-control-test@example.invalid",
            }
            init_disposable_git_repository(git, root, env=git_env)
            subprocess.run([git, "add", relative], cwd=root, check=True, env=git_env)
            subprocess.run(
                [git, "commit", "--quiet", "-m", "pin lock bytes"],
                cwd=root,
                check=True,
                env=git_env,
            )
            isolated_commit = subprocess.check_output(
                [git, "rev-parse", "HEAD"], cwd=root, text=True, env=git_env
            ).strip()
            with patch.object(MODULE, "REPOSITORY_ROOT", root), patch.object(
                MODULE, "SOURCE_COMMIT", isolated_commit
            ), patch.object(MODULE, "GIT_EXECUTABLE", git):
                self.assertEqual(MODULE.committed_file_bytes(relative), committed)
                current.write_bytes(reordered)
                with self.assertRaisesRegex(
                    RuntimeError,
                    MODULE.re.escape(
                        f"selected source file differs from its committed Git blob: {relative}"
                    ),
                ):
                    MODULE.committed_file_bytes(relative)

    def test_cargo_config_context_rejects_undeclared_ancestor_sources(self):
        with tempfile.TemporaryDirectory(prefix="reset-config-context-") as temporary:
            root = Path(temporary)
            receipt = root / "receipts" / "case"
            cwd = receipt / "command-cwd"
            home = receipt / "home"
            cargo_home = receipt / "cargo-home"
            workspace = receipt / "sources" / "baseline" / "code" / "packages" / "rust"
            approved = workspace / ".cargo" / "config.toml"
            cwd.mkdir(parents=True)
            home.mkdir()
            cargo_home.mkdir()
            approved.parent.mkdir(parents=True)
            approved.write_text("[target.x86_64-pc-windows-msvc]\nlinker = 'rust-lld'\n")
            result = MODULE.validate_cargo_config_context(cwd, workspace, approved, cargo_home, home)
            self.assertEqual(result, [str(approved.resolve())])
            ancestor_config = root / ".cargo" / "config.toml"
            ancestor_config.parent.mkdir()
            ancestor_config.write_text("[alias]\nsentinel = 'locate-project'\n")
            with self.assertRaisesRegex(RuntimeError, "unapproved Cargo ancestor configuration"):
                MODULE.validate_cargo_config_context(cwd, workspace, approved, cargo_home, home)

    def test_verified_supervisor_matches_committed_git_blob(self):
        supervisor, digest = MODULE.load_verified_supervisor()
        self.assertTrue(callable(supervisor))
        self.assertNotIn("warrant_negctl_verified", sys.modules)
        self.assertEqual(digest, MODULE.sha256((MODULE.CODE_ROOT / "scripts/warrant_negctl.py").read_bytes()))
        committed = b"def run_command(argv):\n    return 'committed-buffer'\n"
        module, buffer_digest = MODULE.verified_module_from_source(committed, committed, Path("supervisor.py"))
        self.assertEqual(module.run_command([]), "committed-buffer")
        self.assertEqual(buffer_digest, MODULE.sha256(committed))
        with self.assertRaisesRegex(RuntimeError, "differs from its committed Git blob"):
            MODULE.verified_module_from_source(committed, committed + b"# changed\n", Path("supervisor.py"))

    def test_verified_supervisor_restores_module_entry_on_execution_failure(self):
        name = "warrant_negctl_verified"
        committed = b'raise RuntimeError("supervisor initialization failed")\n'
        with patch.dict(sys.modules, {name: None}):
            with self.assertRaisesRegex(RuntimeError, "supervisor initialization failed"):
                MODULE.verified_module_from_source(committed, committed, Path("supervisor.py"))
            self.assertIn(name, sys.modules)
            self.assertIsNone(sys.modules[name])

    def test_windows_msvc_discovery_settings_are_pinned_and_minimal(self):
        system_root = "C:\\Windows"
        stock = {
            "ProgramFiles": "C:\\Program Files", "ProgramFiles(x86)": "C:\\Program Files (x86)",
            "ProgramW6432": "C:\\Program Files", "ProgramData": "C:\\ProgramData",
        }
        good = {**stock, "SystemDrive": "C:", "PATH": "x", "VCINSTALLDIR": "C:\\VC"}
        exists = set(stock.values()).__contains__
        settings = MODULE.windows_msvc_discovery_settings(good, system_root, exists)
        # Only the pinned keys travel; PATH and VCINSTALLDIR never do.
        self.assertEqual(settings, {**stock, "SystemDrive": "C:"})
        # Case differences are accepted (Windows paths are case-insensitive).
        lowered = {**good, "ProgramData": "c:\\programdata"}
        self.assertEqual(MODULE.windows_msvc_discovery_settings(lowered, system_root, lambda _: True)["ProgramData"], "c:\\programdata")
        # vcvars already ran, or nothing to pin against: forward nothing.
        self.assertEqual(MODULE.windows_msvc_discovery_settings({**good, "LIB": "C:\\lib"}, system_root, exists), {})
        self.assertEqual(MODULE.windows_msvc_discovery_settings({}, system_root, exists), {})
        no_drive = dict(good)
        del no_drive["SystemDrive"]
        self.assertEqual(MODULE.windows_msvc_discovery_settings(no_drive, system_root, exists), {})
        # Absent location variables are skipped, not invented.
        self.assertEqual(MODULE.windows_msvc_discovery_settings({"SystemDrive": "c:"}, system_root, exists), {"SystemDrive": "c:"})
        # SystemDrive comes from the same environment it pins, so it must match SystemRoot's drive.
        moved = {"SystemDrive": "D:", "ProgramFiles(x86)": "D:\\Program Files (x86)"}
        with self.assertRaisesRegex(RuntimeError, "drive of SystemRoot"):
            MODULE.windows_msvc_discovery_settings(moved, system_root, lambda _: True)
        self.assertEqual(MODULE.windows_msvc_discovery_settings(moved, "D:\\Windows", lambda _: True), moved)
        with self.assertRaisesRegex(RuntimeError, "drive of SystemRoot"):
            MODULE.windows_msvc_discovery_settings(good, "C:Windows", lambda _: True)
        # Redirection is refused: UNC, other trees, traversal, relative, other drive, bad drive.
        for key, bad in (
            ("ProgramFiles(x86)", "\\\\evil\\share\\Program Files (x86)"),
            ("ProgramFiles(x86)", "C:\\Users\\runner\\Program Files (x86)"),
            ("ProgramData", "C:\\ProgramData\\..\\Temp"),
            ("ProgramData", "ProgramData"),
            ("ProgramFiles", "D:\\Program Files"),
            ("SystemDrive", "C:\\evil"),
            ("SystemDrive", "\\\\evil"),
        ):
            with self.assertRaises(RuntimeError, msg=f"{key}={bad}"):
                MODULE.windows_msvc_discovery_settings({**good, key: bad}, system_root, lambda _: True)
        # The stock path must also really be a directory.
        with self.assertRaisesRegex(RuntimeError, "not a directory"):
            MODULE.windows_msvc_discovery_settings(good, system_root, lambda _: False)

    def test_unredirected_directory_refuses_links_and_files(self):
        with tempfile.TemporaryDirectory(prefix="reset-msvc-link-") as temporary:
            root = Path(temporary).resolve(strict=True)
            real = root / "real"
            real.mkdir()
            (root / "file").write_text("x")
            self.assertTrue(MODULE.is_unredirected_directory(str(real)))
            self.assertFalse(MODULE.is_unredirected_directory(str(root / "file")))
            self.assertFalse(MODULE.is_unredirected_directory(str(root / "missing")))
            try:
                (root / "link").symlink_to(real, target_is_directory=True)
            except OSError:
                self.skipTest("this platform cannot create directory symlinks here")
            self.assertFalse(MODULE.is_unredirected_directory(str(root / "link")))

    def test_windows_msvc_discovery_reads_a_case_insensitive_environment(self):
        system_root = "C:\\Windows"
        class UpperCasedEnviron(dict):
            """Mimic os.environ on Windows: keys stored upper-cased, lookups case-insensitive."""

            def get(self, key, default=None):
                return super().get(key.upper(), default)

        environ = UpperCasedEnviron({"SYSTEMDRIVE": "C:", "PROGRAMFILES(X86)": "C:\\Program Files (x86)"})
        settings = MODULE.windows_msvc_discovery_settings(environ, system_root, lambda _: True)
        self.assertEqual(settings, {"SystemDrive": "C:", "ProgramFiles(x86)": "C:\\Program Files (x86)"})
        # A plain dict copy loses the case-insensitive lookup, so the call site must not copy.
        self.assertEqual(MODULE.windows_msvc_discovery_settings(dict(environ), system_root, lambda _: True), {})
        source = Path(MODULE.__file__).read_text(encoding="utf-8")
        self.assertIn("windows_msvc_discovery_settings(os.environ, ", source)
        self.assertNotIn("windows_msvc_discovery_settings(dict(os.environ))", source)

    def test_windows_discovery_settings_pass_the_exact_allowlist(self):
        with tempfile.TemporaryDirectory(prefix="reset-msvc-env-") as temporary:
            root = Path(temporary).resolve(strict=True)
            receipt = root / "receipt"
            receipt.mkdir()
            saved = (MODULE.TOOL_PATHS, MODULE.CONTROLLED_PATH_COMPONENTS, MODULE.PLATFORM_SETTINGS)
            try:
                MODULE.TOOL_PATHS = {"rustc": {"path": "rustc"}}
                MODULE.CONTROLLED_PATH_COMPONENTS = ["bin"]
                MODULE.PLATFORM_SETTINGS = {"SystemRoot": str(root), "ProgramData": str(root), "SystemDrive": "C:"}
                env = {
                    "PATH": "bin", "RUSTC": "rustc", "CARGO_NET_OFFLINE": "true", "CARGO_HOME": str(receipt / "c"),
                    "HOME": str(receipt / "h"), "TMPDIR": str(receipt / "t"), "SystemRoot": str(root),
                    "ProgramData": str(root), "SystemDrive": "C:",
                }
                if os.name == "nt":
                    env.update(TEMP=str(receipt / "t"), TMP=str(receipt / "t"), USERPROFILE=str(receipt / "h"), WINDIR=str(root))
                recorded = MODULE.effective_environment(receipt, env)
                self.assertEqual(recorded["platform_settings"], ["ProgramData", "SystemDrive", "SystemRoot"])
                self.assertNotIn(str(root), json.dumps(recorded["platform_settings"]))
                with self.assertRaises(RuntimeError):
                    MODULE.effective_environment(receipt, {**env, "ProgramFiles": str(root)})
            finally:
                MODULE.TOOL_PATHS, MODULE.CONTROLLED_PATH_COMPONENTS, MODULE.PLATFORM_SETTINGS = saved

    def test_tool_metadata_resolves_actual_installed_sysroot_executables(self):
        with tempfile.TemporaryDirectory(prefix="reset-tool-shims-") as temporary:
            root = Path(temporary).resolve(strict=True)
            sysroot = root / "sysroot"
            bindir = sysroot / "bin"
            bindir.mkdir(parents=True)
            cargo = bindir / ("cargo.exe" if os.name == "nt" else "cargo")
            rustc = bindir / ("rustc.exe" if os.name == "nt" else "rustc")
            host = "x86_64-pc-windows-msvc" if os.name == "nt" else "x86_64-unknown-linux-gnu"
            linker = sysroot / "lib" / "rustlib" / host / "bin" / ("rust-lld.exe" if os.name == "nt" else "cc") if os.name == "nt" else bindir / "cc"
            linker.parent.mkdir(parents=True, exist_ok=True)
            host_rustc = root / ("rustc.exe" if os.name == "nt" else "rustc-shim")
            host_rustc.write_bytes(b"shim")
            for path in (cargo, rustc, linker):
                path.write_bytes(path.name.encode())
            selected_linker = linker if os.name == "nt" else Path("/usr/bin/cc")
            def fake_rustc(argv, **kwargs):
                output = str(sysroot) + "\n" if "--print" in argv else f"rustc 1.90.0\nhost: {host}\n"
                return subprocess.CompletedProcess(argv, 0, stdout=output, stderr="")
            with patch.object(MODULE.shutil, "which", side_effect=lambda name: str(host_rustc) if name == "rustc" else str(selected_linker)), patch.object(
                MODULE.subprocess, "run", side_effect=fake_rustc
            ):
                metadata = MODULE.tool_paths_metadata()
            self.assertEqual(metadata["cargo"]["path"], str(cargo))
            self.assertEqual(metadata["rustc"]["path"], str(rustc))
            self.assertEqual(metadata["linker"]["path"], str(selected_linker.resolve()))
            self.assertEqual(metadata["sysroot"]["path"], str(sysroot.resolve()))
            self.assertEqual(metadata["sysroot"]["host"], host)


if __name__ == "__main__":
    unittest.main()
