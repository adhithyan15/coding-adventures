"""Harmless Git-object and pipe fixtures; no candidate code is executed."""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_source as source


def objects_for(files=None, modes=None):
    files = files if files is not None else {name: name.encode() for name in source.SELECTED}
    modes = modes or {}
    objects, root = {}, {}

    def put(kind, payload):
        oid = source._identity(kind, payload)
        objects[oid] = (kind, payload)
        return oid

    for name, payload in files.items():
        parts = (source.PACKAGE_PATH + "/" + name).split("/")
        node = root
        for part in parts[:-1]:
            node = node.setdefault(part, {})
        node[parts[-1]] = (modes.get(name, b"100644"), put("blob", payload))

    def tree(node):
        payload = b""
        for name, value in sorted(node.items(), key=lambda item: item[0] + ("/" if type(item[1]) is dict else "")):
            mode, oid = (b"40000", tree(value)) if type(value) is dict else value
            payload += mode + b" " + name.encode() + b"\0" + bytes.fromhex(oid)
        return put("tree", payload)

    revision = put("commit", b"tree " + tree(root).encode() + b"\n\nfixture\n")
    return revision, objects


class SourceTests(unittest.TestCase):
    def test_core_alloc_source_requires_the_exact_generated_module_object(self):
        files = {name: name.encode() for name in source.CORE_ALLOC_SELECTED}
        revision, objects = objects_for(files)
        self.assertEqual(source.admit_core_alloc_source(revision, lambda oid, limit: objects[oid]), files)
        self.assertEqual(set(source.admit_codec_source(revision, lambda oid, limit: objects[oid])), set(source.SELECTED))
        for mode in (b"120000", b"160000", b"100755", b"40000"):
            revision, objects = objects_for(files, {"src/capabilities.rs": mode})
            with self.subTest(mode=mode), self.assertRaises(source.SourceError):
                source.admit_core_alloc_source(revision, lambda oid, limit, objects=objects: objects[oid])
        revision, objects = objects_for()
        with self.assertRaises(source.SourceError):
            source.admit_core_alloc_source(revision, lambda oid, limit: objects[oid])

    def test_exact_selected_bytes_and_cached_tree_reads(self):
        revision, objects = objects_for()
        seen = []

        def read(oid, limit):
            self.assertLessEqual(len(objects[oid][1]), limit)
            seen.append(oid)
            return objects[oid]

        result = source.admit_codec_source(revision, read)
        self.assertEqual(result, {name: name.encode() for name in source.SELECTED})
        self.assertEqual(len(seen), len(set(seen)))

    def test_mismatched_identity_type_size_or_response(self):
        revision, objects = objects_for()
        for item in [[], ("blob", b"x"), ("other", b"x"), ("commit", bytearray(b"x"))]:
            with self.subTest(item=item), self.assertRaises(source.SourceError):
                source.admit_codec_source(revision, lambda oid, limit, item=item: item)
        with patch.object(source, "MAX_COMMIT", 1), self.assertRaises(source.SourceError):
            source.admit_codec_source(revision, lambda oid, limit: objects[oid])
        blob = b"blob response instead of commit"
        with self.assertRaises(source.SourceError):
            source.admit_codec_source(source._identity("blob", blob), lambda oid, limit: ("blob", blob))
        with self.assertRaises(source.SourceError):
            source.admit_codec_source("bad revision", lambda oid, limit: objects[oid])

    def test_missing_files_and_selected_links_or_executables(self):
        for mode in [b"120000", b"160000", b"100755", b"40000"]:
            revision, objects = objects_for(modes={"Cargo.toml": mode})
            with self.subTest(mode=mode), self.assertRaises(source.SourceError):
                source.admit_codec_source(revision, lambda oid, limit, objects=objects: objects[oid])
        files = {name: b"fixture" for name in source.SELECTED if name != "ASSURANCE.md"}
        revision, objects = objects_for(files)
        with self.assertRaisesRegex(source.SourceError, "missing"):
            source.admit_codec_source(revision, lambda oid, limit: objects[oid])

    def test_commit_headers_are_closed_for_tree_identity(self):
        for payload in [b"", b"tree abc\n\n", b"tree " + b"a" * 40 + b"\n",
                        b"tree " + b"a" * 40 + b"\ntree " + b"b" * 40 + b"\n\n",
                        b"tree " + b"a" * 40 + b"\nextra\0value\n\n"]:
            with self.subTest(payload=payload), self.assertRaises(source.SourceError):
                source.admit_codec_source(
                    source._identity("commit", payload), lambda oid, limit, payload=payload: ("commit", payload),
                )

    def test_tree_framing_names_modes_and_count(self):
        oid = bytes(20)
        good = b"100644 name\0" + oid
        for payload in [b"missing", b"100644 name", good[:-1], b"1 name\0" + oid,
                        b"100644 \0" + oid, b"100644 ../name\0" + oid,
                        b"100644 .\0" + oid, good + good]:
            with self.subTest(payload=payload), self.assertRaises(source.SourceError):
                source._tree(payload)
        with patch.object(source, "MAX_ENTRIES", 0), self.assertRaises(source.SourceError):
            source._tree(good)
        self.assertEqual(source._tree(b""), {})
        directory = b"40000 evidence\0" + oid
        sibling = b"100644 evidence.bindings\0" + oid
        self.assertEqual(len(source._tree(sibling + directory)), 2)
        with self.assertRaisesRegex(source.SourceError, "order"):
            source._tree(directory + sibling)

    def test_distinct_object_and_total_budgets(self):
        revision, objects = objects_for()
        for constant, value in [("MAX_OBJECTS", 1), ("MAX_TOTAL", 1), ("MAX_TREE", 1), ("MAX_BLOB", 1)]:
            with self.subTest(constant=constant), patch.object(source, constant, value), self.assertRaises(source.SourceError):
                source.admit_codec_source(revision, lambda oid, limit: objects[oid])

    def test_real_git_objects_ignore_checkout_drift_and_inherited_configuration(self):
        with tempfile.TemporaryDirectory() as directory:
            repo = Path(directory)
            subprocess.run(["/usr/bin/git", "init", "-q", str(repo)], check=True)
            for name in source.SELECTED:
                path = repo / source.PACKAGE_PATH / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(name.encode())
                path.chmod(0o644)
            # A data marker at a candidate configuration path must never be
            # interpreted by this reader or override the admitted object bytes.
            (repo / ".cargo").mkdir()
            (repo / ".cargo/config.toml").write_text("inert invalid configuration")
            subprocess.run(["/usr/bin/git", "-C", str(repo), "add", "."], check=True)
            subprocess.run(["/usr/bin/git", "-C", str(repo), "-c", "user.name=Fixture",
                            "-c", "user.email=fixture@example.invalid", "commit", "-qm", "fixture"], check=True)
            revision = subprocess.check_output(["/usr/bin/git", "-C", str(repo), "rev-parse", "HEAD"], text=True).strip()
            (repo / source.PACKAGE_PATH / "src/lib.rs").write_text("checkout drift")
            with patch.dict(os.environ, {"GIT_CONFIG_COUNT": "bogus", "GIT_DIR": "/not-the-repo"}), source.GitObjects(str(repo / ".git")) as reader:
                result = source.admit_codec_source(revision, reader)
                process = reader.process
            self.assertEqual(result["src/lib.rs"], b"src/lib.rs")
            self.assertEqual(process.returncode, 0)
            self.assertTrue(process.stdout.closed)
            self.assertTrue(process.stdin.closed)


class TransportTests(unittest.TestCase):
    def transport(self, response, *, delay=False):
        reader = source.GitObjects("/trusted/object-database")
        # This trusted synthetic responder tests the pipe protocol only. It is
        # deliberately independent of any candidate configuration or program.
        script = "import sys,time;sys.stdin.buffer.readline();"
        script += "time.sleep(1);" if delay else ""
        script += f"sys.stdout.buffer.write({response!r});sys.stdout.buffer.flush()"
        reader.command = [sys.executable, "-I", "-c", script]
        return reader

    def test_command_and_environment_close_external_resolution(self):
        reader = source.GitObjects("/trusted/object-database")
        self.assertIn("--no-lazy-fetch", reader.command)
        self.assertIn("--no-replace-objects", reader.command)
        self.assertIn("protocol.allow=never", reader.command)
        self.assertNotIn("PATH", reader.environment)
        self.assertNotIn("HOME", reader.environment)
        self.assertEqual(reader.environment["GIT_CONFIG_GLOBAL"], "/dev/null")
        for directory, git in [("relative", "/usr/bin/git"), ("/trusted", "git"), (None, "/usr/bin/git")]:
            with self.assertRaises(source.SourceError):
                source.GitObjects(directory, git=git)
        with self.assertRaises(source.SourceError):
            reader("a" * 40, 1)

    def test_payload_and_framing(self):
        oid = "a" * 40
        with self.transport(oid.encode() + b" blob 3\nabc\n") as reader:
            self.assertEqual(reader(oid, 3), ("blob", b"abc"))
        for response in [b"x" * 128, b"missing\n", b"b" * 40 + b" blob 0\n\n",
                         oid.encode() + b" blob 00\n\n", oid.encode() + b" blob 4\n",
                         oid.encode() + b" blob 3\nab", oid.encode() + b" blob 0\nx"]:
            with self.subTest(response=response), self.assertRaises(source.SourceError), self.transport(response) as reader:
                process = reader.process
                reader(oid, 3)
            self.assertIsNotNone(process.returncode)
            self.assertTrue(process.stdout.closed)

    def test_deadline_and_startup_failures_cleanup(self):
        with patch.object(source, "SESSION_SECONDS", 0.01), self.assertRaisesRegex(source.SourceError, "deadline"), self.transport(b"", delay=True) as reader:
            process = reader.process
            reader("a" * 40, 1)
        self.assertIsNotNone(process.returncode)
        self.assertTrue(process.stdout.closed)
        with self.assertRaises(source.SourceError), source.GitObjects("/trusted", git="/nonexistent-ver35-git"):
            self.fail("missing executable must not start")
        with patch.object(source.os, "name", "unsupported"), self.assertRaises(source.SourceError), source.GitObjects("/trusted"):
            self.fail("unsupported host must fail")

    def test_invalid_limits_and_read_deadline(self):
        with self.transport(b"") as reader:
            for limit in [-1, True, source.MAX_BLOB + 1]:
                with self.assertRaises(source.SourceError):
                    reader("a" * 40, limit)
            reader.deadline = 0
            with self.assertRaises(source.SourceError):
                reader("a" * 40, 1)

    def test_nonblocking_read_and_write_races_retry(self):
        oid = "a" * 40
        real_read, real_write = os.read, os.write
        for operation in ["read", "write"]:
            count = 0

            def transient(descriptor, data, operation=operation):
                nonlocal count
                count += 1
                if count == 1:
                    raise BlockingIOError
                return real_read(descriptor, data) if operation == "read" else real_write(descriptor, data)

            with self.transport(oid.encode() + b" blob 1\nx\n") as reader, patch.object(source.os, operation, transient):
                self.assertEqual(reader(oid, 1), ("blob", b"x"))
            self.assertGreater(count, 1)

    def test_transport_errors_and_nonzero_shutdown_are_refused(self):
        with self.assertRaises(source.SourceError), self.transport(b"") as reader, patch.object(source.os, "write", side_effect=BrokenPipeError):
            reader("a" * 40, 1)
        reader = self.transport(b"")
        reader.command = [sys.executable, "-I", "-c", "raise SystemExit(5)"]
        with self.assertRaisesRegex(source.SourceError, "unsuccessfully"), reader:
            process = reader.process
        self.assertEqual(process.returncode, 5)
        self.assertTrue(process.stdout.closed)

    def test_eof_shutdown_timeout_kills_and_reaps_child(self):
        reader = self.transport(b"")
        reader.command = [sys.executable, "-I", "-c", "import time;time.sleep(10)"]
        with self.assertRaisesRegex(source.SourceError, "terminate"), reader:
            process = reader.process
        self.assertIsNotNone(process.returncode)
        self.assertTrue(process.stdout.closed)


if __name__ == "__main__":
    unittest.main()
