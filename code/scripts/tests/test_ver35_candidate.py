"""Falsification tests for byte identities, never publication eligibility."""

from __future__ import annotations

import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))

import ver35_candidate as candidate


class CandidateTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.options = {
            "package": "rust/wasm-leb128",
            "version": "0.2.0",
            "registry": "https://crates.io",
            "source_revision": "a" * 40,
            "artifact": self.file("artifact", b"final artifact"),
            "declaration": self.file("declaration", b'{"capabilities":[]}'),
            "evidence": [
                ("runtime", self.file("runtime", b"runtime evidence")),
                ("warrant", self.file("warrant", b"behavior evidence")),
            ],
            "policy": [("capability", self.file("policy", b"reviewed policy"))],
        }
        self.record = self.root / "candidate.json"

    def file(self, name, content):
        path = self.root / name
        path.write_bytes(content)
        return path

    def capture(self, **changes):
        return candidate.capture_candidate(**(self.options | changes))

    def save(self):
        self.record.write_bytes(self.capture())

    def test_identity_match_and_canonical_format_without_authorization(self):
        raw = self.capture()
        doc = json.loads(raw)
        self.assertEqual(
            raw,
            json.dumps(
                doc, sort_keys=True, separators=(",", ":"), ensure_ascii=True
            ).encode("ascii")
            + b"\n",
        )
        self.assertEqual(
            set(doc),
            {
                "schema",
                "package",
                "version",
                "registry",
                "source_revision",
                "artifact",
                "declaration",
                "evidence",
                "policy",
            },
        )
        self.assertEqual(doc["artifact"]["length"], len(b"final artifact"))
        self.assertNotIn(str(self.root), raw.decode())
        self.save()
        candidate.verify_candidate(self.record, **self.options)

    def test_argument_order_and_local_paths_do_not_change_identity(self):
        other = self.file("another-artifact", self.options["artifact"].read_bytes())
        self.assertEqual(
            self.capture(),
            self.capture(
                artifact=other, evidence=list(reversed(self.options["evidence"]))
            ),
        )

    def test_changes_to_every_input_class_are_detected(self):
        paths = [
            self.options["artifact"],
            self.options["declaration"],
            self.options["evidence"][0][1],
            self.options["policy"][0][1],
        ]
        for path in paths:
            with self.subTest(role=path.name):
                original = path.read_bytes()
                self.save()
                path.write_bytes(original + b"tamper")
                with self.assertRaises(candidate.CandidateError):
                    candidate.verify_candidate(self.record, **self.options)
                path.write_bytes(original)

    def test_metadata_identity_changes_are_detected(self):
        self.save()
        for change in [{"version": "0.2.1"}, {"source_revision": "b" * 40}]:
            with (
                self.subTest(change=change),
                self.assertRaises(candidate.CandidateError),
            ):
                candidate.verify_candidate(self.record, **(self.options | change))

    def test_noncanonical_or_extended_records_are_refused(self):
        raw = self.capture()
        doc = json.loads(raw)
        variants = [
            raw.rstrip(),
            b"\xef\xbb\xbf" + raw,
            raw + b"{}",
            json.dumps(doc, indent=2).encode(),
            b'{"schema":"bogus",' + raw[1:],
            raw.replace(b'"length":14', b'"length":14.0'),
        ]
        for key in ["eligible", "approved", "pass", "arbitrary"]:
            variants.append(
                json.dumps(
                    doc | {key: True}, sort_keys=True, separators=(",", ":")
                ).encode()
                + b"\n"
            )
        for variant in variants:
            with self.subTest(variant=variant[:40]):
                self.record.write_bytes(variant)
                with self.assertRaises(candidate.CandidateError):
                    candidate.verify_candidate(self.record, **self.options)

    def test_unsupported_and_malformed_metadata_is_refused(self):
        for key, values in {
            "package": ["rust/other", "../wasm-leb128"],
            "registry": [
                "http://crates.io",
                "https://crates.io/",
                "https://evil.invalid",
            ],
            "source_revision": ["a" * 39, "A" * 40, "a" * 40 + "\n"],
            "version": ["01.2.0", "1.2", "1.2.3-01", "1.2.3+", "1.2.3\n", "x" * 129],
        }.items():
            for value in values:
                with (
                    self.subTest(key=key, value=value),
                    self.assertRaises(candidate.CandidateError),
                ):
                    self.capture(**{key: value})
        for version in ["0.0.0", "1.2.3-rc.1+build.001", "1.2.3+001"]:
            self.capture(version=version)

    def test_duplicate_unsafe_missing_or_excessive_names_are_refused(self):
        path = self.options["artifact"]
        bad = [
            [("same", path), ("same", path)],
            [],
            [("../escape", path)],
            [("Ready", path)],
            [("x\n", path)],
            [("a" * 65, path)],
            [(f"e{i}", path) for i in range(33)],
        ]
        for pairs in bad:
            with self.subTest(pairs=pairs), self.assertRaises(candidate.CandidateError):
                self.capture(evidence=pairs)
        with self.assertRaises(candidate.CandidateError):
            self.capture(policy=[(f"p{i}", path) for i in range(17)])

    def test_missing_directory_fifo_and_symlink_inputs_are_refused(self):
        link = self.root / "link"
        link.symlink_to(self.options["artifact"])
        directory_link = self.root / "parent-link"
        directory_link.symlink_to(self.root, target_is_directory=True)
        fifo = self.root / "fifo"
        os.mkfifo(fifo)
        for path in [
            self.root / "missing",
            self.root,
            Path("/"),
            fifo,
            link,
            directory_link / "artifact",
            self.root / ".." / self.root.name / "artifact",
        ]:
            with self.subTest(path=path), self.assertRaises(candidate.CandidateError):
                self.capture(artifact=path)
        self.save()
        record_link = self.root / "record-link"
        record_link.symlink_to(self.record)
        with self.assertRaises(candidate.CandidateError):
            candidate.verify_candidate(record_link, **self.options)

    def test_hard_link_is_refused_without_modifying_source(self):
        path = self.root / "hard-link"
        original = self.options["artifact"].read_bytes()
        os.link(self.options["artifact"], path)
        with self.assertRaises(candidate.CandidateError):
            self.capture(artifact=path)
        self.assertEqual(self.options["artifact"].read_bytes(), original)

    def test_individual_aggregate_and_record_size_caps(self):
        for constant, kwargs in [
            ("MAX_ARTIFACT_BYTES", {}),
            ("MAX_DECLARATION_BYTES", {}),
            ("MAX_METADATA_BYTES", {}),
            ("MAX_TOTAL_BYTES", {}),
        ]:
            with (
                self.subTest(constant=constant),
                patch.object(candidate, constant, 1),
                self.assertRaises(candidate.CandidateError),
            ):
                self.capture(**kwargs)
        self.save()
        with (
            patch.object(candidate, "MAX_RECORD_BYTES", 1),
            self.assertRaises(candidate.CandidateError),
        ):
            candidate.verify_candidate(self.record, **self.options)

    def test_changed_descriptor_metadata_is_refused(self):
        real = os.fstat
        calls = 0

        def changed(fd):
            nonlocal calls
            calls += 1
            if calls == 2:
                self.options["artifact"].write_bytes(b"changed during read")
            return real(fd)

        with (
            patch.object(candidate.os, "fstat", side_effect=changed),
            self.assertRaises(candidate.CandidateError),
        ):
            self.capture()

    def test_unsupported_safe_open_facilities_fail_explicitly(self):
        with (
            patch.object(candidate.os, "supports_dir_fd", set()),
            self.assertRaises(candidate.CandidateError),
        ):
            self.capture()

    def test_empty_bytes_and_exact_size_boundary_have_stable_identities(self):
        import hashlib

        empty = self.file("empty", b"")
        doc = json.loads(self.capture(artifact=empty))
        self.assertEqual(
            doc["artifact"], {"length": 0, "sha256": hashlib.sha256(b"").hexdigest()}
        )
        size = self.options["artifact"].stat().st_size
        with patch.object(candidate, "MAX_ARTIFACT_BYTES", size):
            self.capture()
        with (
            patch.object(candidate, "MAX_ARTIFACT_BYTES", size - 1),
            self.assertRaises(candidate.CandidateError),
        ):
            self.capture()

    def test_growth_beyond_initial_file_size_is_bounded(self):
        with (
            patch.object(candidate.os, "read", return_value=b"x" * 21),
            patch.object(candidate, "MAX_ARTIFACT_BYTES", 20),
            self.assertRaises(candidate.CandidateError),
        ):
            self.capture()

    def test_input_read_errors_are_refused_without_contents(self):
        with (
            patch.object(
                candidate.os, "read", side_effect=OSError("private input detail")
            ),
            self.assertRaises(candidate.CandidateError) as error,
        ):
            self.capture()
        self.assertNotIn("private input detail", str(error.exception))

    def cli_args(self):
        args = []
        for name in [
            "package",
            "version",
            "registry",
            "source_revision",
            "artifact",
            "declaration",
        ]:
            args.extend(["--" + name.replace("_", "-"), str(self.options[name])])
        for kind in ["evidence", "policy"]:
            for name, path in self.options[kind]:
                args.extend(["--" + kind, f"{name}={path}"])
        return args

    def test_cli_captures_and_checks_without_qualification_message(self):
        command = [sys.executable, str(SCRIPTS / "ver35_candidate.py")]
        result = subprocess.run(
            command + ["capture", *self.cli_args()], capture_output=True, check=False
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, self.capture())
        self.record.write_bytes(result.stdout)
        result = subprocess.run(
            command + ["check", "--record", str(self.record), *self.cli_args()],
            capture_output=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout,
            b"Candidate identity matches; eligibility and approval are not established.\n",
        )

    def test_cli_refuses_duplicate_names_and_never_prints_input_contents(self):
        command = [
            sys.executable,
            str(SCRIPTS / "ver35_candidate.py"),
            "capture",
            *self.cli_args(),
        ]
        result = subprocess.run(
            command + ["--evidence", f"runtime={self.options['artifact']}"],
            capture_output=True,
            check=False,
        )
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stdout, b"")
        self.assertNotIn(b"final artifact", result.stderr)

    def test_cli_malformed_names_and_options_have_fixed_error_text(self):
        command = [sys.executable, str(SCRIPTS / "ver35_candidate.py")]
        for args in [
            ["untrusted\n::error::spoof"],
            ["capture", *self.cli_args(), "--policy", "missing-separator"],
            ["capture", *self.cli_args(), "--policy", "empty="],
        ]:
            with self.subTest(args=args):
                result = subprocess.run(
                    command + args, capture_output=True, check=False
                )
                self.assertEqual(result.returncode, 1)
                self.assertEqual(result.stdout, b"")
                self.assertNotIn(b"::error::spoof", result.stderr)

    def test_main_streams_canonical_bytes_and_refuses_bad_options_in_process(self):
        stream = io.BytesIO()
        with patch.object(candidate.sys, "stdout", SimpleNamespace(buffer=stream)):
            self.assertEqual(candidate.main(["capture", *self.cli_args()]), 0)
        self.assertEqual(stream.getvalue(), self.capture())
        self.record.write_bytes(stream.getvalue())
        with patch.object(candidate.sys, "stdout", io.StringIO()) as output:
            self.assertEqual(
                candidate.main(
                    ["check", "--record", str(self.record), *self.cli_args()]
                ),
                0,
            )
        self.assertIn("identity matches", output.getvalue())
        for args in [
            ["bad"],
            ["capture", *self.cli_args(), "--policy", "broken"],
            ["capture", *self.cli_args(), "--policy", "empty="],
        ]:
            with (
                self.subTest(args=args),
                patch.object(candidate.sys, "stderr", io.StringIO()) as error,
            ):
                self.assertEqual(candidate.main(args), 1)
                self.assertTrue(
                    error.getvalue().startswith("Candidate identity refused:")
                )


if __name__ == "__main__":
    unittest.main()
