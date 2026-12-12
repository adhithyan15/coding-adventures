"""Exercise build-history semantics independently of native kernel availability."""

import hashlib
import importlib.util
import json
import pathlib
import subprocess
import tempfile
import sys
import io
import contextlib
import tarfile
import types
import unittest
from unittest import mock

SCRIPT = pathlib.Path(__file__).resolve().parents[2] / "programs/go/kiln/ci/declared_package.py"
sys.path.insert(0, str(SCRIPT.parent))
spec = importlib.util.spec_from_file_location("declared_package", SCRIPT)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


def change(key, value, previous=()):
    return {"key": key, "previous": sorted(previous), "value": value}


def file_value(data=b"package example\n"):
    return {"sha256": hashlib.sha256(data).hexdigest(), "mode": 0o644}


def shard(*changes, note="Explain the change."):
    data = m.shard_bytes(changes, note)
    return {f"kiln-{m.digest(data)}.json": data}


class HistoryTests(unittest.TestCase):
    def test_disjoint_edits_commute_without_a_shared_sequence(self):
        a, b = change("a.go", file_value(b"a")), change("b.go", file_value(b"b"))
        history = shard(a) | shard(b)
        self.assertEqual(m.replay(history), m.replay(dict(reversed(list(history.items())))))
        self.assertEqual(set(m.replay(history)["values"]), {"a.go", "b.go"})

    def test_fork_refuses_until_an_explicit_join(self):
        a = change("a.go", file_value(b"a"))
        b = change("a.go", file_value(b"b"), [m.identity(a)])
        c = change("a.go", file_value(b"c"), [m.identity(a)])
        history = shard(a) | shard(b) | shard(c)
        with self.assertRaisesRegex(ValueError, "unresolved"):
            m.replay(history)
        joined = change("a.go", file_value(b"joined"), [m.identity(b), m.identity(c)])
        self.assertEqual(m.replay(history | shard(joined))["values"]["a.go"], joined["value"])

    def test_recipe_forks_have_the_same_rules_as_files(self):
        a = change("@recipe", m.RECIPE)
        b = change("@recipe", m.RECIPE, [m.identity(a)])
        other = dict(m.RECIPE, inputs=["*.go", "go.mod"])
        c = change("@recipe", other, [m.identity(a)])
        with self.assertRaisesRegex(ValueError, "unresolved"):
            m.replay(shard(a) | shard(b) | shard(c))

    def test_missing_or_cross_key_predecessors_refuse(self):
        for previous in [["0" * 64], [m.identity(change("b.go", file_value()))]]:
            with self.subTest(previous=previous), self.assertRaisesRegex(ValueError, "predecessor"):
                m.replay(shard(change("a.go", file_value(), previous)))

    def test_delete_and_recreate_preserve_the_chain(self):
        a = change("a.go", file_value())
        deleted = change("a.go", None, [m.identity(a)])
        recreated = change("a.go", file_value(b"new"), [m.identity(deleted)])
        history = shard(a) | shard(deleted)
        self.assertIsNone(m.replay(history)["values"]["a.go"])
        self.assertEqual(m.replay(history | shard(recreated))["values"]["a.go"], recreated["value"])

    def test_tampering_refuses(self):
        history = shard(change("a.go", file_value()))
        name, data = next(iter(history.items()))
        with self.assertRaisesRegex(ValueError, "digest"):
            m.replay({name: data + b"edited"})

    def test_ordinary_markdown_is_not_a_build_instruction(self):
        self.assertEqual(m.replay({"ordinary.md": b"### A release\n\nRun anything? No.\n"})["values"], {})
        with self.assertRaises(ValueError):
            m.replay({"kiln-" + "0" * 64 + ".json": b"not JSON"})

    def test_duplicate_json_keys_and_unknown_fields_refuse(self):
        for body in [
            '{"schema":"kiln-change/1","schema":"kiln-change/1","package":"go/bitset","changes":[]}',
            json.dumps({"schema": "kiln-change/1", "package": "go/bitset", "changes": [], "extra": 1}),
        ]:
            data = body.encode()
            with self.subTest(body=body), self.assertRaises(ValueError):
                m.replay({f"kiln-{m.digest(data)}.json": data})

    def test_invalid_paths_values_and_predecessor_order_refuse(self):
        bad = [
            change("../escape.go", file_value()), change("/absolute.go", file_value()),
            change("sdk/x.go", file_value()), change("a.go", {"sha256": "bad", "mode": 420}),
            change("a.go", {"sha256": "0" * 64, "mode": True}),
            {"key": "a.go", "previous": ["1" * 64, "0" * 64], "value": file_value()},
            change("@recipe", None),
            change("a.go", file_value(), ["0" * 64, "0" * 64]),
        ]
        for entry in bad:
            with self.subTest(entry=entry), self.assertRaises(ValueError):
                m.replay(shard(entry))

    def test_duplicate_key_within_a_shard_refuses(self):
        a = change("a.go", file_value())
        with self.assertRaises(ValueError):
            m.replay(shard(a, a))

    def test_version_note_and_changes_shape_are_checked_after_hash_validation(self):
        original = json.loads(next(iter(shard(change("a.go", file_value())).values())))
        for update in [{"schema": "kiln-change/2"}, {"package": "other/package"},
                       {"note": ""}, {"note": None}, {"changes": []}, {"changes": {}}]:
            data = json.dumps(dict(original, **update)).encode()
            with self.subTest(update=update), self.assertRaises(ValueError):
                m.replay({f"kiln-{m.digest(data)}.json": data})
        self.assertEqual(m.replay(shard(change("a.go", file_value())))["values"]["a.go"], file_value())

    def test_shard_limit_is_checked_even_for_nonexecutable_notes(self):
        with self.assertRaisesRegex(ValueError, "shard exceeds"):
            m.replay({"ordinary.md": b"a" * ((1 << 20) + 1)})

    def test_notes_are_not_recipe_instructions_and_identical_facts_deduplicate(self):
        fact = change("a.go", file_value())
        one = shard(fact, note="First explanation")
        two = shard(fact, note="echo this note must never become an argv")
        merged = m.replay(one | two)
        self.assertEqual(merged["values"], m.replay(one)["values"])
        self.assertEqual(merged["heads"], m.replay(one)["heads"])
        self.assertNotIn("echo", m.render_build(m.RECIPE, ["a.go"]))

    def test_recipe_rejects_undeclared_tools_empty_phases_and_hidden_arguments(self):
        bad = [dict(m.RECIPE, tools=["copy"]), dict(m.RECIPE, build=[]),
               dict(m.RECIPE, test="not an argv list"), dict(m.RECIPE, build=[["undeclared"]]),
               dict(m.RECIPE, test=[["pilot-go", "test\nnext-command"]])]
        for recipe in bad:
            with self.subTest(recipe=recipe), self.assertRaises(ValueError):
                m.validate_recipe(recipe)

    def test_compaction_preserves_sorted_values_heads_and_history(self):
        history = shard(change("z.go", file_value())) | shard(change("a.go", file_value()))
        state = m.replay(history)
        snapshot = m.compact(state)
        self.assertEqual(snapshot, m.compact(m.replay(dict(reversed(list(history.items()))))))
        self.assertEqual(json.loads(snapshot)["state"], state)

    def test_generated_build_declares_exact_inputs_outputs_and_literal_argv(self):
        build = m.render_build(m.RECIPE, ["z.go", "sdk/src/runtime/x.go", "a.go"])
        self.assertTrue(build.startswith("kiln 1\n"))
        self.assertIn('inputs: ("a.go" "sdk/src/runtime/x.go" "z.go")', build)
        self.assertIn('outputs: ("bitset.test")', build)
        self.assertIn('"pilot-go" "build"', build)
        self.assertIn('"pilot-go" "test"', build)


@unittest.skipUnless(sys.platform == "linux", "pilot host adapter is Linux-only")
class CheckoutTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.pkg = pathlib.Path(self.tmp.name)
        (self.pkg / "a.go").write_bytes(b"package example\n")
        (self.pkg / "go.mod").write_text("module example\n")
        (self.pkg / "go.mod").chmod(0o644)
        (self.pkg / "a.go").chmod(0o644)

    def history(self):
        files = m.capture(self.pkg, m.RECIPE["inputs"])
        changes = [change("@recipe", m.RECIPE)]
        changes.extend(change(k, m.file_fact(v)) for k, v in files.items())
        return shard(*changes), files

    def test_stale_unrecorded_added_removed_and_renamed_inputs_refuse(self):
        history, files = self.history()
        state = m.replay(history)
        m.verify_files(state, files)
        variants = [dict(files, **{"a.go": b"changed"}), dict(files, **{"b.go": b"added"}),
                    {k: v for k, v in files.items() if k != "a.go"}]
        for current in variants:
            with self.subTest(current=current), self.assertRaisesRegex(ValueError, "record"):
                m.verify_files(state, current)

    def test_recorder_only_emits_changed_keys_and_updates_hashes(self):
        history, files = self.history()
        state = m.replay(history)
        files["a.go"] = b"changed"
        changes = m.changes_for(state, files, m.RECIPE)
        self.assertEqual([c["key"] for c in changes], ["a.go"])
        final = m.replay(history | shard(*changes))
        m.verify_files(final, files)
        self.assertEqual(m.changes_for(final, files, m.RECIPE), [])

    def test_symlink_and_special_mode_are_not_hashed_as_source(self):
        (self.pkg / "link.go").symlink_to("a.go")
        with self.assertRaises((ValueError, OSError)):
            m.capture(self.pkg, ["*.go"])
        (self.pkg / "link.go").unlink()
        (self.pkg / "a.go").chmod(0o755)
        with self.assertRaises((ValueError, OSError)):
            m.capture(self.pkg, ["*.go"])

    def test_unselected_files_are_not_staged(self):
        (self.pkg / "secret.txt").write_text("not an input")
        self.assertEqual(set(m.capture(self.pkg, ["*.go"])), {"a.go"})

    def test_duplicate_and_escaping_recipe_fields_refuse(self):
        for recipe in [dict(m.RECIPE, outputs=["../out"]), dict(m.RECIPE, inputs=["**/*.go"]),
                       dict(m.RECIPE, tools=["pilot-go", "pilot-go"]), dict(m.RECIPE, unknown=True)]:
            with self.subTest(recipe=recipe), self.assertRaises(ValueError):
                m.validate_recipe(recipe)

    def test_atime_changes_do_not_refuse_unchanged_bytes(self):
        path = self.pkg / "a.go"
        st = path.stat()
        fields = {name: getattr(st, name) for name in
                  ["st_dev", "st_ino", "st_mode", "st_size", "st_mtime_ns", "st_ctime_ns"]}
        before = types.SimpleNamespace(**fields, st_atime_ns=1)
        after = types.SimpleNamespace(**fields, st_atime_ns=2)
        with mock.patch.object(m.os, "fstat", side_effect=[before, after]):
            self.assertEqual(m.regular_bytes(path), path.read_bytes())

    def test_content_metadata_changes_are_refused(self):
        path = self.pkg / "a.go"
        before = path.stat()
        fields = {name: getattr(before, name) for name in
                  ["st_dev", "st_ino", "st_mode", "st_size", "st_mtime_ns", "st_ctime_ns"]}
        fields["st_mtime_ns"] += 1
        with mock.patch.object(m.os, "fstat", side_effect=[before, types.SimpleNamespace(**fields)]):
            with self.assertRaisesRegex(ValueError, "changed"):
                m.regular_bytes(path)


@unittest.skipUnless(sys.platform == "linux", "pilot host adapter is Linux-only")
class CommandAdapterTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = pathlib.Path(self.tmp.name)
        self.repo = self.root / "repo"
        self.package = self.repo / m.PACKAGE_PATH
        self.package.mkdir(parents=True)
        for name, data in {"a.go": b"package example\n", "go.mod": b"module example\n"}.items():
            (self.package / name).write_bytes(data)
            (self.package / name).chmod(0o644)

    def command(self, *args):
        raw, err = io.BytesIO(), io.StringIO()
        out = io.TextIOWrapper(raw, encoding="utf-8", write_through=True)
        try:
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                rc = m.main([*args, "--repo", str(self.repo)])
            return rc, raw.getvalue().decode(), err.getvalue()
        finally:
            out.detach()

    def record(self):
        self.assertEqual(self.command("record", "--note", "Initial inputs")[0], 0)

    def test_record_plan_compact_delta_and_noop(self):
        self.record()
        self.assertEqual(len(list((self.package / "CHANGELOG.d").glob("*.json"))), 1)
        rc, out, err = self.command("plan")
        self.assertEqual((rc, err), (0, ""))
        self.assertIn("kiln 1", out)
        self.assertEqual(json.loads(self.command("compact")[1])["schema"], "kiln-change-snapshot/1")
        self.assertIn("No build facts changed", self.command("record", "--note", "No source change")[1])
        (self.package / "a.go").write_bytes(b"changed")
        self.assertEqual(self.command("plan")[0], 1)
        self.assertEqual(self.command("record", "--note", "Change the source")[0], 0)
        self.assertEqual(self.command("plan")[0], 0)

    def test_cli_rejects_missing_note_recipe_and_build_arguments(self):
        self.assertEqual(self.command("record")[0], 1)
        self.assertEqual(self.command("plan")[0], 1)
        self.record()
        self.assertEqual(self.command("build")[0], 1)
        self.assertEqual(self.command("build", "--output", str(self.repo / "generated"),
                                      "--sdk-archive", "missing", "--kiln", "missing")[0], 1)
        wrong_recipe = self.root / "recipe.json"
        wrong_recipe.write_text('{"unknown":true}')
        self.assertEqual(self.command("record", "--note", "Bad", "--recipe", str(wrong_recipe))[0], 1)

    def test_empty_package_still_requires_a_recorded_recipe_for_every_nonrecord_command(self):
        for path in self.package.iterdir():
            path.unlink()
        for command in ["plan", "compact", "build"]:
            with self.subTest(command=command):
                rc, out, err = self.command(command)
                self.assertEqual((rc, out), (1, ""))
                self.assertIn("recipe", err)
        self.assertEqual(self.command("record", "--note", "Explicit empty-package declaration")[0], 0)
        self.assertEqual(self.command("plan")[0], 0)

    def test_record_does_not_publish_history_past_the_readers_limit(self):
        self.record()
        history = m.load_history(self.package)
        (self.package / "a.go").write_bytes(b"changed")
        with mock.patch.object(m.core, "MAX_HISTORY", sum(map(len, history.values()))):
            rc, _, err = self.command("record", "--note", "This exceeds the retained history budget")
        self.assertEqual(rc, 1)
        self.assertIn("limit", err)
        self.assertEqual(m.load_history(self.package), history)

    def test_conflicting_source_tips_need_explicit_resolution(self):
        self.record()
        history = m.load_history(self.package)
        state = m.replay(history)
        parent = state["heads"]["a.go"]
        for value in [b"branch one", b"branch two"]:
            data = m.shard_bytes([change("a.go", file_value(value), parent)], "Independent branch")
            (self.package / "CHANGELOG.d" / f"kiln-{m.digest(data)}.json").write_bytes(data)
        self.assertEqual(self.command("plan")[0], 1)
        self.assertEqual(self.command("record", "--note", "Choose current source", "--resolve")[0], 0)
        self.assertEqual(self.command("plan")[0], 0)

    def test_oversized_resolution_is_not_published_as_an_unreadable_shard(self):
        self.record()
        parent = m.replay(m.load_history(self.package))["heads"]["a.go"]
        directory = self.package / "CHANGELOG.d"
        for index in range(65):
            data = m.shard_bytes([change("a.go", file_value(str(index).encode()), parent)],
                                 f"Independent branch {index}")
            (directory / f"kiln-{m.digest(data)}.json").write_bytes(data)
        before = m.load_history(self.package)
        self.assertEqual(len(m.replay(before, allow_forks=True)["heads"]["a.go"]), 65)
        rc, _, err = self.command("record", "--note", "Resolve all current tips", "--resolve")
        self.assertEqual(rc, 1)
        self.assertIn("predecessor list", err)
        self.assertEqual(m.load_history(self.package), before)

    def test_recorded_rename_updates_both_paths_and_preserves_tombstone(self):
        self.record()
        (self.package / "a.go").rename(self.package / "renamed.go")
        self.assertEqual(self.command("plan")[0], 1)
        self.assertEqual(self.command("record", "--note", "Rename the source file")[0], 0)
        state = m.replay(m.load_history(self.package))
        self.assertIsNone(state["values"]["a.go"])
        self.assertEqual(state["values"]["renamed.go"], file_value())
        self.assertEqual(self.command("plan")[0], 0)

    def sdk_archive(self):
        # A tiny explicitly pinned unit-test SDK. These bytes are NEVER used
        # as runtime qualification or as a substitute for the official SDK.
        archive = self.root / "unit-sdk.tar"
        files = {"go/VERSION": b"unit SDK", "go/go.env": b"GOTOOLCHAIN=local\n",
                 "go/src/fmt/fmt.go": b"package fmt", "go/pkg/include/textflag.h": b"header",
                 "go/bin/go": b"unit go"}
        files.update({f"go/pkg/tool/linux_amd64/{name}": name.encode() for name in m.GO_TOOLS})
        with tarfile.open(archive, "w") as bundle:
            for name, data in files.items():
                info = tarfile.TarInfo(name)
                info.size, info.mode = len(data), 0o644
                bundle.addfile(info, io.BytesIO(data))
        return archive

    def test_sdk_archive_digest_and_member_type_checks(self):
        archive = self.sdk_archive()
        with self.assertRaisesRegex(ValueError, "digest"):
            m.safe_sdk(archive, self.root / "reject")
        with mock.patch.object(m, "SDK_SHA256", m.digest(archive.read_bytes())):
            self.assertEqual(m.safe_sdk(archive, self.root / "sdk") / "VERSION",
                             self.root / "sdk/go/VERSION")
        hostile = self.root / "hostile.tar"
        with tarfile.open(hostile, "w") as bundle:
            info = tarfile.TarInfo("go/escape")
            info.type, info.linkname = tarfile.SYMTYPE, "/outside"
            bundle.addfile(info)
        with mock.patch.object(m, "SDK_SHA256", m.digest(hostile.read_bytes())):
            with self.assertRaisesRegex(ValueError, "member"):
                m.safe_sdk(hostile, self.root / "hostile")

    def test_prepare_materializes_only_declared_sources_and_cas_objects(self):
        self.record()
        state = m.replay(m.load_history(self.package))
        files = m.capture(self.package, m.RECIPE["inputs"])
        archive = self.sdk_archive()
        driver = self.repo / "code/programs/go/kiln/testdata/declared-package-tool/main.go"
        driver.parent.mkdir(parents=True)
        driver.write_bytes(b"unit driver source")
        kiln = self.root / "kiln"
        kiln.write_bytes(b"unit executor identity")
        destination = self.root / "generated"

        def command(argv, cwd, env, timeout=600):
            self.assertEqual(env["GOPROXY"], "off")
            self.assertNotIn("GITHUB_TOKEN", env)
            if "list" in argv:
                sdk = pathlib.Path(env["GOROOT"])
                return json.dumps({"Standard": True, "Dir": str(sdk / "src/fmt"),
                                   "GoFiles": ["fmt.go"]}).encode()
            pathlib.Path(argv[argv.index("-o") + 1]).write_bytes(b"unit static driver")
            return b""

        with mock.patch.object(m, "SDK_SHA256", m.digest(archive.read_bytes())):
            with mock.patch.object(m, "run_checked", side_effect=command):
                manifest = m.prepare(self.repo, destination, archive, state, files, kiln)
                with self.assertRaises(FileExistsError):
                    m.prepare(self.repo, destination, archive, state, files, kiln)
        self.assertFalse((self.package / "BUILD").exists())
        self.assertEqual((destination / "source/bitset/a.go").read_bytes(), files["a.go"])
        cas = destination / "cas/sha256"
        for address in cas.iterdir():
            self.assertEqual(address.name, m.digest(address.read_bytes()))
        self.assertEqual(m.digest((cas / manifest["graph_sha256"]).read_bytes()), manifest["graph_sha256"])
        graph = json.loads((cas / manifest["graph_sha256"]).read_bytes())
        component = json.loads((cas / graph["build"]["stages"]["cas"]).read_bytes())
        self.assertEqual(graph["build"]["stages"]["cas"], manifest["cas_component_sha256"])
        self.assertEqual(set(component["objects"]), set(m.cas_source_paths()))
        for name, path in m.cas_source_paths().items():
            address = component["objects"][name]
            self.assertEqual(address, m.digest(path.read_bytes()))
            self.assertEqual((cas / address).read_bytes(), path.read_bytes())
        ci = json.loads((cas / graph["build"]["stages"]["ci"]).read_bytes())
        self.assertEqual(graph["build"]["stages"]["ci"], manifest["ci_component_sha256"])
        self.assertEqual(set(ci["objects"]), set(m.ci_source_paths()))
        self.assertIn("output_results.py", ci["objects"])

    def test_dependency_discovery_refuses_foreign_modules(self):
        sdk = self.root / "sdk"
        (sdk / "pkg/include").mkdir(parents=True)
        for imported in ["foreign/module", "github.com/adhithyan15/coding-adventures/code/packages/go/bitset_evil"]:
            with mock.patch.object(m, "run_checked", return_value=json.dumps({"ImportPath": imported}).encode()):
                with self.subTest(imported=imported), self.assertRaisesRegex(ValueError, "dependency"):
                    m.sdk_closure(sdk, self.package, self.root)

    def test_sdk_discovery_uses_coverage_and_follows_transitive_assembler_includes(self):
        sdk = self.root / "sdk"
        files = {
            "src/runtime/runtime.go": b"package runtime",
            "src/runtime/asm.s": b'#include "local.h"\n#include "textflag.h"\n#include "go_asm.h"\n',
            "src/runtime/local.h": b'#include "cgo/abi.h"\n',
            "src/runtime/cgo/abi.h": b'#include "../local.h"\n',
            "pkg/include/textflag.h": b"// SDK assembler include\n",
            "src/runtime/coverage/coverage.go": b"package coverage",
        }
        for name, data in files.items():
            path = sdk / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        packages = [
            {"Standard": True, "Dir": str(sdk / "src/runtime"), "GoFiles": ["runtime.go"],
             "SFiles": ["asm.s"], "HFiles": ["local.h"]},
            {"Standard": True, "Dir": str(sdk / "src/runtime/coverage"), "GoFiles": ["coverage.go"]},
            {"ImportPath": "github.com/adhithyan15/coding-adventures/code/packages/go/bitset.test"},
        ]
        stream = b"\n".join(json.dumps(package).encode() for package in packages)
        with mock.patch.object(m, "run_checked", return_value=stream) as command:
            selected = m.sdk_closure(sdk, self.package, self.root)
        self.assertIn("-cover", command.call_args.args[0])
        self.assertEqual(set(selected), set(files) | {"VERSION", "go.env"})
        self.assertNotIn("go_asm.h", selected)
        (sdk / "src/runtime/asm.s").write_bytes(b'#include "missing.h"\n')
        with mock.patch.object(m, "run_checked", return_value=stream):
            with self.assertRaisesRegex(ValueError, "unresolved SDK assembler include"):
                m.sdk_closure(sdk, self.package, self.root)

    def test_process_failure_is_reported_and_environment_is_explicit(self):
        with mock.patch.object(m.subprocess, "run", return_value=types.SimpleNamespace(returncode=2, stderr=b"diagnostic")):
            with self.assertRaisesRegex(ValueError, "diagnostic"):
                m.run_checked(["unit"], self.root, {})
        with mock.patch.object(m.subprocess, "run", return_value=types.SimpleNamespace(returncode=0, stdout=b"ok")):
            self.assertEqual(m.run_checked(["unit"], self.root, {}), b"ok")
        self.assertEqual(list(m.json_stream(b' {"one":1}\n {"two":2} ')), [{"one": 1}, {"two": 2}])

    def test_plan_cannot_override_authoritative_recipe(self):
        self.record()
        recipe = self.root / "recipe.json"
        recipe.write_bytes(m.canonical(m.RECIPE))
        self.assertEqual(self.command("plan", "--recipe", str(recipe))[0], 1)

    def execution_fixture(self):
        kiln = self.root / "unit-kiln"
        kiln.write_bytes(b"unit executor")
        destination = pathlib.Path(tempfile.mkdtemp(prefix="execution-", dir=self.root))
        manifest = {"executor_sha256": m.digest(kiln.read_bytes()),
                    "tools": {}, "outputs": ["bitset.test"], "graph_sha256": "1" * 64}
        receipt = {"schema": "kiln.native-run.v1", "package": "bitset", "target": "bitset",
                   "build_steps": 1, "test_steps": 1, "tools": [],
                   "outputs": [{"path": "bitset.test", "size": 3, "sha256": m.digest(b"out")}]}
        return kiln, destination, manifest, receipt

    def native_process(self, receipt, payload=b"out", *, extra=False, returncode=0):
        # A host protocol fixture, not native execution/sandbox qualification.
        def run(argv, **_):
            exports = pathlib.Path(argv[argv.index("--export-dir") + 1])
            (exports / "000000.blob").write_bytes(payload)
            if extra:
                (exports / "extra").write_bytes(b"unlisted")
            return types.SimpleNamespace(returncode=returncode,
                                         stdout=json.dumps(receipt, separators=(",", ":")).encode() + b"\n",
                                         stderr=b"")
        return run

    def test_execution_stores_actual_output_and_commits_read_verified_product_record(self):
        kiln, destination, manifest, receipt = self.execution_fixture()
        with mock.patch.object(m.subprocess, "run", side_effect=self.native_process(receipt)):
            self.assertEqual(m.execute(kiln, destination, manifest), receipt)
        journal = json.loads((destination / "execution.json").read_bytes())
        self.assertEqual(journal["exit_code"], 0)
        raw = (destination / "products.json").read_bytes()
        products = json.loads(raw)
        self.assertTrue(products["output_blobs_available"])
        self.assertEqual(products["schema"], "kiln-pilot-products/2")
        self.assertEqual(products["graph"], manifest["graph_sha256"])
        self.assertEqual(products["native_receipt_sha256"], m.digest((destination / "kiln.stdout").read_bytes()))
        cas = destination / "cas/sha256"
        self.assertEqual((cas / m.digest(b"out")).read_bytes(), b"out")
        self.assertEqual((cas / m.digest(raw)).read_bytes(), raw)
        self.assertFalse((destination / ".products.pending").exists())

    def test_export_tampering_extra_files_and_nonzero_exit_never_finalize_a_result(self):
        for payload, extra, returncode in [(b"bad", False, 0), (b"out", True, 0), (b"out", False, 1)]:
            with self.subTest(payload=payload, extra=extra, returncode=returncode):
                kiln, destination, manifest, receipt = self.execution_fixture()
                with mock.patch.object(m.subprocess, "run", side_effect=self.native_process(
                        receipt, payload, extra=extra, returncode=returncode)):
                    with self.assertRaises(ValueError):
                        m.execute(kiln, destination, manifest)
                self.assertFalse((destination / "products.json").exists())

    def test_timeout_retains_partial_streams_and_explicit_failure(self):
        kiln, destination, manifest, _ = self.execution_fixture()
        timeout = m.subprocess.TimeoutExpired(["unit"], 900, output=b"partial", stderr=b"error")
        with mock.patch.object(m.subprocess, "run", side_effect=timeout):
            with self.assertRaisesRegex(ValueError, "native Kiln build failed"):
                m.execute(kiln, destination, manifest)
        journal = json.loads((destination / "execution.json").read_bytes())
        self.assertEqual(journal["exit_code"], 124)
        self.assertTrue(journal["timed_out"])
        self.assertEqual((destination / "kiln.stdout").read_bytes(), b"partial")
        self.assertEqual((destination / "kiln.stderr").read_bytes(), b"error")

    def test_malformed_success_receipt_never_becomes_product_evidence(self):
        for output in [{"path": "bitset.test"}, {"path": "bitset.test", "size": True, "sha256": "bad"}]:
            kiln, destination, manifest, receipt = self.execution_fixture()
            receipt["outputs"] = [output]
            with mock.patch.object(m.subprocess, "run", return_value=types.SimpleNamespace(
                    returncode=0, stdout=json.dumps(receipt, separators=(",", ":")).encode() + b"\n", stderr=b"")):
                with self.assertRaises(ValueError):
                    m.execute(kiln, destination, manifest)
            self.assertFalse((destination / "cas").exists())

    def test_product_file_publication_never_overwrites_or_finalizes_a_failed_write(self):
        destination = pathlib.Path(tempfile.mkdtemp(dir=self.root))
        with mock.patch.object(m.os, "write", return_value=1):
            with self.assertRaisesRegex(OSError, "short"):
                m.publish_products(destination, b"a complete result")
        self.assertFalse((destination / "products.json").exists())
        m.publish_products(destination, b"first result")
        with self.assertRaises(FileExistsError):
            m.publish_products(destination, b"replacement")
        self.assertEqual((destination / "products.json").read_bytes(), b"first result")

    def test_postcommit_auxiliary_cleanup_failure_does_not_abort_valid_result(self):
        destination = pathlib.Path(tempfile.mkdtemp(dir=self.root))
        with mock.patch.object(m.os, "unlink", side_effect=OSError("unit cleanup failure")):
            m.publish_products(destination, b"committed result")
        self.assertEqual((destination / "products.json").read_bytes(), b"committed result")

    def test_product_record_readback_failure_and_existing_blob_corruption_never_finalize(self):
        library, _ = m.cas_implementation()
        for corruption in (False, True):
            kiln, destination, manifest, receipt = self.execution_fixture()
            if corruption:
                namespace = destination / "cas/sha256"
                namespace.mkdir(parents=True)
                (namespace / m.digest(b"out")).write_bytes(b"bad")
                scope = contextlib.nullcontext()
            else:
                scope = mock.patch.object(library.VerifiedCAS, "get", side_effect=[
                    b"out", library.BackendError("unit record readback failure")])
            with self.subTest(corruption=corruption), scope:
                with mock.patch.object(m.subprocess, "run", side_effect=self.native_process(receipt)):
                    with self.assertRaises((ValueError, OSError)):
                        m.execute(kiln, destination, manifest)
            self.assertFalse((destination / "products.json").exists())

    def test_products_close_failure_and_preexisting_pending_file_preserve_no_commit(self):
        destination = pathlib.Path(tempfile.mkdtemp(dir=self.root))
        original_close = m.os.close
        count = 0

        def close(fd):
            nonlocal count
            count += 1
            original_close(fd)
            if count == 1:
                raise OSError("unit precommit close failure")

        with mock.patch.object(m.os, "close", side_effect=close):
            with self.assertRaisesRegex(OSError, "close failure"):
                m.publish_products(destination, b"not committed")
        self.assertFalse((destination / "products.json").exists())
        (destination / ".products.pending").write_bytes(b"unrelated pending bytes")
        with self.assertRaises(FileExistsError):
            m.publish_products(destination, b"replacement")
        self.assertEqual((destination / ".products.pending").read_bytes(), b"unrelated pending bytes")

    def test_native_ordinal_reader_refuses_links_special_files_and_aliases(self):
        for kind in ("missing", "symlink", "fifo", "directory", "extra"):
            directory = pathlib.Path(tempfile.mkdtemp(dir=self.root))
            leaf = directory / "000000.blob"
            if kind == "symlink":
                leaf.symlink_to(self.package / "a.go")
            elif kind == "fifo":
                m.os.mkfifo(leaf)
            elif kind == "directory":
                leaf.mkdir()
            elif kind == "extra":
                leaf.write_bytes(b"out")
                (directory / "extra").write_bytes(b"extra")
            with self.subTest(kind=kind), self.assertRaises(ValueError):
                m.ExportedOutputs(directory, [{"path": "opaque", "size": 3}])
        directory = pathlib.Path(tempfile.mkdtemp(dir=self.root))
        alias = self.root / "export-alias"
        alias.symlink_to(directory, target_is_directory=True)
        with self.assertRaises(ValueError):
            m.ExportedOutputs(alias, [])

    def test_native_ordinal_reader_supports_empty_set_empty_bytes_and_explicit_scope(self):
        directory = pathlib.Path(tempfile.mkdtemp(dir=self.root))
        with m.ExportedOutputs(directory, []) as source:
            with self.assertRaises(KeyError):
                source.read("outside", 0)
        (directory / "000000.blob").write_bytes(b"")
        with m.ExportedOutputs(directory, [{"path": "../opaque/name", "size": 0}]) as source:
            self.assertEqual(source.read("../opaque/name", 0), b"")
        with self.assertRaisesRegex(ValueError, "closed"):
            source.read("../opaque/name", 0)


class ContentGraphTests(unittest.TestCase):
    def graph(self, source=b"source", adapter="1" * 64):
        # The generic graph accepts a non-language workflow too. It has no
        # knowledge of Go's SDK, module files or executable naming.
        recipe = {"inputs": ["*.svg"], "outputs": ["diagram.png"],
                  "tools": ["renderer"], "build": [["renderer", "render"]],
                  "test": [["renderer", "check"]]}
        return m.core.action_graph(recipe, {"diagram.svg": file_value(source)},
                                   {"renderer": "0" * 64}, "linux/amd64", {"adapter": adapter})

    def test_repeated_graph_operations_have_identical_addresses(self):
        self.assertEqual(self.graph(), self.graph())
        graph = self.graph()
        self.assertEqual(graph["test"]["dependencies"],
                         [{"action": m.identity(graph["build"]), "outputs": ["diagram.png"]}])

    def test_source_and_stage_changes_invalidate_both_action_identities(self):
        original = self.graph()
        for changed in [self.graph(source=b"changed"), self.graph(adapter="2" * 64)]:
            self.assertNotEqual(m.identity(original["build"]), m.identity(changed["build"]))
            self.assertNotEqual(m.identity(original["test"]), m.identity(changed["test"]))

    def test_graph_rejects_incomplete_tool_or_stage_identities_and_escaping_inputs(self):
        node = self.graph()["build"]
        recipe = {"inputs": ["*.svg"], "outputs": ["diagram.png"], "tools": ["renderer"],
                  "build": [["renderer", "render"]], "test": [["renderer", "check"]]}
        variants = [
            (node["inputs"], {}, node["stages"]),
            (node["inputs"], node["tools"], {"adapter": "not a digest"}),
            ({"../outside.svg": file_value()}, node["tools"], node["stages"]),
            ({"diagram.svg": {"mode": True, "sha256": "0" * 64}}, node["tools"], node["stages"]),
        ]
        for inputs, tools, stages in variants:
            with self.subTest(inputs=inputs, tools=tools, stages=stages), self.assertRaises(ValueError):
                m.core.action_graph(recipe, inputs, tools, "linux/amd64", stages)

    @unittest.skipUnless(sys.platform == "linux", "pilot CAS host binding is Linux-only")
    def test_content_store_is_idempotent_and_rejects_corruption(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            address = m.store_object(root, b"an object")
            self.assertEqual(address, m.store_object(root, b"an object"))
            obj = root / "sha256" / address
            self.assertEqual(obj.read_bytes(), b"an object")
            obj.chmod(0o600)
            obj.write_bytes(b"corrupt")
            with self.assertRaisesRegex(ValueError, "corrupt"):
                m.store_object(root, b"an object")

    def test_pilot_binds_the_public_cas_brick_and_closes_its_backend(self):
        backend = mock.MagicMock()
        scope = mock.MagicMock()
        scope.__enter__.return_value = backend
        algorithm = object()
        cas = mock.Mock()
        cas.put.return_value = types.SimpleNamespace(hex="a" * 64)
        library = types.SimpleNamespace(
            HashAlgorithm=mock.Mock(return_value=algorithm),
            FileBackend=mock.Mock(return_value=scope),
            VerifiedCAS=mock.Mock(return_value=cas),
            CorruptObject=ValueError, InvalidDigest=TypeError, MissingObject=KeyError,
            BackendError=OSError, ObjectTooLarge=OverflowError,
        )
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary) / "cas"
            with mock.patch.object(m, "cas_implementation", return_value=(library, {})):
                self.assertEqual(m.store_object(root, b"payload"), "a" * 64)
            self.assertTrue(root.is_dir())
            library.FileBackend.assert_called_once_with(root, max_object_bytes=128 << 20)
        library.VerifiedCAS.assert_called_once_with(backend, algorithm)
        cas.put.assert_called_once_with(b"payload")
        args = library.HashAlgorithm.call_args.args
        self.assertEqual(args[:2], ("sha256", 32))
        self.assertEqual(args[2](b"payload"), hashlib.sha256(b"payload").digest())
        scope.__exit__.assert_called_once()
        cas.put.side_effect = OSError("unit backend failure")
        with tempfile.TemporaryDirectory() as temporary:
            with mock.patch.object(m, "cas_implementation", return_value=(library, {})):
                with self.assertRaisesRegex(ValueError, "CAS object operation failed") as error:
                    m.store_object(pathlib.Path(temporary), b"payload")
        self.assertIsInstance(error.exception.__cause__, OSError)

    def test_cas_dependency_cannot_silently_resolve_to_an_ambient_installation(self):
        foreign = types.SimpleNamespace(name=m.CAS_PACKAGE_NAME, loader=types.SimpleNamespace(exec_module=lambda _: None),
                                        origin="/somewhere/else/__init__.py", submodule_search_locations=["/somewhere/else"])
        with mock.patch.object(m.importlib.machinery.PathFinder, "find_spec", return_value=foreign):
            with self.assertRaisesRegex(ValueError, "selected CAS source"):
                m.cas_implementation()

    def binding_process(self, body):
        prefix = (
            "import importlib.util, importlib.machinery, sys, tempfile, types\n"
            "from pathlib import Path\n"
            f"adapter = Path({str(SCRIPT)!r})\n"
            "sys.path.insert(0, str(adapter.parent))\n"
            "spec = importlib.util.spec_from_file_location('binding_adapter', adapter)\n"
            "m = importlib.util.module_from_spec(spec)\n"
            "spec.loader.exec_module(m)\n"
        )
        result = subprocess.run([sys.executable, "-c", prefix + body], capture_output=True, text=True, check=False)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_fresh_import_prefers_selected_source_before_any_foreign_package_code_runs(self):
        self.binding_process("""
with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    marker = root / 'ambient-ran'
    foreign = root / m.CAS_PACKAGE_NAME
    foreign.mkdir()
    (foreign / '__init__.py').write_text(f'from pathlib import Path; Path({str(marker)!r}).write_text("foreign ran")')
    selected = str(m.CAS_SOURCE_ROOT)
    sys.path[:] = [str(root)] + [entry for entry in sys.path if entry != selected] + [selected]
    package, _ = m.cas_implementation()
    assert not marker.exists(), 'unselected package code executed'
    assert Path(package.__file__) == m.CAS_SOURCE_ROOT / m.CAS_PACKAGE_NAME / '__init__.py'
    assert sys.path[0] == selected
""")

    def test_cached_foreign_namespace_refuses_before_loading_any_component_code(self):
        self.binding_process("""
with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    marker = root / 'cached-ran'
    source = root / 'foreign.py'
    source.write_text(f'from pathlib import Path; Path({str(marker)!r}).write_text("foreign ran")')
    name = m.CAS_PACKAGE_NAME + '.cached_foreign'
    spec = importlib.util.spec_from_file_location(name, source)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    try:
        m.cas_implementation()
    except ValueError:
        pass
    else:
        raise AssertionError('cached foreign namespace accepted')
    assert m.CAS_PACKAGE_NAME not in sys.modules, 'component code loaded before cached-origin refusal'
    assert not marker.exists()
    del sys.modules[name]
    lazy = importlib.util.LazyLoader(spec.loader)
    spec.loader = lazy
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    lazy.exec_module(module)
    try:
        m.cas_implementation()
    except ValueError:
        pass
    else:
        raise AssertionError('cached lazy foreign namespace accepted')
    assert not marker.exists(), 'introspecting cached lazy module executed foreign code'
    assert m.CAS_PACKAGE_NAME not in sys.modules
""")

    @unittest.skipUnless(sys.platform == "linux", "source-alias fixture uses a POSIX symlink")
    def test_selected_source_alias_refuses_before_package_code_executes(self):
        self.binding_process("""
with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    marker = root / 'aliased-source-ran'
    source = root / 'source'
    package = source / m.CAS_PACKAGE_NAME
    package.mkdir(parents=True)
    (package / '__init__.py').write_text(f'from pathlib import Path; Path({str(marker)!r}).write_text("alias ran")')
    alias = root / 'alias'
    alias.symlink_to(source, target_is_directory=True)
    m.CAS_SOURCE_ROOT = alias
    try:
        m.cas_implementation()
    except ValueError:
        pass
    else:
        raise AssertionError('selected source alias accepted')
    assert not marker.exists(), 'aliased source package executed before refusal'
""")

    def test_output_consumer_binds_cas_and_owned_helper_before_ambient_code_runs(self):
        self.binding_process("""
with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    marker = root / 'ambient-ran'
    foreign = root / m.CAS_PACKAGE_NAME
    foreign.mkdir()
    code = f'from pathlib import Path; Path({str(marker)!r}).write_text("foreign ran")'
    (foreign / '__init__.py').write_text(code)
    (root / 'output_results.py').write_text(code)
    selected = str(m.CAS_SOURCE_ROOT)
    sys.path[:] = [str(root)] + [entry for entry in sys.path if entry != selected] + [selected]
    consumer = m.output_implementation()
    assert not marker.exists(), 'foreign CAS or consumer module executed'
    assert Path(consumer.__file__) == adapter.parent / 'output_results.py'
    source = root / 'cached.py'
    source.write_text(code)
    spec = importlib.util.spec_from_file_location('output_results', source)
    sys.modules['output_results'] = importlib.util.module_from_spec(spec)
    try:
        m.output_implementation()
    except ValueError:
        pass
    else:
        raise AssertionError('foreign cached consumer accepted')
    assert not marker.exists()
""")

    @unittest.skipUnless(sys.platform == "linux", "pilot CAS host binding is Linux-only")
    def test_ci_source_glob_addresses_new_helpers_without_a_registry_edit(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            directory, cas = root / "ci", root / "cas"
            directory.mkdir()
            (directory / "adapter.py").write_bytes(b"# selected adapter\n")

            def address():
                sources = {name: path.read_bytes() for name, path in m.ci_source_paths(directory).items()}
                return m.store_ci_sources(cas, sources)

            first = address()
            (directory / "nested").mkdir()
            (directory / "nested/helper.py").write_bytes(b"# added automatically\n")
            second = address()
            self.assertNotEqual(first, second)
            index = json.loads((cas / "sha256" / second).read_bytes())
            self.assertEqual(index["source_patterns"], ["**/*.py"])
            self.assertIn("nested/helper.py", index["objects"])
            (directory / "linked").symlink_to(root, target_is_directory=True)
            with self.assertRaisesRegex(ValueError, "subtree"):
                m.ci_source_paths(directory)

    @unittest.skipUnless(sys.platform == "linux", "pilot CAS host binding is Linux-only")
    def test_new_component_helper_is_addressed_and_invalidates_actions_without_a_registry_edit(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            package, cas_root = root / "component", root / "cas"
            package.mkdir()
            (package / "core.py").write_bytes(b"# existing component source\n")
            (package / "_legacy.py").write_bytes(b"# conservatively keyed legacy source\n")
            capabilities = root / "required_capabilities.json"
            capabilities.write_bytes(b'{"capabilities": []}\n')

            def snapshot():
                paths = m.component_source_paths(package, capabilities)
                sources = {name: path.read_bytes() for name, path in paths.items()}
                address = m.store_component_sources(cas_root, sources)
                return address, json.loads((cas_root / "sha256" / address).read_bytes())

            first, before = snapshot()
            helper = package / "nested/helper.py"
            helper.parent.mkdir()
            helper.write_bytes(b"# a newly imported helper\n")
            second, after = snapshot()
            self.assertNotEqual(first, second)
            key = f"src/{m.CAS_PACKAGE_NAME}/nested/helper.py"
            self.assertNotIn(key, before["objects"])
            self.assertEqual((cas_root / "sha256" / after["objects"][key]).read_bytes(), helper.read_bytes())
            self.assertIn(f"src/{m.CAS_PACKAGE_NAME}/_legacy.py", after["objects"])
            self.assertIn("required_capabilities.json", after["objects"])
            node = self.graph()["build"]
            recipe = {"inputs": ["*.svg"], "outputs": ["diagram.png"], "tools": ["renderer"],
                      "build": [["renderer", "render"]], "test": [["renderer", "check"]]}
            one = m.core.action_graph(recipe, node["inputs"], node["tools"], "linux/amd64", {"cas": first})
            two = m.core.action_graph(recipe, node["inputs"], node["tools"], "linux/amd64", {"cas": second})
            self.assertNotEqual(m.identity(one["build"]), m.identity(two["build"]))
            self.assertNotEqual(m.identity(one["test"]), m.identity(two["test"]))

    @unittest.skipUnless(sys.platform == "linux", "pilot CAS host binding is Linux-only")
    def test_component_glob_refuses_linked_subtrees_and_ignores_non_source_cache(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            package = root / "component"
            package.mkdir()
            (package / "core.py").write_bytes(b"# source\n")
            (package / "README.md").write_text("not a Python source input")
            cache = package / "__pycache__"
            cache.mkdir()
            (cache / "core.cpython-312.pyc").write_bytes(b"not source")
            capabilities = root / "required_capabilities.json"
            capabilities.write_bytes(b"{}")
            paths = m.component_source_paths(package, capabilities)
            self.assertEqual(set(paths), {f"src/{m.CAS_PACKAGE_NAME}/core.py", "required_capabilities.json"})
            (package / "linked").symlink_to(root, target_is_directory=True)
            with self.assertRaisesRegex(ValueError, "subtree"):
                m.component_source_paths(package, capabilities)
            alias = root / "alias"
            alias.symlink_to(package, target_is_directory=True)
            with self.assertRaisesRegex(ValueError, "real directory"):
                m.component_source_paths(alias, capabilities)

    def test_component_inventory_does_not_turn_a_walk_error_into_an_incomplete_pass(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            def failed_walk(package, *, followlinks, onerror):
                onerror(OSError("unit directory read failure"))
                return iter(())
            with mock.patch.object(m.os, "walk", side_effect=failed_walk):
                with self.assertRaisesRegex(OSError, "directory read failure"):
                    m.component_source_paths(root, root / "required_capabilities.json")


if __name__ == "__main__":
    unittest.main()
