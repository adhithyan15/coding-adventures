"""Opaque profile framing preserves ordinary limits and no receipt authority."""

import base64
import dataclasses
import importlib.util
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_coverage_frame as frames


def frame(status=0, stdout=b"", stderr=b"", artifact=b"inert ordinary data", profile=b"\0\xffopaque profile"):
    return b"\n".join([frames.MAGIC, str(status).encode(),
                       *(base64.b64encode(raw) for raw in (stdout, stderr, artifact, profile))])+b"\n"


class CoverageFrameTests(unittest.TestCase):
    def refuses(self, payload):
        with self.assertRaises(frames.CoverageFrameError) as error:
            frames.decode_coverage_frame(payload)
        self.assertNotIn("private-marker", str(error.exception))

    def test_binary_streams_and_statuses_keep_ordinary_tuple_and_frozen_unqualified_state(self):
        for status in (0, 1, 14, 15, 137, 255):
            value = frames.decode_coverage_frame(frame(status, b"\xffout", b"\0err", b"\x80artifact"))
            self.assertEqual(value.ordinary(), (status, b"\xffout", b"\0err", b"\x80artifact"))
            self.assertEqual(value.profile, b"\0\xffopaque profile")
            description = value.describe()
            self.assertEqual(description["transport"], "data-only")
            self.assertEqual(description["profile_format"], "not-validated")
            self.assertEqual(description["producer_origin"], "not-authenticated")
            self.assertEqual(description["eligibility"], "not-evaluated")
            self.assertEqual(description["streams"]["profile"]["length"], len(value.profile))
            self.assertNotIn("opaque profile", str(description))
            with self.assertRaises(dataclasses.FrozenInstanceError):
                value.status = 0
        self.assertEqual(frames.decode_coverage_frame(frame(artifact=b"")).ordinary(), (0, b"", b"", b""))
        with self.assertRaises(TypeError):
            frames.decode_coverage_frame(frame(), profile="caller override")

    def test_exact_bytes_magic_line_count_status_and_terminal_framing(self):
        class Bytes(bytes):
            pass
        payload = frame()
        for bad in (None, "text", bytearray(payload), memoryview(payload), Bytes(payload), b"", b"private-marker",
                    payload[:-1], payload+b"\n", payload*2, payload.replace(b"\n", b"\r\n"),
                    payload.replace(frames.MAGIC, b"ver35-compiler-fixture-v1"),
                    b"\n".join(payload.split(b"\n")[:-2])+b"\n", b"x"*(2*1024*1024+1)):
            self.refuses(bad)
        for status in ("00", "01", "-1", "+1", "256", "999", "1000", "1.0", "1e0", " true", "", "private-marker"):
            self.refuses(frame(status=status))

    def test_each_stream_requires_strict_canonical_base64_without_repair(self):
        payload = frame(stdout=b"a", stderr=b"a", artifact=b"a", profile=b"a")
        for index in range(2, 6):
            for token in (b"*", b"Y Q==", b"YQ=", b"YQ===", b"YR==", b"\xff", b"private-marker"):
                parts = payload.split(b"\n")
                parts[index] = token
                self.refuses(b"\n".join(parts))
        self.refuses(frame(profile=b""))

    def test_ordinary_cumulative_and_separate_profile_caps_preserve_preallocation_guards(self):
        limit = 512*1024
        accepted = frames.decode_coverage_frame(frame(stdout=b"x"*limit, artifact=b"", profile=b"p"*limit))
        self.assertEqual(len(accepted.stdout), limit)
        self.assertEqual(len(accepted.profile), limit)
        self.refuses(frame(stdout=b"x"*limit, stderr=b"x", artifact=b""))
        self.refuses(frame(stderr=b"x"*limit, artifact=b"x"))
        self.refuses(frame(profile=b"p"*(limit+1)))
        # No decode occurs for an encoded ordinary field over its allocation
        # ceiling, even when the overall frame still fits its transport cap.
        parts = frame().split(b"\n")
        parts[2] = b"A"*(4*((limit+2)//3)+1)
        with patch.object(frames.base64, "b64decode", wraps=base64.b64decode) as decode:
            self.refuses(b"\n".join(parts))
        self.assertEqual(decode.call_count, 0)
        with patch.object(frames.base64, "b64decode", wraps=base64.b64decode) as decode:
            self.refuses(frame(stdout=b"x"*limit, stderr=b"x", artifact=b""))
        self.assertEqual(decode.call_count, 1)

    def test_decoded_lengths_cannot_hide_behind_short_canonical_encodings(self):
        limit = 512*1024
        # A four-character field fits the encoded bound for one remaining
        # byte, but unpadded base64 decodes to three and must still refuse.
        self.refuses(frame(stdout=b"x"*(limit-1), stderr=b"abc", artifact=b""))

    def test_pure_import_and_computation_do_not_acquire_host_authority(self):
        name = "ver35_coverage_frame_pure_test"
        spec = importlib.util.spec_from_file_location(name, frames.__file__)
        module = importlib.util.module_from_spec(spec)
        sys.modules[name] = module
        self.addCleanup(sys.modules.pop, name, None)
        with patch("pathlib.Path.resolve", side_effect=AssertionError("no resolve")), patch("os.open", side_effect=AssertionError("no file")), patch(
            "builtins.open", side_effect=AssertionError("no file")
        ), patch("subprocess.Popen", side_effect=AssertionError("no process")):
            spec.loader.exec_module(module)
            self.assertEqual(module.decode_coverage_frame(frame()).describe()["coverage_completeness"], "not-established")


if __name__ == "__main__":
    unittest.main()
