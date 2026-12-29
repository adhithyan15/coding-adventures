def make_controls(
    unittest,
    tempfile,
    Path,
    cli_tests,
    inert_source_binding,
    installed_controller,
    SourceBindingError,
    compact_bytes,
    fake_root,
    sha,
    installed_context_parser=None,
):
    class InstalledSourceOnlyPreProbeControls(unittest.TestCase):
        """Synthetic controls selected only by the explicit AST runner."""

        def _invoke(self, mismatch, observed):
            with tempfile.TemporaryDirectory(
                dir="/dev/shm", prefix="nn59-source-only-113cdb1f-"
            ) as temporary:
                root = Path(temporary)
                inputs = tuple(
                    root / name
                    for name in ("dataset.jsonl", "run-config.json", "graph.json")
                )
                raw_inputs = (b"fake dataset", b"fake config", b"fake graph")
                for path, raw in zip(inputs, raw_inputs, strict=True):
                    path.write_bytes(raw)
                profile = cli_tests.InstalledCliProfile(
                    root / "python",
                    root,
                    inputs,
                    "a" * 40,
                    "Python 3.13.17",
                    root / "captures",
                )
                base_observer, good_reader, selected_paths = inert_source_binding(
                    profile.source_revision, "b" * 40
                )
                events = []
                source_reads = []
                case_calls = []

                class Observer:
                    def current_commit_tree(self):
                        events.append("metadata")
                        return profile.source_revision, "b" * 40

                    def selected_tree_entries(self, tree, paths):
                        events.append("tree")
                        return base_observer.selected_tree_entries(tree, paths)

                def source_reader(selected_root, path, limit):
                    raw, mode = good_reader(selected_root, path, limit)
                    source_reads.append(path)
                    if len(source_reads) == 1 and mismatch == "bytes":
                        return raw + b"-stale", mode
                    if len(source_reads) == 1 and mismatch == "mode":
                        return raw, "100755"
                    return raw, mode

                def probe(_executable, _cwd):
                    events.append("probe")
                    return {
                        "version": "3.13.17",
                        "abi": "cpython-313",
                        "platform": "linux",
                        "path": str(root / "python"),
                        "sha256": "b" * 64,
                        "purelib": str(root / "site"),
                    }

                def case_factory(_name):
                    case_calls.append("case")
                    raise RuntimeError("synthetic inert recorder reached")

                try:
                    installed_controller(
                        profile,
                        {
                            "artifact_manifest_sha256": "c" * 64,
                            "qualification_sha256": "d" * 64,
                        },
                        source_revision=profile.source_revision,
                        probe_observer=probe,
                        case_factory=case_factory,
                        git_observer=Observer(),
                        source_reader=source_reader,
                    )
                finally:
                    observed.update(
                        events=list(events),
                        source_reads=list(source_reads),
                        selected_paths=selected_paths,
                        probe_calls=events.count("probe"),
                        case_calls=list(case_calls),
                    )

        def test_matching_source_bytes_and_modes_reach_inert_probe(self):
            observed = {}
            with self.assertRaisesRegex(
                RuntimeError, "synthetic inert recorder reached"
            ):
                self._invoke("match", observed)
            self.assertEqual(observed["probe_calls"], 1)
            self.assertEqual(observed["case_calls"], ["case"])
            self.assertIn(len(observed["source_reads"]), (0, 17))
            if observed["source_reads"]:
                self.assertEqual(
                    tuple(observed["source_reads"]), observed["selected_paths"]
                )

        def test_stale_source_bytes_refuse_before_input_or_probe(self):
            observed = {}
            with self.assertRaisesRegex(
                SourceBindingError, "selected bytes or mode differ from current tree"
            ):
                self._invoke("bytes", observed)
            self.assertEqual(observed["probe_calls"], 0)
            self.assertEqual(observed["case_calls"], [])
            self.assertEqual(len(observed["source_reads"]), 1)

        def test_stale_source_mode_refuse_before_input_or_probe(self):
            observed = {}
            with self.assertRaisesRegex(
                SourceBindingError, "selected bytes or mode differ from current tree"
            ):
                self._invoke("mode", observed)
            self.assertEqual(observed["probe_calls"], 0)
            self.assertEqual(observed["case_calls"], [])
            self.assertEqual(len(observed["source_reads"]), 1)

        def _late_invoke(self, mismatch, source_rows=None, context_source_rows=None, origin_rows=None):
            with tempfile.TemporaryDirectory(
                dir="/dev/shm", prefix="nn59-source-only-113cdb1f-"
            ) as temporary:
                root = Path(temporary)
                inputs = tuple(
                    root / name
                    for name in ("dataset.jsonl", "run-config.json", "graph.json")
                )
                for path, raw in zip(inputs, (b"fake dataset", b"fake config", b"fake graph"), strict=True):
                    path.write_bytes(raw)
                profile = cli_tests.InstalledCliProfile(
                    root / "python", root, inputs, "a" * 40,
                    "Python 3.13.17", root / "captures",
                )
                base_observer, good_reader, selected_paths = inert_source_binding(
                    profile.source_revision, "b" * 40
                )
                events = []
                source_reads = []
                cleanup_calls = []
                case_root = root / "owned-case"
                child = case_root / "owned-child"

                class Observer:
                    def current_commit_tree(self):
                        events.append("metadata")
                        return profile.source_revision, "b" * 40

                    def selected_tree_entries(self, tree, paths):
                        events.append("tree")
                        return base_observer.selected_tree_entries(tree, paths)

                def source_reader(selected_root, path, limit):
                    raw, mode = good_reader(selected_root, path, limit)
                    source_reads.append(path)
                    if len(source_reads) == 18 and mismatch == "bytes":
                        return raw + b"-late-stale", mode
                    if len(source_reads) == 18 and mismatch == "mode":
                        return raw, "100755"
                    return raw, mode

                def context_provider(run_id):
                    return compact_bytes({
                        "run_id": run_id,
                        "source_revision": profile.source_revision,
                        "runtime": profile.runtime,
                        "format": "NN59-context-v1",
                        "platform": "linux-synthetic",
                        "packages": [{"name": "synthetic-package", "version": "1.0"}],
                        "source_files": context_source_rows if context_source_rows is not None else [],
                    }).decode("utf-8")

                def source_identity_provider(context, selected, origins):
                    if source_rows is not None:
                        rows = source_rows
                    elif mismatch in ("origin-test-id", "origin-role-path"):
                        paths = [path for _test, path in origins]
                        if mismatch == "origin-role-path":
                            paths[0] = "synthetic-extra.py"
                        rows = [
                            {"path": path, "sha256": "e" * 64}
                            for path in sorted(set(paths))
                        ]
                    else:
                        rows = [{"path": "synthetic-source.py", "sha256": "e" * 64}]
                    if origin_rows is not None:
                        selected_origins = origin_rows
                    elif mismatch in ("origin-test-id", "origin-role-path"):
                        selected_origins = [
                            {"test_id": test, "path": path, "sha256": "e" * 64}
                            for test, path in origins
                        ]
                        if mismatch == "origin-test-id":
                            selected_origins[0]["test_id"] = "wrong-synthetic-test"
                        else:
                            selected_origins[0]["path"] = "synthetic-extra.py"
                    else:
                        selected_origins = []
                    return rows, selected_origins

                def probe(_executable, _cwd):
                    events.append("probe")
                    return {
                        "version": "3.13.17", "abi": "cpython-313", "platform": "linux",
                        "path": str(root / "python"), "sha256": "b" * 64,
                        "purelib": str(root / "site"),
                    }

                class Case:
                    def __init__(self):
                        self.root = case_root
                        self.run_root = case_root / "runs"
                    def setUp(self):
                        self.root.mkdir()
                        self.run_root.mkdir()
                        child.write_bytes(b"owned")
                    def doCleanups(self):
                        cleanup_calls.append("cleanup")
                        child.unlink(missing_ok=True)
                        self.run_root.rmdir()
                        self.root.rmdir()
                    def tearDown(self):
                        pass

                case = Case()
                result = {}
                try:
                    handoff = installed_controller(
                        profile,
                        {"artifact_manifest_sha256": "c" * 64, "qualification_sha256": "d" * 64},
                        source_revision=profile.source_revision,
                        probe_observer=probe,
                        case_factory=lambda _name: case,
                        context_provider=context_provider,
                        source_identity_provider=source_identity_provider,
                        git_observer=Observer(),
                        source_reader=source_reader,
                    )
                    result["handed_off"] = True
                    result["capture"] = handoff[1]
                except SourceBindingError as error:
                    result["handed_off"] = False
                    result["error"] = error
                except ValueError as error:
                    result["handed_off"] = False
                    result["error"] = error
                result.update(
                    source_reads=len(source_reads),
                    selected_paths=selected_paths,
                    probe_calls=events.count("probe"),
                    cleanup_calls=list(cleanup_calls),
                    child_exists=child.exists(),
                    events=list(events),
                )
                return result

        def test_oversized_completed_source_inventory_refuses_before_handoff(self):
            source_rows = [
                {"path": f"synthetic-source-{index:02}.py", "sha256": "e" * 64}
                for index in range(18)
            ]
            observed = self._late_invoke("match", source_rows=source_rows)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("source count/type", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["probe_calls"], 1)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_context_source_digest_mismatch_refuses_before_handoff(self):
            source_rows = [{"path": "synthetic-source.py", "sha256": "e" * 64}]
            context_rows = [{"path": "synthetic-source.py", "sha256": "f" * 64}]
            observed = self._late_invoke(
                "match", source_rows=source_rows, context_source_rows=context_rows
            )
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("planned context sources", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["probe_calls"], 1)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_malformed_origin_record_refuses_before_handoff(self):
            observed = self._late_invoke(
                "match", origin_rows=[{"test_id": "synthetic-test", "path": "synthetic-origin.py"}]
            )
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("record type/count", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["probe_calls"], 1)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_too_many_origin_records_refuse_before_handoff(self):
            origin_rows = [
                {"test_id": "synthetic-test", "path": "synthetic-origin.py", "sha256": "e" * 64}
                for _ in range(6)
            ]
            observed = self._late_invoke("match", origin_rows=origin_rows)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("test origin cardinality", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["probe_calls"], 1)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_unlisted_origin_path_refuses_before_handoff(self):
            source_rows = [{"path": "synthetic-source.py", "sha256": "e" * 64}]
            origin_rows = [{"test_id": "synthetic-test", "path": "unlisted.py", "sha256": "e" * 64}]
            observed = self._late_invoke("match", source_rows=source_rows, origin_rows=origin_rows)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("planned test origin sources", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["probe_calls"], 1)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_stale_origin_digest_refuses_before_handoff(self):
            source_rows = [{"path": "synthetic-source.py", "sha256": "e" * 64}]
            origin_rows = [
                {"test_id": "synthetic-test", "path": "synthetic-source.py", "sha256": "f" * 64}
            ]
            observed = self._late_invoke("match", source_rows=source_rows, origin_rows=origin_rows)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("planned test origin sources", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["probe_calls"], 1)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_full_origin_wrong_test_id_refuses_before_handoff(self):
            observed = self._late_invoke("origin-test-id")
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("planned test origin roles", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["probe_calls"], 1)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_full_origin_wrong_role_path_refuses_before_handoff(self):
            observed = self._late_invoke("origin-role-path")
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("planned test origin roles", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["probe_calls"], 1)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_matching_late_source_recheck_hands_off_without_capture_call(self):
            observed = self._late_invoke("match")
            self.assertTrue(observed["handed_off"])
            self.assertIn(observed["source_reads"], (17, 34))
            self.assertEqual(observed["probe_calls"], 1)
            self.assertEqual(observed["cleanup_calls"], [])
            self.assertTrue(observed["child_exists"])
            self.assertEqual(observed["capture"].__name__, "capture")

        def test_late_source_bytes_drift_cleans_before_handoff(self):
            observed = self._late_invoke("bytes")
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], SourceBindingError)
            self.assertEqual(observed["source_reads"], 18)
            self.assertEqual(observed["probe_calls"], 1)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_late_source_mode_drift_cleans_before_handoff(self):
            observed = self._late_invoke("mode")
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], SourceBindingError)
            self.assertEqual(observed["source_reads"], 18)
            self.assertEqual(observed["probe_calls"], 1)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def _default_plan_invoke(self, inventory_mismatch=None, runtime_value="__profile_runtime__", format_value="NN59-context-v1", platform_value="linux-synthetic", packages_value="__single_package__", artifact_reference=None, site_root_value="__safe_site_root__", input_dir_name=None, tool_sha256="b" * 64, run_root_name=None, case_root_name=None):
            with tempfile.TemporaryDirectory(
                dir="/dev/shm", prefix="nn59-plan-context-07c25b91-"
            ) as temporary:
                root = Path(temporary)
                input_root = root if input_dir_name is None else root / input_dir_name
                if input_dir_name is not None:
                    input_root.mkdir()
                inputs = tuple(
                    input_root / name
                    for name in ("dataset.jsonl", "run-config.json", "graph.json")
                )
                for path, raw in zip(inputs, (b"fake dataset", b"fake config", b"fake graph"), strict=True):
                    path.write_bytes(raw)
                profile = cli_tests.InstalledCliProfile(
                    root / "python", root, inputs, "a" * 40,
                    "Python 3.13.17", root / "captures",
                )
                base_observer, good_reader, selected_paths = inert_source_binding(
                    profile.source_revision, "b" * 40
                )
                source_reads = []
                fake_root.calls.clear()
                case_root = root / "owned-case"
                child = case_root / "owned-child"
                cleanup_calls = []
                context_rows = sorted(
                    ({"path": path, "sha256": sha(good_reader(fake_root, path, 262144)[0])}
                     for path in selected_paths[:-3]),
                    key=lambda row: row["path"],
                )
                if inventory_mismatch == "digest":
                    context_rows[0] = {**context_rows[0], "sha256": "f" * 64}
                elif inventory_mismatch == "count":
                    context_rows.pop()

                class Observer:
                    def current_commit_tree(self):
                        return profile.source_revision, "b" * 40
                    def selected_tree_entries(self, tree, paths):
                        return base_observer.selected_tree_entries(tree, paths)

                def source_reader(selected_root, path, limit):
                    source_reads.append(path)
                    return good_reader(selected_root, path, limit)

                def context_provider(run_id):
                    package_rows = ([{"name": "synthetic-package", "version": "1.0"}]
                                    if packages_value == "__single_package__" else packages_value)
                    document = {
                        "run_id": run_id,
                        "source_revision": profile.source_revision,
                        "source_files": context_rows,
                        "format": format_value,
                        "platform": platform_value,
                        "packages": package_rows,
                    }
                    if runtime_value != "missing":
                        document["runtime"] = profile.runtime if runtime_value == "__profile_runtime__" else runtime_value
                    if format_value == "__missing__":
                        del document["format"]
                    if platform_value == "__missing__":
                        del document["platform"]
                    if packages_value == "__missing__":
                        del document["packages"]
                    return compact_bytes(document).decode("utf-8")

                def probe(_executable, _cwd):
                    return {
                        "version": "3.13.17", "abi": "cpython-313", "platform": "linux",
                        "path": str(root / "python"), "sha256": tool_sha256,
                        "purelib": str(root / "site") if site_root_value == "__safe_site_root__" else site_root_value,
                    }

                safe_run_root = case_root / "runs"

                class Case:
                    def __init__(self):
                        self.root = case_root
                        self.run_root = safe_run_root
                    def setUp(self):
                        self.root.mkdir()
                        safe_run_root.mkdir()
                        child.write_bytes(b"owned")
                        if case_root_name is not None:
                            self.root = Path("/") / case_root_name
                        if run_root_name == "__case_root_runs__":
                            self.run_root = self.root / "runs"
                        elif run_root_name == "__different_case_root_runs__":
                            self.run_root = self.root / "other-runs"
                        elif run_root_name is not None:
                            self.run_root = root / run_root_name
                    def doCleanups(self):
                        cleanup_calls.append("cleanup")
                        child.unlink(missing_ok=True)
                        safe_run_root.rmdir()
                        case_root.rmdir()
                    def tearDown(self):
                        pass

                case = Case()
                if artifact_reference is None:
                    artifact_reference = {"artifact_manifest_sha256": "c" * 64, "qualification_sha256": "d" * 64}
                try:
                    plan, capture, captured = installed_controller(
                        profile,
                        artifact_reference,
                        source_revision=profile.source_revision,
                        probe_observer=probe,
                        case_factory=lambda _name: case,
                        context_provider=context_provider,
                        git_observer=Observer(),
                        source_reader=source_reader,
                    )
                except ValueError as error:
                    return {
                        "handed_off": False, "error": error,
                        "source_reads": len(source_reads), "root_reads": list(fake_root.calls),
                        "cleanup_calls": list(cleanup_calls), "child_exists": child.exists(),
                        "context_rows": context_rows,
                    }
                expected = {
                    path: sha(good_reader(fake_root, path, 262144)[0])
                    for path in selected_paths[-3:]
                }
                plan_sources = {
                    row["path"]: row["sha256"]
                    for row in plan["source_files"]
                    if row["path"] in expected
                }
                plan_origins = {
                    row["path"]: row["sha256"]
                    for row in plan["test_origins"]
                }
                return {
                    "handed_off": True, "plan_sources": plan_sources,
                    "plan_origins": plan_origins, "expected": expected,
                    "source_reads": len(source_reads), "root_reads": list(fake_root.calls),
                    "cleanup_calls": list(cleanup_calls), "child_exists": child.exists(),
                    "captured": captured, "capture": capture, "context_rows": context_rows,
                    "context_packages": plan["context"].get("packages"),
                    "max_command_identity_size": max(len(compact_bytes(row)) for row in plan["commands"]),
                    "plan_byte_length": len(compact_bytes(plan)),
                }

        def test_default_plan_external_reference_values_refuse_and_clean(self):
            cases = (
                ({"artifact_manifest_sha256": None, "qualification_sha256": "d" * 64}, "invalid digest"),
                ({"artifact_manifest_sha256": "c" * 64, "qualification_sha256": None}, "invalid digest"),
                ({"artifact_manifest_sha256": "0" * 64, "qualification_sha256": "d" * 64}, "installed external reference"),
                ({"artifact_manifest_sha256": "c" * 64, "qualification_sha256": "D" * 64}, "invalid digest"),
            )
            for reference, message in cases:
                with self.subTest(reference=reference):
                    observed = self._default_plan_invoke(artifact_reference=reference)
                    self.assertFalse(observed["handed_off"])
                    self.assertIsInstance(observed["error"], ValueError)
                    self.assertIn(message, str(observed["error"]))
                    self.assertEqual(observed["source_reads"], 34)
                    self.assertEqual(observed["cleanup_calls"], ["cleanup"])
                    self.assertFalse(observed["child_exists"])

        def test_default_plan_first_external_reference_precedes_second(self):
            observed = self._default_plan_invoke(artifact_reference={
                "artifact_manifest_sha256": "0" * 64,
                "qualification_sha256": "D" * 64,
            })
            self.assertFalse(observed["handed_off"])
            self.assertEqual(str(observed["error"]), "local command admission: installed external reference")
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_test_source_digests_reuse_selected_bindings(self):
            observed = self._default_plan_invoke()
            self.assertTrue(observed["handed_off"])
            self.assertEqual(observed["plan_sources"], observed["expected"])
            self.assertEqual(observed["plan_origins"], observed["expected"])
            self.assertEqual(observed["context_packages"], [{"name": "synthetic-package", "version": "1.0"}])
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["captured"], [])
            self.assertEqual(observed["cleanup_calls"], [])
            self.assertTrue(observed["child_exists"])
            self.assertEqual(observed["capture"].__name__, "capture")

        def test_default_plan_stale_context_source_digest_refuses_and_cleans(self):
            observed = self._default_plan_invoke("digest")
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], SourceBindingError)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_wrong_context_source_count_refuses_and_cleans(self):
            observed = self._default_plan_invoke("count")
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], SourceBindingError)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_wrong_runtime_refuses_and_cleans(self):
            observed = self._default_plan_invoke(runtime_value="Python 3.13.18")
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertEqual(str(observed["error"]), "installed full-run context runtime mismatch")
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_missing_runtime_refuses_and_cleans(self):
            observed = self._default_plan_invoke(runtime_value="missing")
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertEqual(str(observed["error"]), "installed full-run context runtime mismatch")
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_nontext_runtime_refuses_and_cleans(self):
            observed = self._default_plan_invoke(runtime_value=31317)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertEqual(str(observed["error"]), "installed full-run context runtime mismatch")
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_wrong_format_refuses_and_cleans(self):
            observed = self._default_plan_invoke(format_value="NN59-context-v2")
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertEqual(str(observed["error"]), "installed full-run context format mismatch")
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_missing_format_refuses_and_cleans(self):
            observed = self._default_plan_invoke(format_value="__missing__")
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertEqual(str(observed["error"]), "installed full-run context format mismatch")
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_nontext_format_refuses_and_cleans(self):
            observed = self._default_plan_invoke(format_value=31317)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertEqual(str(observed["error"]), "installed full-run context format mismatch")
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def _assert_platform_refusal(self, platform_value):
            observed = self._default_plan_invoke(platform_value=platform_value)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertEqual(str(observed["error"]), "installed full-run context platform mismatch")
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_wrong_platform_prefix_refuses_and_cleans(self):
            self._assert_platform_refusal("darwin-synthetic")

        def test_default_plan_missing_platform_refuses_and_cleans(self):
            self._assert_platform_refusal("__missing__")

        def test_default_plan_malformed_platform_refuses_and_cleans(self):
            for platform_value in (31317, "linux-", "linux-μ", "linux-" + "x" * 59):
                with self.subTest(platform_value=platform_value):
                    self._assert_platform_refusal(platform_value)

        def _assert_packages_refusal(self, packages_value):
            observed = self._default_plan_invoke(packages_value=packages_value)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertEqual(
                str(observed["error"]),
                "installed full-run context packages must be a list of 1 to 8 entries",
            )
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_wrong_packages_container_refuses_and_cleans(self):
            self._assert_packages_refusal({"0": "synthetic"})

        def test_default_plan_missing_or_empty_packages_refuse_and_clean(self):
            for packages_value in ("__missing__", []):
                with self.subTest(packages_value=packages_value):
                    self._assert_packages_refusal(packages_value)

        def test_default_plan_nine_packages_refuses_and_cleans(self):
            self._assert_packages_refusal([None] * 9)

        def test_default_plan_eight_packages_hands_off(self):
            packages = [
                {"name": "alpha", "version": ""},
                {"name": "beta", "version": "x" * 32},
                {"name": "delta", "version": "v2"},
                {"name": "eta", "version": ""},
                {"name": "gamma", "version": "x" * 32},
                {"name": "mu", "version": "0"},
                {"name": "omega", "version": ""},
                {"name": "zeta", "version": "value"},
            ]
            observed = self._default_plan_invoke(packages_value=packages)
            self.assertTrue(observed["handed_off"])
            self.assertEqual(observed["context_packages"], packages)
            self.assertEqual(observed["cleanup_calls"], [])
            self.assertTrue(observed["child_exists"])

        def _assert_package_row_refusal(self, packages_value, row_index):
            observed = self._default_plan_invoke(packages_value=packages_value)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("must have exact ordered keys", str(observed["error"]))
            self.assertIn(f"packages[{row_index}]", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_nonobject_package_row_refuses_and_cleans(self):
            self._assert_package_row_refusal([None], 0)

        def test_default_plan_missing_package_key_refuses_and_cleans(self):
            self._assert_package_row_refusal([{"name": "synthetic"}], 0)

        def test_default_plan_extra_package_key_refuses_and_cleans(self):
            self._assert_package_row_refusal(
                [{"name": "synthetic", "version": "1.0", "extra": True}], 0
            )

        def test_default_plan_reordered_package_keys_refuses_and_cleans(self):
            self._assert_package_row_refusal([{"version": "1.0", "name": "synthetic"}], 0)

        def test_default_plan_malformed_later_package_row_refuses_and_cleans(self):
            self._assert_package_row_refusal(
                [
                    {"name": "valid", "version": "1.0"},
                    {"name": "malformed"},
                ],
                1,
            )

        def _assert_package_version_refusal(self, packages_value):
            observed = self._default_plan_invoke(packages_value=packages_value)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertEqual(str(observed["error"]), "invalid package version")
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_nontext_package_version_refuses_and_cleans(self):
            self._assert_package_version_refusal([{"name": "synthetic", "version": 7}])

        def test_default_plan_nonascii_package_version_refuses_and_cleans(self):
            self._assert_package_version_refusal([{"name": "synthetic", "version": "μ"}])

        def test_default_plan_33byte_package_version_refuses_and_cleans(self):
            self._assert_package_version_refusal([{"name": "synthetic", "version": "x" * 33}])

        def test_default_plan_later_bad_package_version_refuses_and_cleans(self):
            self._assert_package_version_refusal([
                {"name": "first", "version": "1.0"},
                {"name": "second", "version": "x" * 33},
            ])

        def _assert_package_name_refusal(self, packages_value):
            observed = self._default_plan_invoke(packages_value=packages_value)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertEqual(str(observed["error"]), "invalid package name")
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_nontext_package_name_refuses_and_cleans(self):
            self._assert_package_name_refusal([{"name": 7, "version": "1.0"}])

        def test_default_plan_empty_package_name_refuses_and_cleans(self):
            self._assert_package_name_refusal([{"name": "", "version": "1.0"}])

        def test_default_plan_nonascii_package_name_refuses_and_cleans(self):
            self._assert_package_name_refusal([{"name": "synthétic", "version": "1.0"}])

        def test_default_plan_49byte_package_name_refuses_and_cleans(self):
            self._assert_package_name_refusal([{"name": "x" * 49, "version": "1.0"}])

        def test_default_plan_later_bad_package_name_refuses_and_cleans(self):
            self._assert_package_name_refusal([
                {"name": "first", "version": "1.0"},
                {"name": "x" * 49, "version": "1.0"},
            ])

        def _assert_package_order_refusal(self, packages_value):
            observed = self._default_plan_invoke(packages_value=packages_value)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertEqual(str(observed["error"]), "packages must be sorted by unique name")
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_descending_package_names_refuse_and_clean(self):
            self._assert_package_order_refusal([
                {"name": "zeta", "version": "1.0"},
                {"name": "alpha", "version": "1.0"},
            ])

        def test_default_plan_equal_adjacent_package_names_refuse_and_clean(self):
            self._assert_package_order_refusal([
                {"name": "duplicate", "version": "1.0"},
                {"name": "duplicate", "version": "2.0"},
            ])

        def test_default_plan_nonadjacent_duplicate_package_name_refuses_and_cleans(self):
            self._assert_package_order_refusal([
                {"name": "alpha", "version": "1.0"},
                {"name": "beta", "version": "1.0"},
                {"name": "alpha", "version": "2.0"},
            ])

        def test_default_plan_case_and_prefix_distinct_package_names_handoff(self):
            packages = [
                {"name": "Pkg", "version": "1"},
                {"name": "pkg", "version": "2"},
                {"name": "pkg-a", "version": "3"},
            ]
            observed = self._default_plan_invoke(packages_value=packages)
            self.assertTrue(observed["handed_off"])
            self.assertEqual(observed["context_packages"], packages)
            self.assertEqual(observed["cleanup_calls"], [])
            self.assertTrue(observed["child_exists"])

        def test_default_plan_individual_name_error_precedes_package_order(self):
            observed = self._default_plan_invoke(packages_value=[
                {"name": "zeta", "version": "1.0"},
                {"name": "x" * 49, "version": "1.0"},
            ])
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertEqual(str(observed["error"]), "invalid package name")
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_48byte_package_name_hands_off(self):
            package = {"name": "x" * 48, "version": "1.0"}
            observed = self._default_plan_invoke(packages_value=[package])
            self.assertTrue(observed["handed_off"])
            self.assertEqual(observed["context_packages"], [package])
            self.assertEqual(observed["cleanup_calls"], [])
            self.assertTrue(observed["child_exists"])

        def test_default_plan_version_error_precedes_name_error(self):
            observed = self._default_plan_invoke(packages_value=[
                {"name": "", "version": "1.0"},
                {"name": "second", "version": 7},
            ])
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertEqual(str(observed["error"]), "invalid package version")
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_package_shape_error_precedes_version_pass(self):
            observed = self._default_plan_invoke(packages_value=[
                {"name": "first", "version": 7},
                {"name": "second"},
            ])
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("must have exact ordered keys", str(observed["error"]))
            self.assertIn("packages[1]", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 17)
            self.assertEqual(observed["root_reads"], [])
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_bad_site_root_paths_refuse_and_clean(self):
            paths = (
                None,
                "relative/path",
                "/a/./b",
                "/a/../b",
                "/a//b",
                "/a\\b",
                "/" + "x" * 4096,
                "/" + "é" * 2048,
            )
            for site_root in paths:
                with self.subTest(site_root=site_root):
                    observed = self._default_plan_invoke(site_root_value=site_root)
                    self.assertFalse(observed["handed_off"])
                    self.assertIsInstance(observed["error"], ValueError)
                    self.assertIn("installed absolute path", str(observed["error"]))
                    self.assertEqual(observed["source_reads"], 34)
                    self.assertEqual(observed["cleanup_calls"], ["cleanup"])
                    self.assertFalse(observed["child_exists"])

        def test_default_plan_exact_4096_byte_site_root_hands_off(self):
            site_root = "/" + "x" * 4095
            self.assertEqual(len(site_root.encode("utf-8")), 4096)
            observed = self._default_plan_invoke(site_root_value=site_root)
            self.assertTrue(observed["handed_off"])
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["cleanup_calls"], [])
            self.assertTrue(observed["child_exists"])

        def test_default_plan_path_validation_precedes_external_reference(self):
            observed = self._default_plan_invoke(
                site_root_value="relative/path",
                artifact_reference={"artifact_manifest_sha256": "bad", "qualification_sha256": "d" * 64},
            )
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("installed absolute path", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_backslash_input_dir_refuses_and_cleans(self):
            observed = self._default_plan_invoke(input_dir_name="input\\owned")
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("installed absolute path", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_invalid_tool_digest_refuses_and_cleans(self):
            for tool_sha256 in (None, "A" * 64, "a" * 63):
                with self.subTest(tool_sha256=tool_sha256):
                    observed = self._default_plan_invoke(tool_sha256=tool_sha256)
                    self.assertFalse(observed["handed_off"])
                    self.assertIsInstance(observed["error"], ValueError)
                    self.assertIn("invalid digest", str(observed["error"]))
                    self.assertEqual(observed["source_reads"], 34)
                    self.assertEqual(observed["cleanup_calls"], ["cleanup"])
                    self.assertFalse(observed["child_exists"])

        def test_default_plan_all_zero_tool_digest_hands_off(self):
            observed = self._default_plan_invoke(tool_sha256="0" * 64)
            self.assertTrue(observed["handed_off"])
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["cleanup_calls"], [])
            self.assertTrue(observed["child_exists"])

        def test_default_plan_long_run_root_argument_refuses_and_cleans(self):
            for run_root_name in ("r" * 5000, "é" * 2048):
                with self.subTest(run_root_name_length=len(run_root_name)):
                    observed = self._default_plan_invoke(run_root_name=run_root_name)
                    self.assertFalse(observed["handed_off"])
                    self.assertIsInstance(observed["error"], ValueError)
                    self.assertIn("installed argv bounds", str(observed["error"]))
                    self.assertEqual(observed["source_reads"], 34)
                    self.assertEqual(observed["cleanup_calls"], ["cleanup"])
                    self.assertFalse(observed["child_exists"])

        def test_default_plan_oversize_command_identity_refuses_and_cleans(self):
            observed = self._default_plan_invoke(case_root_name="r" * 2000, run_root_name="__case_root_runs__")
            if observed["handed_off"]:
                self.assertGreater(observed["max_command_identity_size"], 8192)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("installed command identity cap", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_distinct_run_root_refuses_and_cleans(self):
            observed = self._default_plan_invoke(run_root_name="__different_case_root_runs__")
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("installed command run-root binding", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_default_plan_total_bytes_refuse_after_command_rows(self):
            case_root_name = "/".join("r" * 102 for _ in range(10))
            site_root = "/" + "/".join(["\x01" * 200] * 20 + ["\x01" * 75])
            self.assertEqual(len(site_root.encode("utf-8")), 4096)
            observed = self._default_plan_invoke(
                case_root_name=case_root_name,
                run_root_name="__case_root_runs__",
                site_root_value=site_root,
            )
            if observed["handed_off"]:
                self.assertGreater(observed["plan_byte_length"], 65536)
                self.assertLessEqual(observed["max_command_identity_size"], 8192)
            self.assertFalse(observed["handed_off"])
            self.assertIsInstance(observed["error"], ValueError)
            self.assertIn("output JSON byte/type cap", str(observed["error"]))
            self.assertEqual(observed["source_reads"], 34)
            self.assertEqual(observed["cleanup_calls"], ["cleanup"])
            self.assertFalse(observed["child_exists"])

        def test_pure_installed_context_parser_entrypoint(self):
            self.assertIsNotNone(installed_context_parser, "pure parser entrypoint is absent")
            if installed_context_parser is None:
                return
            document = {"run_id": "full-run", "source_revision": "a" * 40, "source_files": []}
            raw = compact_bytes(document).decode("utf-8")
            self.assertEqual(installed_context_parser(raw, "full-run", "control"), document)
            with self.assertRaisesRegex(ValueError, "context provider must return text"):
                installed_context_parser(None, "full-run", "control")
            with self.assertRaisesRegex(ValueError, "exceeds 4096-byte context limit"):
                installed_context_parser("x" * 4097, "full-run", "control")
            with self.assertRaisesRegex(ValueError, "exceeds 4096-byte context limit"):
                installed_context_parser("é" * 2049, "full-run", "control")
            with self.assertRaisesRegex(ValueError, "must use canonical compact JSON"):
                installed_context_parser(raw + " ", "full-run", "control")
            wrong_run = compact_bytes({**document, "run_id": "other-run"}).decode("utf-8")
            with self.assertRaisesRegex(ValueError, "run_id mismatch"):
                installed_context_parser(wrong_run, "full-run", "control")

    return InstalledSourceOnlyPreProbeControls
