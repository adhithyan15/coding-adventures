"""KILN09 fixture ports and selected native effects; fakes are not native proof."""

import copy
import dataclasses
import importlib
import io
import json
import os
from pathlib import Path
import signal
import sys
import tarfile
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "code/programs/go/kiln/ci"))
p = importlib.import_module("go_contract_probe")
n = importlib.import_module("go_contract_probe_native")
c = importlib.import_module("compiler_contract")


def fixture():
    return json.loads((ROOT / "code/programs/go/kiln/testdata/go-compiler-contract.json").read_bytes())


def context(source=b"consumer", package="main"):
    return c.CompileContext(b"compiler bytes", ("compile", "-p", package), package,
                            ("linux", "amd64", "v1"), {"GOOS": "linux"},
                            {"source.go": source}, b"importcfg", {"runtime": b"runtime archive"})


class RecordingRunner:
    def __init__(self, data, mode=None):
        self.fixture, self.mode = data, mode
        self.variants = p.sources(data)
        self.calls = []
        self.case = None

    def compile_provider(self, source, context):
        self.case = next(name for name, data in self.variants.items() if source == data)
        self.calls.append(("provider", self.case))
        identity = "baseline" if self.case == "scalar_body" else self.case
        if self.mode == "scalar compiler changed" and self.case == "scalar_body":
            identity = "unexpected"
        if self.mode == "negative compiler unchanged" and self.case == "inline_body":
            identity = "baseline"
        linker = self.case
        if self.mode == "scalar linker unchanged" and self.case == "scalar_body":
            linker = "baseline"
        return p.SplitArtifacts(f"compiler-{identity}".encode(), f"linker-{linker}".encode())

    def compile_consumer(self, source, provider_compiler, context):
        self.calls.append(("consumer", self.case))
        return p.SplitArtifacts(f"consumer-compiler-{self.case}".encode(), f"consumer-linker-{self.case}".encode())

    def link(self, consumer_linker, provider_linker, runtime_archives, link_settings):
        self.calls.append(("link", self.case))
        if self.case == "inline_body" and consumer_linker == b"consumer-linker-baseline":
            if self.mode == "stale accepted":
                return b"bad executable"
            text = b"unrelated syntax error" if self.mode == "wrong stale failure" else b"fingerprint mismatch: fixture"
            raise p.LinkFailure(p.ExecutionResult(1, b"", text))
        return f"executable-{self.case}".encode()

    def execute(self, executable):
        self.calls.append(("execute", self.case))
        expected = next(row["stderr"].encode() for row in self.fixture["cases"] if row["name"] == self.case)
        if self.mode == "wrong runtime" and self.case == "scalar_body":
            expected = b"baseline result"
        return p.ExecutionResult(0, b"", expected)


def run_fake(data, runner):
    contexts = {name: context(source, "provider") for name, source in p.sources(data).items()}
    return p.run_probe(data, runner, contexts, context(), (("runtime", b"archive"),), ("link settings",))


class ProbePortTests(unittest.TestCase):
    def test_exact_trace_and_reuse_preserve_mandatory_link_and_execution(self):
        data = fixture()
        runner = RecordingRunner(data)
        report = run_fake(data, runner)
        self.assertEqual(report["counts"], {"provider": 6, "consumer": 5, "link": 7, "execute": 6})
        self.assertEqual([row["name"] for row in report["cases"]], list(p.CASE_NAMES))
        self.assertEqual([row["decision"] for row in report["cases"]], ["compile", "reuse", *["compile"] * 4])
        self.assertEqual([row["compiler_equal"] for row in report["cases"]], [True, True, False, False, False, False])
        self.assertEqual([row["linker_equal"] for row in report["cases"]], [True, False, False, False, False, False])
        inline = report["cases"][2]
        self.assertLess(int(inline["stale_link"]["command"]), int(inline["commands"]["consumer"]))
        self.assertEqual(report["cases"][1]["consumer_linker"], report["cases"][0]["consumer_linker"])
        self.assertEqual(len(runner.calls), 24)

    def test_each_failed_obligation_stops_instead_of_weakened_equality(self):
        for mode in ("scalar compiler changed", "scalar linker unchanged", "negative compiler unchanged",
                     "stale accepted", "wrong stale failure", "wrong runtime"):
            with self.subTest(mode=mode):
                data = fixture()
                runner = RecordingRunner(data, mode)
                with self.assertRaises(p.ProbeFailure):
                    run_fake(data, runner)
                self.assertNotIn(("provider", "exported_constant"), runner.calls)

    def test_orchestration_needs_only_its_explicit_byte_runner(self):
        data = fixture()
        runner = RecordingRunner(data)
        with mock.patch("builtins.open", side_effect=AssertionError("ambient file")), \
                mock.patch("os.open", side_effect=AssertionError("ambient descriptor")), \
                mock.patch("subprocess.Popen", side_effect=AssertionError("ambient process")), \
                mock.patch("time.monotonic", side_effect=AssertionError("ambient clock")):
            report = run_fake(data, runner)
        self.assertEqual(report["counts"]["execute"], 6)

    def test_fixture_edits_are_independent_finite_and_exact(self):
        data = fixture()
        variants = p.sources(data)
        self.assertEqual(len({len(source) for source in variants.values()}), 1)
        self.assertIn(b"Scalar(x int) int { return x + 1 }", variants["inline_body"])
        for change in ("extra key", "wrong order", "long edit", "duplicate occurrence", "baseline edit"):
            bad = copy.deepcopy(data)
            if change == "extra key":
                bad["command"] = "anything"
            elif change == "wrong order":
                bad["cases"][1]["name"] = "unknown"
            elif change == "long edit":
                bad["cases"][1]["new"] += "x"
            elif change == "duplicate occurrence":
                bad["provider"] += bad["cases"][1]["old"]
            else:
                bad["cases"][0]["new"] = "not baseline"
            with self.subTest(change=change), self.assertRaises(p.ProbeFailure):
                p.sources(bad)
        for bad in (b"", bytearray(b"a"), b"x" * ((64 << 20) + 1)):
            with self.assertRaises(p.ProbeFailure):
                p.fact(bad)
        for value in ("x" * ((64 << 10) + 1), "\ud800", "é" * (64 << 10)):
            bad = copy.deepcopy(data)
            bad["provider"] = value
            with self.subTest(value_length=len(value)), self.assertRaises(p.ProbeFailure):
                p.sources(bad)

    def test_malformed_runtime_and_stale_witnesses_never_satisfy_obligations(self):
        bad_results = (p.ExecutionResult(False, b"", b"fingerprint mismatch"),
                       p.ExecutionResult(1, bytearray(), b"fingerprint mismatch"),
                       p.ExecutionResult(1, b"", "fingerprint mismatch"),
                       p.ExecutionResult(1, b"", b"x" * ((1 << 20) + 1)),
                       p.ExecutionResult(-signal.SIGTERM, b"", b"fingerprint mismatch"))
        for result in bad_results:
            data = fixture()
            runner = RecordingRunner(data)
            original = runner.link

            def bad_link(consumer, provider, archives, settings):
                if runner.case == "inline_body" and consumer == b"consumer-linker-baseline":
                    raise p.LinkFailure(result)
                return original(consumer, provider, archives, settings)

            runner.link = bad_link
            with self.subTest(result_type=type(result.stderr).__name__), self.assertRaises(p.ProbeFailure):
                run_fake(data, runner)
        data = fixture()
        runner = RecordingRunner(data)
        runner.execute = lambda _: p.ExecutionResult(False, b"", b"41 43 44 5 16\n")
        with self.assertRaises(p.ProbeFailure):
            run_fake(data, runner)


@unittest.skipUnless(sys.platform == "linux", "selected native adapter uses Linux descriptors/process groups")
class NativeProbeTests(unittest.TestCase):
    def test_complete_native_adapter_wiring_retains_byte_evidence_with_fake_processes(self):
        # This is filesystem/command wiring coverage, deliberately separate
        # from the retained real Go proof. The process port is a recording fake.
        data = fixture()
        variants = p.sources(data)
        active = {"case": "baseline"}
        with tempfile.TemporaryDirectory() as tmp:
            parent = Path(tmp)
            archive = parent / "fixture-sdk.tar.gz"
            with tarfile.open(archive, "w:gz") as bundle:
                for name, relative in n.TOOL_PATHS.items():
                    payload = f"fixed {name} tool bytes".encode()
                    entry = tarfile.TarInfo(f"go/{relative}")
                    entry.mode, entry.size = 0o500, len(payload)
                    bundle.addfile(entry, io.BytesIO(payload))
            session = parent / "kiln-go-contract"

            def process(argv, cwd, environment, timeout):
                work = Path(cwd)
                if argv[0].endswith("/bin/go"):
                    runtime = session / "cache/runtime.a"
                    runtime.write_bytes(b"frozen whole runtime archive")
                    out = p.canonical({"Standard": True, "ImportPath": "runtime", "Export": str(runtime)})
                    return n.ProcessAttempt(p.ExecutionResult(0, out, b""))
                if argv[0].endswith("/compile"):
                    role = argv[argv.index("-p") + 1]
                    if role == "kilnfixture/provider":
                        source = Path(argv[-1]).read_bytes()
                        active["case"] = next(name for name, value in variants.items() if value == source)
                        contract = "baseline" if active["case"] == "scalar_body" else active["case"]
                        compiler = f"provider-compiler-{contract}".encode()
                        linker = f"provider-linker-{active['case']}".encode()
                    else:
                        compiler = f"consumer-compiler-{active['case']}".encode()
                        linker = f"consumer-linker-{active['case']}".encode()
                    Path(argv[argv.index("-o") + 1]).write_bytes(compiler)
                    Path(argv[argv.index("-linkobj") + 1]).write_bytes(linker)
                elif argv[0].endswith("/link"):
                    if active["case"] == "inline_body" and (work / "main.link.a").read_bytes() == b"consumer-linker-baseline":
                        return n.ProcessAttempt(p.ExecutionResult(2, b"", b"fingerprint mismatch: recorded fake"))
                    Path(argv[argv.index("-o") + 1]).write_bytes(f"executable-{active['case']}".encode())
                else:
                    expected = next(case["stderr"].encode() for case in data["cases"] if case["name"] == active["case"])
                    return n.ProcessAttempt(p.ExecutionResult(0, b"", expected))
                return n.ProcessAttempt(p.ExecutionResult(0, b"", b""))

            stdout = mock.Mock(buffer=io.BytesIO())
            with mock.patch.object(n, "SDK_SHA256", p.digest(archive.read_bytes())), \
                    mock.patch.object(n, "bounded_process", side_effect=process), \
                    mock.patch.object(n.sys, "stdout", stdout):
                status = n.main(["--sdk-archive", str(archive), "--output", str(session)])
            self.assertEqual(status, 0)
            report = json.loads((session / "report.json").read_bytes())
            self.assertEqual(len(report["commands"]), 25)
            self.assertEqual(len(list((session / "commands").glob("*.stderr"))), 25)
            for row in report["cases"]:
                for role in ("provider", "consumer"):
                    for suffix in ("compiler.a", "link.a"):
                        blob = (session / "cases" / row["name"] / f"{role}.{suffix}").read_bytes()
                        key = f"{role}_{'compiler' if suffix == 'compiler.a' else 'linker'}"
                        self.assertEqual(p.fact(blob), row[key])
            self.assertEqual(json.loads(stdout.buffer.getvalue()), report)

    def test_cli_refuses_wrong_sdk_and_unsupported_profile_without_success_record(self):
        with tempfile.TemporaryDirectory() as tmp:
            parent = Path(tmp)
            archive = parent / "wrong-sdk"
            archive.write_bytes(b"wrong SDK")
            session = parent / "kiln-go-contract"
            with mock.patch.object(n.sys, "stderr", io.StringIO()), \
                    mock.patch.object(n, "bounded_process", side_effect=AssertionError("tool entered")):
                self.assertEqual(n.main(["--sdk-archive", str(archive), "--output", str(session)]), 1)
            self.assertEqual(json.loads((session / "failure.json").read_bytes())["code"], "sdk_digest_mismatch")
            self.assertFalse((session / "report.json").exists())
        with mock.patch.object(n.sys, "platform", "unsupported"):
            with self.assertRaisesRegex(p.ProbeFailure, "unsupported_native_profile"):
                n.require_host()

    def test_process_ownership_covers_selector_spawn_and_later_setup_failures(self):
        with mock.patch.object(n.selectors, "DefaultSelector", side_effect=OSError("selector refused")), \
                mock.patch.object(n.subprocess, "Popen") as spawn:
            with self.assertRaises(OSError):
                n.bounded_process(("fixed",), "/", {}, 1)
            spawn.assert_not_called()
        selector = mock.Mock()
        with mock.patch.object(n.selectors, "DefaultSelector", return_value=selector), \
                mock.patch.object(n.subprocess, "Popen", side_effect=OSError("spawn refused")):
            with self.assertRaises(OSError):
                n.bounded_process(("fixed",), "/", {}, 1)
            selector.close.assert_called_once()
        selector = mock.Mock()
        process = mock.Mock(returncode=None, pid=12345)
        process.stdout.close.side_effect = OSError("first pipe close refused")

        def waited():
            process.returncode = -signal.SIGKILL

        process.wait.side_effect = waited
        with mock.patch.object(n.selectors, "DefaultSelector", return_value=selector), \
                mock.patch.object(n.subprocess, "Popen", return_value=process), \
                mock.patch.object(n.time, "monotonic", side_effect=OSError("setup refused")), \
                mock.patch.object(n.os, "killpg") as kill:
            with self.assertRaises(OSError):
                n.bounded_process(("fixed",), "/", {}, 1)
            kill.assert_called_once_with(12345, signal.SIGKILL)
            process.wait.assert_called_once()
            selector.close.assert_called_once()
            process.stderr.close.assert_called_once()

    def test_live_stream_caps_refuse_before_unbounded_capture(self):
        with tempfile.TemporaryDirectory() as tmp:
            for count in (64, 65):
                attempt = n.bounded_process((sys.executable, "-c", f"import os; os.write(1,b'x'*{count})"),
                                            tmp, {}, 5, stream_limit=64)
                self.assertLessEqual(len(attempt.result.stdout), 64)
                self.assertEqual(attempt.failure, None if count == 64 else "process_stream_limit")
            attempt = n.bounded_process((sys.executable, "-c", "import os; os.write(2,b'y'*65)"),
                                        tmp, {}, 5, stream_limit=64)
            self.assertEqual(attempt.failure, "process_stream_limit")
            self.assertEqual(len(attempt.result.stderr), 64)

    def test_timeout_and_signal_are_actual_owned_process_results(self):
        with tempfile.TemporaryDirectory() as tmp:
            attempt = n.bounded_process((sys.executable, "-c", "import time; time.sleep(30)"), tmp, {}, 0.05)
            self.assertEqual(attempt.failure, "process_timeout")
            self.assertNotEqual(attempt.result.exit_code, 0)
            attempt = n.bounded_process((sys.executable, "-c", "import os,signal; os.kill(os.getpid(),signal.SIGTERM)"),
                                        tmp, {}, 5)
            self.assertEqual(attempt.result.exit_code, -signal.SIGTERM)

    def test_regular_reads_refuse_link_fifo_and_size(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "file").write_bytes(b"bytes")
            self.assertEqual(n.regular_bytes(root / "file", 5), b"bytes")
            with self.assertRaises(p.ProbeFailure):
                n.regular_bytes(root / "file", 4)
            (root / "link").symlink_to(root / "file")
            os.mkfifo(root / "fifo")
            for name in ("link", "fifo"):
                with self.subTest(name=name), self.assertRaises((OSError, p.ProbeFailure)):
                    n.regular_bytes(root / name, 8)
            n.write_exclusive(root / "exclusive", b"keep")
            with self.assertRaises(FileExistsError):
                n.write_exclusive(root / "exclusive", b"replace")
            self.assertEqual((root / "exclusive").read_bytes(), b"keep")

    def test_session_config_paths_reject_ambiguity_and_overlap(self):
        with tempfile.TemporaryDirectory() as tmp:
            parent = Path(tmp)
            for name in ("bad space", "bad\nline", "bad=map", "bad=>map", "bad\\path", "bad:separator"):
                with self.subTest(name=name), self.assertRaises(p.ProbeFailure):
                    n.new_session(parent / name, ROOT)
            with self.assertRaises(p.ProbeFailure):
                n.new_session(ROOT / "inside", ROOT)
            session = n.new_session(parent / "owned", ROOT)
            with self.assertRaises(FileExistsError):
                n.new_session(session, ROOT)
            (parent / "link").symlink_to(session, target_is_directory=True)
            with self.assertRaises(OSError):
                n.directory(parent / "link")
            with self.assertRaises(p.ProbeFailure):
                n.directory(Path("relative"))
            checkout = parent / "checkout"
            checkout.mkdir()
            alias = Path("//" + str(checkout).lstrip("/"))
            # Reject both output and checkout aliases before any host access,
            # not after mkdir or by collapsing them into a permitted spelling.
            with mock.patch.object(n.os, "open", side_effect=AssertionError("host access before anchor refusal")):
                with self.assertRaises(p.ProbeFailure):
                    n.new_session(alias / "must-not-exist", checkout)
                with self.assertRaises(p.ProbeFailure):
                    n.directory(alias)
                with self.assertRaises(p.ProbeFailure):
                    n.new_session(parent / "outside", alias)
            self.assertFalse((checkout / "must-not-exist").exists())
            self.assertFalse((parent / "outside").exists())

    def test_sdk_hash_precedes_tar_parser_and_links_are_not_extracted(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            archive = root / "sdk.tar.gz"
            archive.write_bytes(b"not a signed archive")
            with mock.patch.object(n.tarfile, "open", side_effect=AssertionError("parsed before verification")):
                with self.assertRaisesRegex(p.ProbeFailure, "sdk_digest_mismatch"):
                    n.extract_sdk(archive, root)
            with tarfile.open(archive, "w:gz") as bundle:
                entry = tarfile.TarInfo("go/symlink")
                entry.type = tarfile.SYMTYPE
                entry.linkname = "/outside"
                bundle.addfile(entry)
            data = archive.read_bytes()
            with mock.patch.object(n, "SDK_SHA256", p.digest(data)), self.assertRaises(p.ProbeFailure):
                n.extract_sdk(archive, root)

    def runner(self, parent):
        session = n.new_session(parent / "session", ROOT)
        sdk = session / "sdk/go"
        for relative in n.TOOL_PATHS.values():
            path = sdk / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"fixed selected tool")
        return n.NativeRunner(session, sdk)

    def test_runtime_closure_is_frozen_and_uses_split_import_maps(self):
        with tempfile.TemporaryDirectory() as tmp:
            runner = self.runner(Path(tmp))
            cache_file = runner.session / "cache/runtime.a"
            cache_file.write_bytes(b"whole runtime archive")
            raw = p.canonical({"Standard": True, "ImportPath": "unsafe"}) + p.canonical({
                "Standard": True, "ImportPath": "runtime", "Export": str(cache_file)})
            with mock.patch.object(runner, "_invoke", return_value=(p.ExecutionResult(0, raw, b""), {})):
                runner.prepare_runtime()
            self.assertEqual(runner.archives, (("runtime", b"whole runtime archive"),))
            cache_file.write_bytes(b"changed cache after freeze")
            self.assertEqual(runner.archives[0][1], b"whole runtime archive")
            self.assertIn(b"provider.compiler.a", runner.configs["main"])
            self.assertIn(b"provider.link.a", runner.configs["link"])
            self.assertNotIn(b"provider.link.a", runner.configs["main"])
            first = runner.context("main", b"package main")
            second = runner.context("main", b"package main")
            self.assertEqual(first, second)
            self.assertEqual(first.argv, runner.compile_argv("main"))
            self.assertEqual(dict(first.environment), runner.environment)
            self.assertNotIn("GITHUB_TOKEN", runner.environment)

    def test_runtime_admission_refuses_missing_nonstandard_duplicate_and_external(self):
        with tempfile.TemporaryDirectory() as tmp:
            runner = self.runner(Path(tmp))
            for rows in (
                [{"Standard": True, "ImportPath": "runtime"}],
                [{"Standard": False, "ImportPath": "runtime"}],
                [{"Standard": True, "ImportPath": "unsafe"}] * 2,
                [{"Standard": True, "ImportPath": "runtime", "Export": "/outside/runtime.a"}],
                [{"Standard": True, "ImportPath": "bad\npackage"}],
            ):
                raw = b"".join(p.canonical(row) for row in rows)
                with self.subTest(rows=rows), mock.patch.object(runner, "_invoke", return_value=(p.ExecutionResult(0, raw, b""), {})):
                    with self.assertRaises(p.ProbeFailure):
                        runner.prepare_runtime()

    def test_owned_reset_never_overwrites_foreign_or_replaced_leaf(self):
        with tempfile.TemporaryDirectory() as tmp:
            runner = self.runner(Path(tmp))
            runner._write("provider.go", b"first")
            runner._write("provider.go", b"second")
            path = runner.work / "provider.go"
            path.rename(runner.work / "saved")
            path.write_bytes(b"foreign")
            with self.assertRaises(p.ProbeFailure):
                runner._write("provider.go", b"must not overwrite")
            self.assertEqual(path.read_bytes(), b"foreign")
            with self.assertRaises(p.ProbeFailure):
                runner._write("../outside", b"bad")

    def test_command_records_retain_actual_bounded_raw_evidence(self):
        with tempfile.TemporaryDirectory() as tmp:
            runner = self.runner(Path(tmp))
            result = p.ExecutionResult(1, b"actual out", b"fingerprint mismatch: actual")
            with mock.patch.object(n, "bounded_process", return_value=n.ProcessAttempt(result)):
                got, outputs = runner._invoke("link", runner.link_argv(), 120)
            self.assertEqual(got, result)
            self.assertEqual(outputs, {})
            root = runner.session / "commands"
            record = json.loads((root / "000000.json").read_bytes())
            self.assertEqual(record["exit_code"], 1)
            self.assertEqual(record["stderr_sha256"], p.digest((root / "000000.stderr").read_bytes()))
            self.assertEqual(record["stdout_size"], len(result.stdout))
            self.assertEqual(record["environment"], runner.environment)
            with mock.patch.object(n, "bounded_process", return_value=n.ProcessAttempt(result, "process_stream_limit")):
                with self.assertRaises(p.ProbeFailure):
                    runner._invoke("link", runner.link_argv(), 120)
            self.assertTrue((root / "000001.json").exists())

    def test_context_mismatch_is_refused_before_any_tool_or_write(self):
        with tempfile.TemporaryDirectory() as tmp:
            runner = self.runner(Path(tmp))
            runner.configs = {"provider": b"", "main": b"", "link": b""}
            valid = runner.context("provider", b"package provider")
            changed = dataclasses.replace(valid, argv=valid.argv + ("-l",))
            with mock.patch.object(runner, "_write", side_effect=AssertionError("write before binding check")):
                with self.assertRaises(p.ProbeFailure):
                    runner.compile_provider(b"package provider", changed)


if __name__ == "__main__":
    unittest.main()
