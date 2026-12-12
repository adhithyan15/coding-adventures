"""Harmless text framing controls, never native execution or policy verdicts."""

from __future__ import annotations

import hashlib
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_trace as trace

ARGV = ("/subject/codec-validator", "--rcg-child", "ver35-native-" + "a" * 32, "enforce", "--rcg-container")
EXEC = 'execve("/subject/codec-validator", ["/subject/codec-validator", "--rcg-child", "' + ARGV[2] + '", "enforce", "--rcg-container"], []) = 0'


def recorded(*body, status=0):
    lines = [EXEC, *body, f"exit_group({status}) = ?", f"+++ exited with {status} +++"]
    return "".join("11    " + line + "\n" for line in lines).encode()


class TraceTests(unittest.TestCase):
    def admit(self, data):
        return trace.frame_native_trace(data, argv=ARGV)

    def refuse(self, data):
        with self.assertRaises(trace.TraceError):
            self.admit(data)

    def test_complete_profile_preserves_all_raw_records_and_identity(self):
        data = recorded('read(3, "bytes", 5) = 5', 'brk(NULL) = 0x123',
                        'unknown_call({x=[(1)]}, /* opaque comment ... */ 0) = -1 EINVAL (Invalid argument)',
                        'poll([{fd=0, events=0}], 1, 0) = 0 (Timeout)',
                        'ppoll([], 0, NULL, NULL, 0) = 0 (Timeout)')
        with patch("builtins.open", side_effect=AssertionError("no host read")), patch(
            "subprocess.Popen", side_effect=AssertionError("no process")
        ):
            result = self.admit(data)
        self.assertEqual(result.sha256, hashlib.sha256(data).hexdigest())
        self.assertEqual(result.length, len(data))
        self.assertEqual(result.pid, 11)
        self.assertEqual(result.exit_status, 0)
        self.assertEqual(len(result.calls), 7)
        self.assertIn(("unknown_call", 1), result.counts)
        self.assertEqual(result.calls[1].arguments, '3, "bytes", 5')
        self.assertNotIn("eligibility", result.__dataclass_fields__)
        self.assertEqual(self.admit(recorded(status=255)).exit_status, 255)
        pointer_env = recorded().replace(b"[])", b"0x123 /* 0 vars */)")
        self.assertEqual(self.admit(pointer_env).pid, 11)

    def test_quoted_content_is_data_not_framing_or_phase_authority(self):
        data = recorded(r'write(2, "RCG-ARMED harmless\n) = 0 +++ exited with 0 +++", 49) = 49',
                        r'write(1, "\"\\\a\b\f\n\r\t\v\0\07\177\377\x41 ... ([{}])", 32) = 32',
                        'opaque("plain strings remain data") = -7')
        result = self.admit(data)
        self.assertEqual(dict(result.counts)["write"], 2)
        self.assertEqual(len(result.calls), 5)
        self.assertFalse(hasattr(result, "armed"))

    def test_context_and_first_exec_must_match(self):
        for argv in [None, [], list(ARGV[:-1]), [None, *ARGV[1:]],
                     [*ARGV[:2], "bad", *ARGV[3:]], [*ARGV[:3], "other", ARGV[4]],
                     [*ARGV[:4], "other"], ["/other", *ARGV[1:]], [ARGV[0], "other", *ARGV[2:]]]:
            with self.subTest(argv=argv), self.assertRaises(trace.TraceError):
                trace.frame_native_trace(recorded(), argv=argv)
        for change in [recorded().replace(b"execve", b"read", 1), recorded().replace(b'[]', b'["X=1"]', 1),
                       recorded().replace(b"enforce", b"other", 1), recorded().replace(b") = 0", b") = -1", 1)]:
            self.refuse(change)

    def test_bytes_records_and_nesting_have_hard_bounds(self):
        for data in [None, "text", bytearray(recorded()), b"", recorded()[:-1], recorded() + b"\n",
                     recorded().replace(b"11 ", b"11\t", 1), recorded() + b"\xff\n", recorded() + b"\r\n"]:
            with self.subTest(data=repr(data)[:40]):
                self.refuse(data)
        for name, value in [("MAX_TRACE", 1), ("MAX_LINE", 1), ("MAX_RECORDS", 2), ("MAX_DEPTH", 1)]:
            with self.subTest(limit=name), patch.object(trace, name, value):
                self.refuse(recorded())

    def test_pid_and_entire_terminal_lifecycle_are_required(self):
        data = recorded()
        for change in [data.replace(b"11 ", b"0 ", 1), data.replace(b"11 ", b"011 ", 1),
                       data.replace(b"11 ", b"2147483648 ", 1), data.replace(b"11 ", b"[pid 11] ", 1),
                       data.replace(b"11    exit_group", b"12    exit_group"),
                       data.replace(b"exited with 0", b"exited with 1"),
                       data + b"11    getpid() = 11\n", data.rsplit(b"11    +++", 1)[0],
                       data.replace(b"11    exit_group(0) = ?\n", b""),
                       data.replace(b"exit_group(0)", b"exit_group(256)"),
                       data.replace(b"exit_group(0)", b"exit_group(00)"),
                       data.replace(b"exit_group(0) = ?", b"exit_group(0) = 0"),
                       data.replace(b"+++ exited with 0 +++", b"+++ killed by SIGTERM +++")]:
            with self.subTest(change=change[-90:]):
                self.refuse(change)
        self.refuse(recorded('exit_group(0) = ?', 'getpid() = 11'))

    def test_incomplete_or_unsupported_records_never_disappear(self):
        for body in ['read(3, "text", 4', 'read([}) = 0', 'read(3) suffix = 0', 'read(3) = ',
                     'read(3) = 0 trailing', 'diagnostic text', '--- SIGTERM {si_signo=SIGTERM} ---',
                     '<... read resumed>) = 0', 'read(3, <unfinished ...>',
                     'read(3, "short"..., 8) = 8', 'fstat(3, {a=1, ...}) = 0',
                     'read(3, /* unclosed) = 0', 'read(3, /* nested /* bad */ 0) = 0',
                     'read(3, */ stray) = 0', "read(3, 'x') = 0", r'read(3, \outside) = 0',
                     r'read(3, "\q", 1) = 1', r'read(3, "\400", 1) = 1',
                     r'read(3, "\x1", 1) = 1', 'read(3, "unclosed) = 0', 'read(3, "ends\\',
                     'read(3) = ?', 'read(3) = -0', 'read(3) = 18446744073709551616',
                     'read(3) = -1 EINVAL (unclosed', 'read(3) = 0 (Timeout)']:
            with self.subTest(body=body):
                self.refuse(recorded(body))
        for call in trace.PROCESS_CALLS:
            with self.subTest(call=call):
                self.refuse(recorded(call + "(0) = 0"))


if __name__ == "__main__":
    unittest.main()
