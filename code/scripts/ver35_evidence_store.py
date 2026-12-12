"""Restorable unqualified diagnostic bytes through the shared CAS02 facade.

CAS identities bind bytes, never approval. The caller grants the store and its
bounded backend; this module introduces no store implementation. VER35v.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from dataclasses import dataclass
from pathlib import Path

# Application tool provenance is a precondition. Isolated CLI startup admits
# only these fixed trusted-monorepo helpers, never candidate import roots.
ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0,str(Path(__file__).resolve().parent))
sys.path.insert(0,str(ROOT/"code/packages/python/content_addressable_storage/src"))
from coding_adventures_content_addressable_storage import (
    BackendError,
    CorruptObject,
    Digest,
    HashAlgorithm,
    InvalidDigest,
    MissingObject,
    ObjectTooLarge,
    VerifiedCAS,
)
from ver35_candidate import CandidateError, _read_identity, _validate_metadata
from ver35_installed_capture import CaptureError, _stream
from ver35_startup import StartupError, inspect_startup_envelope
from ver35_trace import TraceError, frame_native_trace

SCHEMA = "ver35-installed-diagnostic-store-v1"
MAX_OBJECT = 16*1024*1024
MAX_TOTAL = 64*1024*1024
MAX_INDEX = 64*1024
LIMITS = {"archive":16*1024*1024,"diagnostic":16*1024*1024,"compiled-library":512*1024,
          "native-validator":8*1024*1024,"subject-stdout":1024*1024,"subject-stderr":1024*1024,"subject-trace":1024*1024}
STATES = {"schema":SCHEMA,"eligibility":"not-evaluated","capability_verdict":"not-evaluated",
          "receipt":"not-authenticated","closure":"diagnostic-objects-only"}
CAS_ERRORS = (BackendError,CorruptObject,InvalidDigest,MissingObject,ObjectTooLarge)


class EvidenceError(Exception):
    """Fixed refusal without payload, provider cause or local path disclosure."""


def _canonical(value):
    return json.dumps(value,sort_keys=True,separators=(",",":"),allow_nan=False).encode()


def _pairs(items):
    result={}
    for key,value in items:
        if key in result:
            raise EvidenceError("diagnostic JSON has duplicate fields")
        result[key]=value
    return result


def _constant(_):
    raise EvidenceError("diagnostic JSON numeric values are unsupported")


def _json(payload,limit):
    if type(payload) is not bytes or not payload or len(payload)>limit:
        raise EvidenceError("diagnostic JSON bytes exceed profile bounds")
    try:
        text=payload.decode("utf-8")
        inside=escaped=False
        depth=nodes=0
        for char in text:
            if inside:
                if escaped: escaped=False
                elif char=="\\": escaped=True
                elif char=='"': inside=False
            elif char=='"': inside=True
            elif char in "[{": depth+=1; nodes+=1
            elif char in "]}": depth-=1
            elif char in ",:": nodes+=1
            if depth>32 or nodes>20000:
                raise EvidenceError("diagnostic JSON structure exceeds profile bounds")
        return json.loads(text,object_pairs_hook=_pairs,parse_constant=_constant,parse_float=_constant)
    except (UnicodeError,ValueError,RecursionError):
        raise EvidenceError("diagnostic JSON is unsupported") from None


def _identity(payload):
    return {"sha256":hashlib.sha256(payload).hexdigest(),"length":len(payload)}


def _context(source,version):
    try:
        _validate_metadata("rust/wasm-leb128",version,"https://crates.io",source)
    except (CandidateError,ValueError,TypeError):
        raise EvidenceError("expected diagnostic context is unsupported") from None
    return {"package":"rust/wasm-leb128","version":version,"source_revision":source}


def _assets(report_bytes,archive,context):
    if type(archive) is not bytes or len(archive)>min(MAX_OBJECT,LIMITS["archive"]):
        raise EvidenceError("diagnostic archive bytes exceed profile bounds")
    report=_json(report_bytes,min(MAX_OBJECT,LIMITS["diagnostic"]))
    if (type(report) is not dict or set(report)!={"schema","diagnostic_only","eligibility","capability_verdict","build_receipt","build","capture","runtime_policy","framing"}
            or report["schema"]!="ver35-installed-outer-diagnostic-v2" or report["diagnostic_only"] is not True
            or report["eligibility"]!="not-evaluated" or report["capability_verdict"]!="not-evaluated"
            or report["build_receipt"]!="not-authenticated"):
        raise EvidenceError("diagnostic profile is unsupported")
    try:
        build,captured=report["build"],report["capture"]
        if {key:build[key] for key in context}!=context or _canonical(build["artifact"])!=_canonical(_identity(archive)):
            raise EvidenceError("diagnostic context or archive identity differs")
        compiled=build["compilation"]["cases"]["installed-codec"]["streams"]["artifact"]
        linked=build["link"]["cases"]["installed-validator"]
        values={"archive":archive,"diagnostic":report_bytes,
                "compiled-library":_stream(compiled,LIMITS["compiled-library"]),
                "native-validator":_stream(linked["streams"]["artifact"],LIMITS["native-validator"])}
        for name in ("stdout","stderr","trace"):
            values["subject-"+name]=_stream(captured["streams"][name],LIMITS["subject-"+name])
        native_id=_identity(values["native-validator"])
        if (_canonical(build["link_inputs"]["input/installed/libwasm_leb128.rlib"])!=_canonical(_identity(values["compiled-library"]))
                or any(type(projection["length"]) is not int or any(projection[key]!=native_id[key] for key in native_id)
                       for projection in (linked["native_projection"],captured["subject"]))):
            raise EvidenceError("diagnostic compiled or subject identity differs")
        raw=values["subject-trace"]
        framed=frame_native_trace(raw,argv=captured["argv"])
        expected={"profile":framed.profile,"sha256":framed.sha256,"length":framed.length,"pid":framed.pid,
                  "call_count":len(framed.calls),"counts":dict(framed.counts),"exit_status":framed.exit_status}
        runtime=inspect_startup_envelope(raw,argv=captured["argv"],runtime=captured["runtime"])
        if (framed.exit_status!=0 or type(captured["subject_returncode"]) is not int or captured["subject_returncode"]!=0
                or _canonical(report["framing"])!=_canonical(expected) or _canonical(report["runtime_policy"])!=_canonical(runtime)):
            raise EvidenceError("diagnostic runtime data consistency differs")
    except (KeyError,TypeError,ValueError,CaptureError,TraceError,StartupError):
        raise EvidenceError("diagnostic stage data is unsupported or inconsistent") from None
    _budgets({role:{"algorithm":"sha256",**_identity(value)} for role,value in values.items()})
    return values


def _budgets(records):
    if type(records) is not dict or set(records)!=set(LIMITS):
        raise EvidenceError("diagnostic object roles are incomplete or unsupported")
    total=0
    for role,record in records.items():
        if (type(record) is not dict or set(record)!={"algorithm","sha256","length"} or record["algorithm"]!="sha256"
                or type(record["sha256"]) is not str or re.fullmatch(r"[0-9a-f]{64}",record["sha256"]) is None
                or type(record["length"]) is not int or not 0<=record["length"]<=min(MAX_OBJECT,LIMITS[role])):
            raise EvidenceError("diagnostic object identity exceeds profile bounds")
        total+=record["length"]
    if total>MAX_TOTAL:
        raise EvidenceError("diagnostic object aggregate exceeds profile bound")


@dataclass(frozen=True)
class RootReference:
    sha256: str
    length: int

    def __post_init__(self):
        if (type(self.sha256) is not str or re.fullmatch(r"[0-9a-f]{64}",self.sha256) is None
                or type(self.length) is not int or not 0<self.length<=MAX_INDEX):
            raise EvidenceError("diagnostic root reference is unsupported")


@dataclass(frozen=True)
class EvidenceAsset:
    role: str
    payload: bytes


@dataclass(frozen=True)
class StoredDiagnostic:
    reference: RootReference
    index: bytes
    assets: tuple[EvidenceAsset,...]

    def describe(self):
        return {"schema":SCHEMA,"eligibility":"not-evaluated","root":{"sha256":self.reference.sha256,"length":self.reference.length},
                "index":_json(self.index,MAX_INDEX)}


def _read(store,record):
    if type(store) is not VerifiedCAS:
        raise EvidenceError("explicit shared verified store is required")
    address=Digest.from_hex("sha256",record["sha256"])
    value=store.get(address)
    if type(value) is not bytes or _identity(value)!={key:record[key] for key in ("sha256","length")}:
        raise EvidenceError("stored diagnostic bytes differ")
    return value


def _put(store,value):
    expected=_identity(value)
    try:
        existing=_read(store,expected)
        if existing!=value:
            raise EvidenceError("existing diagnostic bytes differ")
    except MissingObject:
        pass
    address=store.put(value)
    if type(address) is not Digest or address.algorithm!="sha256" or address.hex!=expected["sha256"]:
        raise EvidenceError("store address differs from required SHA-256")
    if _read(store,expected)!=value:
        raise EvidenceError("diagnostic read-back differs")


def record_diagnostic(report,archive,*,store,expected_source_revision,expected_version):
    context=_context(expected_source_revision,expected_version)
    values=_assets(report,archive,context)
    index=_canonical(STATES|{"context":context,"objects":{role:{"algorithm":"sha256",**_identity(value)} for role,value in sorted(values.items())}})
    reference=RootReference(hashlib.sha256(index).hexdigest(),len(index))
    try:
        for _,value in sorted(values.items()): _put(store,value)
        _put(store,index)
    except CAS_ERRORS:
        raise EvidenceError("shared diagnostic storage refused") from None
    return StoredDiagnostic(reference,index,tuple(EvidenceAsset(role,value) for role,value in sorted(values.items())))


def restore_diagnostic(reference,*,store,expected_source_revision,expected_version):
    context=_context(expected_source_revision,expected_version)
    if type(reference) is not RootReference:
        raise EvidenceError("diagnostic root reference is unsupported")
    reference.__post_init__()
    try:
        index=_read(store,{"sha256":reference.sha256,"length":reference.length})
        root=_json(index,MAX_INDEX)
        if (type(root) is not dict or set(root)!=set(STATES)|{"context","objects"}
                or any(root[key]!=value for key,value in STATES.items()) or root["context"]!=context or _canonical(root)!=index):
            raise EvidenceError("diagnostic root index is unsupported or noncanonical")
        _budgets(root["objects"])
        values={role:_read(store,record) for role,record in sorted(root["objects"].items())}
        if _assets(values["diagnostic"],values["archive"],context)!=values:
            raise EvidenceError("restored diagnostic object roles differ")
    except CAS_ERRORS:
        raise EvidenceError("shared diagnostic restore refused") from None
    return StoredDiagnostic(reference,index,tuple(EvidenceAsset(role,value) for role,value in sorted(values.items())))


def main(argv=None):
    parser=argparse.ArgumentParser(description=__doc__)
    commands=parser.add_subparsers(dest="mode",required=True)
    for mode in ("record","restore"):
        command=commands.add_parser(mode)
        for name in ("store-root","expected-source-revision","expected-version"):
            command.add_argument("--"+name,required=True)
        if mode=="record":
            command.add_argument("--diagnostic",required=True)
            command.add_argument("--artifact",required=True)
        else:
            command.add_argument("--root-sha256",required=True)
            command.add_argument("--root-length",type=int,required=True)
    args=parser.parse_args(argv)
    try:
        context={"expected_source_revision":args.expected_source_revision,"expected_version":args.expected_version}
        _context(args.expected_source_revision,args.expected_version)
        if args.mode=="record":
            _,report=_read_identity(Path(args.diagnostic),MAX_OBJECT,collect=True)
            _,archive=_read_identity(Path(args.artifact),MAX_OBJECT,collect=True)
        else:
            reference=RootReference(args.root_sha256,args.root_length)
        # Only the explicit application boundary selects the native adapter.
        from coding_adventures_content_addressable_storage import FileBackend
        with FileBackend(Path(args.store_root),max_object_bytes=MAX_OBJECT) as backend:
            store=VerifiedCAS(backend,HashAlgorithm("sha256",32,lambda data:hashlib.sha256(data).digest()))
            result=record_diagnostic(report,archive,store=store,**context) if args.mode=="record" else restore_diagnostic(reference,store=store,**context)
    except (EvidenceError,CandidateError,OSError,*CAS_ERRORS):
        print(json.dumps({"schema":SCHEMA,"eligibility":"not-evaluated","status":"unavailable-or-failed","reason":"diagnostic storage operation refused"},sort_keys=True))
        return 1
    print(json.dumps(result.describe(),sort_keys=True))
    return 0


if __name__=="__main__":
    raise SystemExit(main())
