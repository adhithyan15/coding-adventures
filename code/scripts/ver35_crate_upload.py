"""Prepare exact pilot upload bytes as data; no sender or credentials exist here.

The archive/source profile is admitted before framing. A prepared body grants
neither publication authority nor capability qualification. Contract: VER35w.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import struct
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0,str(Path(__file__).resolve().parent))
import ver35_installed_compile as installed
from release_gate import MAX_ARTIFACT_BYTES, InspectedArtifact

SCHEMA = "ver35-pilot-crate-upload-preparation-v1"
MAX_README = 64*1024
MAX_METADATA = 128*1024
MAX_BODY = MAX_ARTIFACT_BYTES+MAX_METADATA+8
ORIGIN = "https://crates.io"
ENDPOINT = "/api/v1/crates/new"


class UploadError(Exception):
    """Fixed preparation refusal without source paths or candidate payloads."""


def _identity(payload):
    return {"sha256":hashlib.sha256(payload).hexdigest(),"length":len(payload)}


@dataclass(frozen=True)
class PreparedUpload:
    source_revision: str
    version: str
    metadata: bytes
    archive: bytes
    body: bytes

    @property
    def headers(self):
        return (("Content-Type","application/octet-stream"),("Accept","application/json"),("Content-Length",str(len(self.body))))

    def describe(self):
        return {"schema":SCHEMA,"diagnostic_only":True,"eligibility":"not-evaluated",
                "publication_authority":"not-granted","approval":"not-established",
                "package":"rust/wasm-leb128","version":self.version,"source_revision":self.source_revision,
                "origin":ORIGIN,"method":"PUT","path":ENDPOINT,"headers":dict(self.headers),
                "metadata":_identity(self.metadata),"archive":_identity(self.archive),"body":_identity(self.body)}


def _frame(inspected,*,version,source_revision):
    if (type(inspected) is not InspectedArtifact or type(inspected.compressed) is not bytes
            or type(inspected.length) is not int or len(inspected.compressed)>MAX_ARTIFACT_BYTES
            or len(inspected.compressed)!=inspected.length
            or hashlib.sha256(inspected.compressed).hexdigest()!=inspected.sha256):
        raise UploadError("exact inspected compressed bytes are unavailable or inconsistent")
    # Admission already proved the exact Cargo/source/export profile. Re-parse
    # its data only; no workspace inheritance, configuration or hooks are read.
    try:
        readme=inspected.members["README.md"]
        if type(readme) is not bytes or len(readme)>MAX_README:
            raise UploadError("upload README exceeds the supported profile")
        package=tomllib.loads(inspected.members["Cargo.toml"].decode("utf-8"))["package"]
        if package["name"]!="wasm-leb128" or package["version"]!=version:
            raise UploadError("upload package metadata differs from expected context")
        metadata={"name":"wasm-leb128","vers":version,"deps":[],"features":{},"authors":[],
                  "description":package["description"],"documentation":None,"homepage":None,
                  "readme":readme.decode("utf-8"),"readme_file":"README.md","keywords":[],"categories":[],
                  "license":"MIT","license_file":None,"repository":"https://github.com/adhithyan15/coding-adventures",
                  "badges":{},"links":None,"rust_version":None}
        encoded=json.dumps(metadata,sort_keys=True,separators=(",",":"),ensure_ascii=False,allow_nan=False).encode("utf-8")
    except (KeyError,TypeError,ValueError,UnicodeError):
        raise UploadError("upload metadata is unsupported") from None
    archive=inspected.compressed
    if (len(encoded)>MAX_METADATA or len(encoded)>0xFFFFFFFF or len(archive)>0xFFFFFFFF
            or len(encoded)+len(archive)+8>MAX_BODY):
        raise UploadError("upload frame exceeds profile bounds")
    # Independent tests unpack both u32 words and verify the exact archive tail.
    body=struct.pack("<I",len(encoded))+encoded+struct.pack("<I",len(archive))+archive
    return PreparedUpload(source_revision,version,encoded,archive,body)


def prepare_codec_upload(*,package,version,source_revision,artifact,git_dir):
    try:
        inspected,_=installed._admit_codec(package=package,version=version,source_revision=source_revision,
                                          artifact=artifact,git_dir=git_dir,capture_compressed=True)
    except installed.InstalledCompileError:
        raise UploadError("upload source/export admission refused") from None
    return _frame(inspected,version=version,source_revision=source_revision)


def main(argv=None):
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ("package","version","source-revision","artifact","git-dir"):
        parser.add_argument("--"+name,required=True)
    args=parser.parse_args(argv)
    try:
        result=prepare_codec_upload(**vars(args))
    except UploadError as error:
        print(json.dumps({"schema":SCHEMA,"eligibility":"not-evaluated","publication_authority":"not-granted",
                          "status":"unavailable-or-failed","reason":str(error)},sort_keys=True))
        return 1
    print(json.dumps(result.describe(),sort_keys=True))
    return 0


if __name__=="__main__":
    raise SystemExit(main())
