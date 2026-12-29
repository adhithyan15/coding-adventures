def make_controls(
    unittest,
    tempfile,
    Path,
    cli_tests,
    inert_source_binding,
    installed_controller,
    SourceBindingError,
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

    return InstalledSourceOnlyPreProbeControls
