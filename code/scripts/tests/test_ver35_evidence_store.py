"""Real CAS02 providers with inert installed-diagnostic fixture bytes."""

from __future__ import annotations

import contextlib
import hashlib
import io
import json
import runpy
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
import test_ver35_installed_capture as capture_fixtures
import ver35_evidence_store as evidence
from coding_adventures_content_addressable_storage import (
    Digest,
    FileBackend,
    HashAlgorithm,
    MemoryBackend,
    VerifiedCAS,
)


def canonical(value):
    return json.dumps(value,sort_keys=True,separators=(",",":"),allow_nan=False).encode()


class Files:
    """A file-like backend, explicitly supplied; no native file operation."""

    def __init__(self):
        self.objects={}
        self.calls=[]
        self.fail_after=None

    def read(self,address):
        self.calls.append(("read",address))
        return self.objects[address].getvalue()

    def put_if_absent(self,address,data):
        self.calls.append(("put",address))
        if self.fail_after is not None and len(self.objects)>=self.fail_after:
            raise OSError("private synthetic provider failure")
        return self.objects.setdefault(address,io.BytesIO(data)).getvalue()


class EvidenceTests(unittest.TestCase):
    def setUp(self):
        self.fixture=capture_fixtures.CaptureTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        report,_=self.fixture.run_capture()
        self.report=canonical(report)+b"\n"
        self.archive=self.fixture.validator.archive.artifact.read_bytes()
        self.context={"expected_source_revision":self.fixture.validator.archive.revision,"expected_version":"0.2.0"}
        self.algorithm=HashAlgorithm("sha256",32,lambda data:hashlib.sha256(data).digest())

    def store(self,backend=None):
        return VerifiedCAS(MemoryBackend() if backend is None else backend,self.algorithm)

    def record(self,store,**changes):
        return evidence.record_diagnostic(changes.get("report",self.report),changes.get("archive",self.archive),store=store,
                                          **(self.context|changes.get("context",{})))

    def restore(self,bundle,store,**changes):
        return evidence.restore_diagnostic(bundle.reference,store=store,**(self.context|changes))

    def test_memory_and_file_like_cold_restore_keep_actual_immutable_bytes(self):
        identities=[]
        for backend in (MemoryBackend(),Files()):
            store=self.store(backend)
            with patch("builtins.open",side_effect=AssertionError("no native IO")),patch("subprocess.Popen",side_effect=AssertionError("no process")):
                stored=self.record(store)
                restored=self.restore(stored,self.store(backend))
            self.assertEqual(restored.assets,stored.assets)
            self.assertEqual(len(stored.assets),7)
            self.assertEqual({asset.role:asset.payload for asset in stored.assets}["archive"],self.archive)
            self.assertEqual(stored.describe()["index"]["closure"],"diagnostic-objects-only")
            self.assertEqual(stored.describe()["index"]["eligibility"],"not-evaluated")
            self.assertEqual(stored.reference.sha256,hashlib.sha256(stored.index).hexdigest())
            with self.assertRaises(AttributeError): stored.assets[0].payload=b"mutable"
            identities.append(stored.reference)
        self.assertEqual(identities[0],identities[1])

    def test_input_context_archive_stream_and_policy_drift_refuse_before_storage(self):
        backend=Files()
        variants=[{"context":{"expected_source_revision":"a"*40}}, {"context":{"expected_version":"0.3.0"}},
                  {"archive":b"inert drift"},{"report":b'{"schema":1,"schema":2}'},{"report":b'{"value":NaN}'},
                  {"report":b"["*34+b"]"*34}, {"report":None},{"report":b"\xff"},
                  {"context":{"expected_source_revision":None}},{"report":b"["+b"0,"*20001+b"0]"}]
        report=json.loads(self.report)
        for key in ("runtime_policy","framing"):
            altered=json.loads(self.report); altered[key]["trace" if key=="runtime_policy" else "sha256"]={} if key=="runtime_policy" else "a"*64
            variants.append({"report":canonical(altered)})
        report["build"]["link_inputs"]["input/installed/libwasm_leb128.rlib"]["sha256"]="b"*64
        variants.append({"report":canonical(report)})
        for value in (False,0.0):
            altered=json.loads(self.report); altered["capture"]["subject_returncode"]=value
            variants.append({"report":canonical(altered)})
        altered=json.loads(self.report); altered["build"]["extra_numeric"]=1.0
        variants.append({"report":canonical(altered).replace(b'1.0',b'1e999')})
        for change in variants:
            with self.subTest(change=list(change)),self.assertRaises(evidence.EvidenceError): self.record(self.store(backend),**change)
        self.assertEqual(backend.calls,[])

    def test_missing_corrupt_and_partial_backend_never_return_a_root(self):
        for mode in ("missing","corrupt"):
            backend=Files(); store=self.store(backend); bundle=self.record(store)
            asset=bundle.assets[0]
            address=Digest.from_hex("sha256",hashlib.sha256(asset.payload).hexdigest())
            if mode=="missing": del backend.objects[address]
            else: backend.objects[address]=io.BytesIO(b"corrupt stored bytes")
            with self.subTest(mode=mode),self.assertRaises(evidence.EvidenceError): self.restore(bundle,store)
        backend=Files(); backend.fail_after=2
        with self.assertRaises(evidence.EvidenceError): self.record(self.store(backend))
        self.assertEqual(len(backend.objects),2)
        self.assertTrue(all(b'"schema":"'+evidence.SCHEMA.encode()+b'"' not in obj.getvalue() for obj in backend.objects.values()))

    def test_wrong_algorithm_and_hash_provider_do_not_mint_sha256_references(self):
        backend=Files()
        wrong=VerifiedCAS(backend,HashAlgorithm("sha1",20,lambda data:hashlib.sha1(data).digest()))
        with self.assertRaises(evidence.EvidenceError): self.record(wrong)
        self.assertEqual(backend.calls,[])
        colliding=VerifiedCAS(Files(),HashAlgorithm("sha256",32,lambda _:b"\0"*32))
        with self.assertRaises(evidence.EvidenceError): self.record(colliding)

    def test_canonical_index_roles_states_and_budgets_are_checked_before_object_reads(self):
        backend=Files(); store=self.store(backend); bundle=self.record(store)
        original=json.loads(bundle.index)
        variants=[]
        for change in ({"eligibility":"approved"},{"extra":True},{"objects":{}},{"schema":"unknown"}): variants.append(original|change)
        for role_change in ({"length":True},{"length":16*1024*1024+1},{"sha256":"A"*64},{"algorithm":"sha1"}):
            altered=json.loads(bundle.index); altered["objects"]["archive"].update(role_change); variants.append(altered)
        for index in variants:
            payload=canonical(index); address=store.put(payload); reference=evidence.RootReference(address.hex,len(payload)); backend.calls.clear()
            with self.subTest(index=list(index)),self.assertRaises(evidence.EvidenceError): evidence.restore_diagnostic(reference,store=store,**self.context)
            self.assertEqual(len(backend.calls),1)
        payload=json.dumps(original,sort_keys=True).encode(); address=store.put(payload)
        with self.assertRaises(evidence.EvidenceError): evidence.restore_diagnostic(evidence.RootReference(address.hex,len(payload)),store=store,**self.context)
        with self.assertRaises(evidence.EvidenceError): self.restore(bundle,store,expected_source_revision="a"*40)
        for name in ("MAX_OBJECT","MAX_TOTAL","MAX_INDEX"):
            with self.subTest(limit=name),patch.object(evidence,name,1),self.assertRaises(evidence.EvidenceError): self.record(store)

    def test_explicit_native_root_cold_restore_and_corruption_refusal(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)
            with FileBackend(root,max_object_bytes=evidence.MAX_OBJECT) as backend:
                bundle=self.record(self.store(backend))
            with FileBackend(root,max_object_bytes=evidence.MAX_OBJECT) as backend:
                self.assertEqual(self.restore(bundle,self.store(backend)).assets,bundle.assets)
            asset=bundle.assets[0]; digest=hashlib.sha256(asset.payload).hexdigest()
            target=root/"sha256"/digest
            target.chmod(0o600)  # owned test fixture only; production stays read-only
            target.write_bytes(b"tampered stored bytes")
            with FileBackend(root,max_object_bytes=evidence.MAX_OBJECT) as backend,self.assertRaises(evidence.EvidenceError):
                self.restore(bundle,self.store(backend))

    def test_cli_uses_explicit_root_and_fixed_refusals(self):
        args=["record","--diagnostic","/not-present","--artifact","/not-present","--store-root","/not-present",
              "--expected-source-revision",self.context["expected_source_revision"],"--expected-version","0.2.0"]
        with contextlib.redirect_stdout(io.StringIO()) as output:
            self.assertEqual(evidence.main(args),1)
        self.assertNotIn("/not-present",output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["eligibility"],"not-evaluated")
        with patch.object(sys,"argv",[evidence.__file__,*args]),contextlib.redirect_stdout(io.StringIO()),self.assertRaises(SystemExit) as error:
            runpy.run_path(evidence.__file__,run_name="__main__")
        self.assertEqual(error.exception.code,1)
        for sha,length in [("A"*64,1),(None,1),("a"*64,False),("a"*64,0),("a"*64,evidence.MAX_INDEX+1)]:
            with self.subTest(sha=sha,length=length),self.assertRaises(evidence.EvidenceError): evidence.RootReference(sha,length)
        with self.assertRaises(evidence.EvidenceError): self.record(None)
        with self.assertRaises(evidence.EvidenceError): evidence.restore_diagnostic(None,store=self.store(),**self.context)

    def test_cli_record_and_cold_restore_emit_metadata_only(self):
        with tempfile.TemporaryDirectory() as temporary:
            work=Path(temporary); root=work/"objects"; root.mkdir(mode=0o700)
            report=work/"diagnostic.json"; report.write_bytes(self.report)
            archive=work/"artifact.crate"; archive.write_bytes(self.archive)
            context=["--store-root",str(root),"--expected-source-revision",self.context["expected_source_revision"],"--expected-version","0.2.0"]
            with contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(evidence.main(["record","--diagnostic",str(report),"--artifact",str(archive),*context]),0)
            recorded=json.loads(output.getvalue()); reference=recorded["root"]
            self.assertNotIn(str(work),output.getvalue())
            with contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(evidence.main(["restore","--root-sha256",reference["sha256"],"--root-length",str(reference["length"]),*context]),0)
            self.assertEqual(json.loads(output.getvalue()),recorded)
            self.assertNotIn("base64",output.getvalue())


if __name__ == "__main__": unittest.main()
