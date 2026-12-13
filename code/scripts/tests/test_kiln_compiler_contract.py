"""Exact compiler input equality, without a compiler or native resource."""

import dataclasses
import importlib
import pathlib
import subprocess
import sys
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[3]
CI = ROOT / "code/programs/go/kiln/ci"
sys.path.insert(0, str(CI))
m = importlib.import_module("compiler_contract")


def inputs():
    return dict(compiler=b"actual compiler bytes", argv=["-p", "main", "-buildid="],
                package="main", target=("linux", "amd64", "v1"),
                environment={"GOOS": "linux", "GOEXPERIMENT": ""},
                sources={"main.go": b"package main\n"},
                importcfg=b"packagefile provider=provider.compiler.a\n",
                archives={"runtime": b"entire runtime archive", "internal/abi": b"ABI archive"})


def context(**changes):
    return m.CompileContext(**(inputs() | changes))


class CompilerContractTests(unittest.TestCase):
    def test_equal_full_values_are_reusable_and_containers_are_frozen(self):
        data = inputs()
        first = m.CompileContext(**data)
        second = context(archives=list(reversed(list(data["archives"].items()))),
                         sources=list(data["sources"].items()),
                         environment=list(reversed(list(data["environment"].items()))))
        self.assertEqual(first, second)
        self.assertTrue(m.can_reuse(first, second, b"compiler artifact", b"compiler artifact"))
        data["sources"]["main.go"] = b"changed after snapshot"
        data["archives"]["runtime"] = b"changed after snapshot"
        data["environment"]["GOOS"] = "different"
        data["argv"].append("-N")
        self.assertEqual(first, second)
        self.assertIs(first.compiler, data["compiler"])
        self.assertIs(first.sources[0][1], second.sources[0][1])
        with self.assertRaises(dataclasses.FrozenInstanceError):
            first.package = "changed"
        self.assertIs(type(first.sources), tuple)
        self.assertIs(type(first.sources[0]), tuple)

    def test_each_compiler_visible_context_change_refuses_reuse(self):
        original = context()
        variants = dict(
            compiler=b"other actual compiler bytes",
            argv=["-buildid=", "-p", "main"],
            package="another-main",
            target=("linux", "amd64", "v2"),
            environment={"GOOS": "linux", "GOEXPERIMENT": "new-experiment"},
            sources={"main.go": b"package main // source edit\n"},
            importcfg=b"packagefile provider=other.compiler.a\n",
            archives={"runtime": b"different complete runtime archive", "internal/abi": b"ABI archive"},
        )
        for field, changed in variants.items():
            with self.subTest(field=field):
                self.assertFalse(m.can_reuse(original, context(**{field: changed}), b"same", b"same"))
        for name in dict(original.archives):
            with self.subTest(archive=name):
                archives = dict(original.archives)
                archives[name] += b"changed"
                self.assertFalse(m.can_reuse(original, context(archives=archives), b"same", b"same"))
        self.assertFalse(m.can_reuse(original, context(argv=["-p", "main", "-buildid=", "-N"]),
                                     b"same", b"same"))

    def test_raw_archive_equality_cannot_be_replaced_by_short_fingerprint(self):
        value = context()
        self.assertFalse(m.can_reuse(value, value, b"body one:12345678", b"body two:12345678"))
        self.assertTrue(m.can_reuse(value, value, b"all bytes", bytes(bytearray(b"all bytes"))))

    def check_invalid(self, field, value):
        with self.assertRaises(m.CompileContextError) as caught:
            context(**{field: value})
        self.assertEqual(caught.exception.field, field)
        self.assertIsInstance(caught.exception.kind, str)
        self.assertNotIn("PAYLOAD", str(caught.exception))
        return caught.exception

    def test_missing_or_mutable_byte_leaves_are_invalid(self):
        for field, values in dict(
            compiler=[b"", "PAYLOAD", bytearray(b"compiler"), memoryview(b"compiler")],
            importcfg=["PAYLOAD", bytearray(b"config")],
            sources=[{"main.go": bytearray(b"PAYLOAD")}, {"main.go": "PAYLOAD"}],
            archives=[{"runtime": memoryview(b"PAYLOAD")}, {"runtime": None}],
        ).items():
            for value in values:
                with self.subTest(field=field, value=type(value)):
                    self.check_invalid(field, value)

    def test_invalid_text_and_opaque_bounded_labels(self):
        for value in ("", 42, "\ud800", "x" * 1025, "é" * 513):
            self.check_invalid("package", value)
        self.assertEqual(context(package="../opaque/name").package, "../opaque/name")
        self.assertEqual(context(package="é" * 512).package, "é" * 512)
        for field in ("sources", "archives"):
            for name in ("", b"bytes", "\ud800", "x" * 1025):
                with self.subTest(field=field, name=name):
                    self.check_invalid(field, [(name, b"content")])

    def test_target_exact_shape_and_string_bounds(self):
        for value in (None, "linux", {"linux", "amd64", "v1"}, frozenset(("linux", "amd64", "v1")),
                      ("linux", "amd64"), ("linux", "amd64", "v1", "extra"),
                      ("linux", "amd64", ""), ("linux", "amd64", 1),
                      ("linux", "amd64", "x" * 65), ("linux", "amd64", "é" * 33)):
            self.check_invalid("target", value)
        self.assertEqual(context(target=["linux", "amd64", "é" * 32]).target[-1], "é" * 32)

    def test_argv_type_count_nul_and_byte_budgets(self):
        for value in ("PAYLOAD", None, {"-p", "main"}, frozenset(("-p", "main")),
                      [""], ["with\0nul"], [42], ["\ud800"],
                      ["x" * 4097], ["é" * 2049], ["x"] * 257, ["x" * 4096] * 17):
            self.check_invalid("argv", value)
        self.assertEqual(len(context(argv=["x" * 4096] * 16).argv), 16)
        self.assertEqual(len(context(argv=["x"] * 256).argv), 256)

    def test_named_pair_validation_and_duplicate_refusal(self):
        for field in ("environment", "sources", "archives"):
            value = "value" if field == "environment" else b"value"
            for entries in (None, "PAYLOAD", [("x", value), ("x", value)],
                            ["bad pair"], [("x",)], [("x", value, value)]):
                with self.subTest(field=field, entries=entries):
                    self.check_invalid(field, entries)

    def test_named_collection_count_bounds_before_retaining_extra_rows(self):
        for field, count in (("sources", 16), ("archives", 256), ("environment", 64)):
            visits = []

            class ManyPairs:
                def __iter__(self):
                    for i in range(1000):
                        visits.append(i)
                        yield (str(i), "v" if field == "environment" else b"v")

            self.check_invalid(field, ManyPairs())
            self.assertEqual(len(visits), count + 1)

    def test_environment_nul_key_value_and_utf8_limits(self):
        for value in ({"": "x"}, {"x\0": "y"}, {"x": "y\0"}, {"x": 3},
                      {"x": "\ud800"}, {"x" * 129: "y"}, {"x": "y" * 4097},
                      {str(i): "x" * 4096 for i in range(16)}):
            self.check_invalid("environment", value)
        self.assertEqual(context(environment={"x" * 128: "", "y": "z" * 4096}).environment[0][1], "")
        self.assertEqual(len(context(environment={str(i): "" for i in range(64)}).environment), 64)

    def test_source_and_importcfg_limits_include_exact_boundaries(self):
        self.check_invalid("sources", {"one": b"x" * (65536 + 1)})
        self.check_invalid("sources", {str(i): b"x" * 65536 for i in range(5)})
        self.assertEqual(len(context(sources={str(i): b"x" * 65536 for i in range(4)}).sources), 4)
        self.check_invalid("importcfg", b"x" * (1048576 + 1))
        self.assertEqual(len(context(importcfg=b"x" * 1048576).importcfg), 1048576)
        self.assertEqual(context(sources={}, archives={}, environment={}, argv=[], importcfg=b"").sources, ())

    def test_large_compiler_archive_and_provider_artifact_limits(self):
        payload = b"x" * (64 << 20)
        value = context(compiler=payload, archives={str(i): payload for i in range(4)})
        self.assertIs(value.compiler, payload)
        self.assertTrue(m.can_reuse(value, value, payload, payload))
        self.check_invalid("archives", {str(i): payload for i in range(5)})
        oversized = payload + b"x"
        self.check_invalid("compiler", oversized)
        self.check_invalid("archives", {"runtime": oversized})
        for artifact in (b"", oversized, bytearray(b"x"), "PAYLOAD"):
            for first, second in ((artifact, b"ok"), (b"ok", artifact)):
                with self.subTest(artifact=type(artifact)):
                    with self.assertRaises(m.CompileContextError):
                        m.can_reuse(value, value, first, second)

    def test_gate_refuses_noncontexts_before_comparison(self):
        value = context()
        for first, second in ((object(), value), (value, object())):
            with self.assertRaises(m.CompileContextError):
                m.can_reuse(first, second, b"archive", b"archive")

    def test_gate_readmits_reflectively_corrupted_contexts(self):
        original = context()
        mutable = context()
        object.__setattr__(mutable, "compiler", bytearray(b"mutable"))
        uninitialized = object.__new__(m.CompileContext)
        unsorted = context()
        object.__setattr__(unsorted, "archives", tuple(reversed(unsorted.archives)))
        for invalid in (mutable, uninitialized, unsorted):
            with self.subTest(invalid=type(invalid)), self.assertRaises(m.CompileContextError):
                m.can_reuse(invalid, original, b"archive", b"archive")

    def test_collection_failures_are_safe_and_chained(self):
        cause = RuntimeError("PAYLOAD provider details")

        class Broken:
            def __iter__(self):
                raise cause

        error = self.check_invalid("sources", Broken())
        self.assertIs(error.__cause__, cause)

        class BrokenMapping(dict):
            def items(self):
                raise cause

        error = self.check_invalid("sources", BrokenMapping())
        self.assertIs(error.__cause__, cause)

    def test_pure_context_and_gate_under_live_host_denials(self):
        program = '''
import builtins, collections.abc, dataclasses, io, os, sys, types
from unittest import mock
# Loading source and pure standard-library dependencies is trusted setup. The
# exact module's execution, constructor and gate all run inside the denial scope.
with open(CI + "/compiler_contract.py", encoding="utf-8") as source:
    module_code = compile(source.read(), "compiler_contract.py", "exec")
m = types.ModuleType("compiler_contract")
sys.modules[m.__name__] = m
attempts = []
def deny(*args, **kwargs):
    attempts.append(True)
    raise AssertionError("host effect denied")
original_import = builtins.__import__
def imports(name, *args, **kwargs):
    if name.split(".")[0] in {"os", "pathlib", "subprocess", "socket", "time"}:
        deny()
    return original_import(name, *args, **kwargs)
with mock.patch.object(builtins, "open", deny), mock.patch.object(builtins, "input", deny), mock.patch.object(io, "open", deny), mock.patch.object(builtins, "__import__", imports):
    with mock.patch.multiple(os, **{name: deny for name in ("open", "read", "write", "stat", "lstat", "listdir", "scandir", "mkdir", "unlink", "getenv", "system")}):
        for control in (lambda: builtins.open("control"), lambda: io.open("control"), lambda: os.open("control", 0)):
            try: control()
            except AssertionError: pass
            else: raise AssertionError("inactive denial guard")
        assert len(attempts) == 3
        attempts.clear()
        exec(module_code, m.__dict__)
        a = m.CompileContext(b"compiler", ["-buildid="], "main", ("linux", "amd64", "v1"), {"EXPLICIT": ""}, {"source": b"bytes"}, b"imports", {"runtime": b"archive"})
        b = m.CompileContext(b"compiler", ["-buildid="], "main", ("linux", "amd64", "v1"), {"EXPLICIT": ""}, {"source": b"bytes"}, b"imports", {"runtime": b"archive"})
        assert m.can_reuse(a, b, b"compiler artifact", b"compiler artifact")
        assert not m.can_reuse(a, b, b"compiler artifact1", b"compiler artifact2")
assert attempts == []
assert not any(name.startswith("coding_adventures_content_addressable_storage") for name in sys.modules)
'''
        result = subprocess.run([sys.executable, "-I", "-S", "-c", "CI = " + repr(str(CI)) + "\n" + program],
                                text=True, capture_output=True, timeout=20)
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()
