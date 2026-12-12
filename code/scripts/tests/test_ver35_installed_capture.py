"""Inert linked bytes and independently framed fake trace; no native execution."""

from __future__ import annotations

import base64
import contextlib
import copy
import hashlib
import io
import json
import runpy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
import test_ver35_installed_validator as validator_fixtures
import ver35_installed_capture as capture
from test_ver35_elf import fixture
from test_ver35_native_probe import runtime_bundle
from test_ver35_seccomp import INSTALL, NNP

native = capture.native
ELF = validator_fixtures.ELF


def record(data):
    return {"length":len(data),"sha256":hashlib.sha256(data).hexdigest(),"base64":base64.b64encode(data).decode("ascii")}


class CaptureTests(unittest.TestCase):
    def setUp(self):
        self.validator = validator_fixtures.ValidatorTests()
        self.validator.setUp()
        self.addCleanup(self.validator.doCleanups)
        self.linked,_ = self.validator.capture()
        self.subject = self.linked["link"]["cases"]["installed-validator"]["streams"]["artifact"]
        machine = patch.object(native.platform,"machine",return_value="x86_64")
        machine.start()
        self.addCleanup(machine.stop)

    def run_capture(self, *, linked=None, bad_trace=False, trace_status=0, startup_calls=()):
        seen = {}

        def outer(bundle, fixtures, *, docker=None):
            with patch.object(native.outer,"_bundle",return_value=runtime_bundle()):
                payloads,_ = bundle(lambda *args:self.fail("no host tool needed in fixture"))
            seen["subject"] = payloads[native.SUBJECT.lstrip("/")]
            argv = fixtures["pilot"]
            seen["argv"] = argv
            launch = 'execve('+json.dumps(argv[0])+', '+json.dumps(list(argv))+', []) = 0'
            lines = (launch,*startup_calls,NNP,INSTALL,'write(1, "candidate marker", 16) = 16',
                     f'exit_group({trace_status}) = ?',f'+++ exited with {trace_status} +++')
            trace = ''.join('17 '+line+'\n' for line in lines).encode()
            if bad_trace:
                trace += b"unframed input\n"
            seen["trace"] = trace
            return {"image":"fixture","tools":runtime_bundle()[1],"frames":{"pilot":(0,b"untrusted TAP",b"untrusted stderr",trace)}}

        with patch.object(capture.validator,"link_installed_validator",return_value=self.linked if linked is None else linked), patch.object(
            native.outer,"_capture_outer",side_effect=outer
        ),patch.object(native,"_read_identity",side_effect=AssertionError("no subject path reopen")):
            result = capture.capture_installed_validator(**self.validator.arguments,docker="/trusted/docker")
        return result,seen

    def test_composition_preserves_actual_bytes_and_keeps_framing_separate(self):
        result,seen = self.run_capture()
        self.assertEqual(seen["subject"],ELF)
        self.assertEqual(result["build"],self.linked)
        self.assertEqual(result["capture"]["subject"]["sha256"],self.subject["sha256"])
        self.assertEqual(result["framing"]["sha256"],hashlib.sha256(seen["trace"]).hexdigest())
        self.assertEqual(result["framing"]["call_count"],5)
        self.assertEqual(result["framing"]["exit_status"],0)
        self.assertEqual(result["capability_verdict"],"not-evaluated")
        self.assertEqual(result["eligibility"],"not-evaluated")
        self.assertEqual(base64.b64decode(result["capture"]["streams"]["stdout"]["base64"]),b"untrusted TAP")
        self.assertNotIn("armed",result["framing"])
        self.assertEqual(result["runtime_policy"]["trace"]["sha256"],result["framing"]["sha256"])
        self.assertEqual(result["runtime_policy"]["observed_filter"]["trace"],result["runtime_policy"]["trace"])

    def test_native_bytes_need_no_subject_path_and_later_path_changes_do_not_matter(self):
        subject = bytes(ELF)
        path = self.validator.archive.artifact
        path.write_bytes(b"irrelevant later path replacement")
        result,seen = self.run_capture()
        self.assertEqual(seen["subject"],subject)
        self.assertEqual(result["capture"]["argv"][0],native.SUBJECT)

    def test_native_type_hash_size_and_projection_refuse_before_tools(self):
        with patch.object(native.outer,"_capture_outer",side_effect=AssertionError("no tools before admission")):
            for payload,digest in [(bytearray(ELF),self.subject["sha256"]),(None,self.subject["sha256"]),
                                   (ELF,"a"*64),(ELF,None),(ELF,"A"*64),(b"not ELF",hashlib.sha256(b"not ELF").hexdigest()),
                                   (fixture(),hashlib.sha256(fixture()).hexdigest())]:
                with self.subTest(payload=type(payload),digest=digest),self.assertRaises(native.NativeProbeError):
                    native.capture_native_bytes(payload,digest)
            with patch.object(native,"MAX_FILE",1),self.assertRaises(native.NativeProbeError):
                native.capture_native_bytes(ELF,self.subject["sha256"])

    def test_strict_stream_records_cannot_change_byte_identity(self):
        good = record(b"inert")
        self.assertEqual(capture._stream(good,5),b"inert")
        changes = [None,[],good|{"extra":True},good|{"length":True},good|{"length":6},good|{"sha256":"A"*64},
                   good|{"sha256":"a"*64},good|{"base64":"!"},good|{"base64":"aW5lcnQ=\n"},
                   good|{"base64":"aW5lcnR="},good|{"base64":b"aW5lcnQ="},good|{"base64":"é"}]
        for changed in changes:
            with self.subTest(changed=changed),self.assertRaises(capture.CaptureError):
                capture._stream(changed,5)
        with self.assertRaises(capture.CaptureError):
            capture._stream(good,1)

    def test_link_identity_drift_and_structural_trace_refusal_never_succeed(self):
        linked = copy.deepcopy(self.linked)
        linked["link"]["cases"]["installed-validator"]["native_projection"]["sha256"] = "a"*64
        with self.assertRaises(capture.CaptureError):
            self.run_capture(linked=linked)
        with self.assertRaises(capture.CaptureError):
            self.run_capture(bad_trace=True)
        with self.assertRaises(capture.CaptureError):
            self.run_capture(trace_status=1)
        with self.assertRaises(capture.CaptureError):
            self.run_capture(startup_calls=('openat(AT_FDCWD, "/not-granted", O_RDONLY) = -1 ENOENT (No such file or directory)',))
        with patch.object(capture.validator,"link_installed_validator",side_effect=capture.validator.ValidatorError("fixed")),self.assertRaises(capture.CaptureError):
            capture.capture_installed_validator(**self.validator.arguments)
        with patch.object(capture.validator,"link_installed_validator",return_value=self.linked),patch.object(
            native,"capture_native_bytes",side_effect=native.NativeProbeError("fixed")
        ),self.assertRaises(capture.CaptureError):
            capture.capture_installed_validator(**self.validator.arguments)

    def test_cli_keeps_fixed_refusal_and_unevaluated_result(self):
        args = [word for name,value in self.validator.arguments.items() for word in ("--"+name.replace("_","-"),str(value))]
        with patch.object(capture,"capture_installed_validator",side_effect=capture.CaptureError("fixed refusal")),contextlib.redirect_stdout(io.StringIO()) as output:
            self.assertEqual(capture.main(args),1)
        self.assertEqual(json.loads(output.getvalue())["eligibility"],"not-evaluated")
        self.assertNotIn(str(self.validator.archive.repo),output.getvalue())
        with patch.object(capture,"capture_installed_validator",return_value={"diagnostic_only":True}),contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(capture.main(args),0)
        args[1] = "outside"
        with patch.object(sys,"argv",[capture.__file__,*args]),contextlib.redirect_stdout(io.StringIO()),self.assertRaises(SystemExit) as error:
            runpy.run_path(capture.__file__,run_name="__main__")
        self.assertEqual(error.exception.code,1)


if __name__ == "__main__":
    unittest.main()
