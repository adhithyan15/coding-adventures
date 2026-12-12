"""Decode the prepared wire body independently; no registry request is sent."""

from __future__ import annotations

import contextlib
import hashlib
import io
import json
import runpy
import struct
import sys
import unittest
from dataclasses import replace
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
import test_ver35_export_judge as fixtures
import ver35_crate_upload as upload


class UploadTests(unittest.TestCase):
    def setUp(self):
        self.fixture=fixtures.JudgeTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.arguments=self.fixture.arguments

    def prepare(self):
        return upload.prepare_codec_upload(**self.arguments)

    def test_independent_wire_decode_preserves_exact_admitted_archive_and_metadata(self):
        prepared=self.prepare()
        body=prepared.body
        metadata_length=struct.unpack_from('<I',body)[0]
        metadata=json.loads(body[4:4+metadata_length])
        archive_length=struct.unpack_from('<I',body,4+metadata_length)[0]
        actual=body[8+metadata_length:]
        self.assertEqual(len(actual),archive_length)
        self.assertEqual(actual,self.fixture.artifact.read_bytes())
        self.assertEqual(actual,prepared.archive)
        self.assertEqual(metadata['name'],'wasm-leb128')
        self.assertEqual(metadata['vers'],'0.2.0')
        self.assertEqual(metadata['deps'],[])
        self.assertEqual(metadata['features'],{})
        self.assertEqual(metadata['license'],'MIT')
        self.assertEqual(metadata['readme'],self.fixture.members['README.md'].decode())
        self.assertEqual(metadata['readme_file'],'README.md')
        report=prepared.describe()
        self.assertEqual(report['origin'],'https://crates.io')
        self.assertEqual(report['method'],'PUT')
        self.assertEqual(report['path'],'/api/v1/crates/new')
        self.assertEqual(report['eligibility'],'not-evaluated')
        self.assertEqual(report['publication_authority'],'not-granted')
        self.assertEqual(report['body']['sha256'],hashlib.sha256(body).hexdigest())
        self.assertEqual(dict(prepared.headers)['Content-Length'],str(len(body)))
        self.assertNotIn('Authorization',dict(prepared.headers))
        with self.assertRaises(AttributeError): prepared.body=b'mutable'

    def test_source_export_context_and_unknown_profiles_refuse_before_framing(self):
        with patch.object(upload,'_frame',side_effect=AssertionError('must not frame')):
            for change in ({'package':'outside'},{'version':'0.3.0'},{'source_revision':'bad'},{'artifact':None}):
                with self.subTest(change=change),self.assertRaises(upload.UploadError): upload.prepare_codec_upload(**(self.arguments|change))
            self.fixture.members['src/lib.rs']+=b'inert drift'
            self.fixture.write_artifact()
            with self.assertRaises(upload.UploadError): self.prepare()

    def test_captured_path_changes_cannot_substitute_the_request_tail(self):
        original=upload.installed._admit_codec
        data=self.fixture.artifact.read_bytes()
        def admitted(**arguments):
            snapshot=original(**arguments)
            self.fixture.artifact.write_bytes(b'later path replacement')
            return snapshot
        with patch.object(upload.installed,'_admit_codec',side_effect=admitted): prepared=self.prepare()
        self.assertEqual(prepared.archive,data)
        self.assertTrue(prepared.body.endswith(data))

    def test_pure_framing_never_uses_host_services_or_configuration(self):
        inspected,_=upload.installed._admit_codec(**self.arguments,capture_compressed=True)
        with patch('builtins.open',side_effect=AssertionError('no file')),patch('subprocess.Popen',side_effect=AssertionError('no process')):
            result=upload._frame(inspected,version='0.2.0',source_revision=self.fixture.revision)
        self.assertTrue(result.describe()['diagnostic_only'])

    def test_capture_identity_metadata_utf8_and_body_bounds_refuse(self):
        inspected,_=upload.installed._admit_codec(**self.arguments,capture_compressed=True)
        for changed in (replace(inspected,compressed=None),replace(inspected,compressed=b'drift'),replace(inspected,length=1)):
            with self.subTest(changed=changed.length),self.assertRaises(upload.UploadError): upload._frame(changed,version='0.2.0',source_revision=self.fixture.revision)
        for payload in (b'\xff',b'x'*(64*1024+1)):
            changed=replace(inspected,members=inspected.members|{'README.md':payload})
            with self.subTest(size=len(payload)),self.assertRaises(upload.UploadError): upload._frame(changed,version='0.2.0',source_revision=self.fixture.revision)
        for name in ('MAX_METADATA','MAX_BODY'):
            with self.subTest(limit=name),patch.object(upload,name,1),self.assertRaises(upload.UploadError): upload._frame(inspected,version='0.2.0',source_revision=self.fixture.revision)

    def test_cli_is_metadata_only_with_no_sender_or_credential_options(self):
        args=[word for name,value in self.arguments.items() for word in ('--'+name.replace('_','-'),value)]
        with contextlib.redirect_stdout(io.StringIO()) as output: self.assertEqual(upload.main(args),0)
        self.assertNotIn('base64',output.getvalue())
        self.assertNotIn(str(self.fixture.repo),output.getvalue())
        self.assertEqual(json.loads(output.getvalue())['publication_authority'],'not-granted')
        for flag in ('--send','--token','--registry','--qualification-pass'):
            with self.subTest(flag=flag),contextlib.redirect_stderr(io.StringIO()),self.assertRaises(SystemExit): upload.main([*args,flag,'inert'])
        args[1]='outside'
        with contextlib.redirect_stdout(io.StringIO()) as output: self.assertEqual(upload.main(args),1)
        self.assertNotIn(str(self.fixture.repo),output.getvalue())
        with patch.object(sys,'argv',[upload.__file__,*args]),contextlib.redirect_stdout(io.StringIO()),self.assertRaises(SystemExit) as error:
            runpy.run_path(upload.__file__,run_name='__main__')
        self.assertEqual(error.exception.code,1)


if __name__=='__main__': unittest.main()
