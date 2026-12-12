"""Installed validator build plus byte-preserving outer capture and framing.

Every returned record remains diagnostic data. Framing a syscall never grants
its authority or establishes package honesty. Contract: VER35s.
"""

from __future__ import annotations

import argparse
import base64
import binascii
import hashlib
import json
import re
import sys
from pathlib import Path

sys.path.insert(0,str(Path(__file__).resolve().parent))
import ver35_installed_validator as validator
import ver35_native_probe as native
from ver35_startup import StartupError, inspect_startup_envelope
from ver35_trace import MAX_TRACE, TraceError, frame_native_trace

SCHEMA = "ver35-installed-outer-diagnostic-v2"


class CaptureError(Exception):
    """Fixed refusal without raw subject output, traces or local paths."""


def _stream(record, limit):
    # The application produces these records from bounded raw frames. Recheck
    # their identities at the composition boundary before assigning a new role.
    if (type(record) is not dict or set(record) != {"length","sha256","base64"}
            or type(record["length"]) is not int or not 0 <= record["length"] <= limit
            or type(record["sha256"]) is not str or not re.fullmatch(r"[0-9a-f]{64}",record["sha256"])
            or type(record["base64"]) is not str or not record["base64"].isascii()
            or len(record["base64"]) > 4*((limit+2)//3)):
        raise CaptureError("diagnostic stream metadata is unsupported or oversized")
    try:
        payload = base64.b64decode(record["base64"],validate=True)
    except (ValueError,binascii.Error):
        raise CaptureError("diagnostic stream encoding is invalid") from None
    if (len(payload) != record["length"] or base64.b64encode(payload).decode("ascii") != record["base64"]
            or hashlib.sha256(payload).hexdigest() != record["sha256"]):
        raise CaptureError("diagnostic stream byte identity differs")
    return payload


def capture_installed_validator(*, package, version, source_revision, artifact, git_dir, toolchain, support_pins, docker=None):
    try:
        built = validator.link_installed_validator(package=package,version=version,source_revision=source_revision,
                                                   artifact=artifact,git_dir=git_dir,toolchain=toolchain,
                                                   support_pins=support_pins,docker=docker)
        linked = built["link"]["cases"]["installed-validator"]
        subject = _stream(linked["streams"]["artifact"],validator.compiler._frame_limits("installed-validator")[1])
        captured = native.capture_native_bytes(subject,linked["native_projection"]["sha256"],docker=docker)
        raw_trace = _stream(captured["streams"]["trace"],MAX_TRACE)
        framed = frame_native_trace(raw_trace,argv=captured["argv"])
        if framed.exit_status != captured["subject_returncode"]:
            raise CaptureError("trace terminal status differs from captured subject")
        startup = inspect_startup_envelope(raw_trace,argv=captured["argv"],runtime=captured["runtime"])
    except (validator.ValidatorError,native.NativeProbeError,TraceError,StartupError):
        raise CaptureError("installed outer diagnostic refused") from None
    return {"schema":SCHEMA,"diagnostic_only":True,"eligibility":"not-evaluated",
            "capability_verdict":"not-evaluated","build_receipt":"not-authenticated",
            "build":built,"capture":captured,"runtime_policy":startup,
            "framing":{"profile":framed.profile,"sha256":framed.sha256,"length":framed.length,"pid":framed.pid,
                       "call_count":len(framed.calls),"counts":dict(framed.counts),"exit_status":framed.exit_status}}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("package","version","source-revision","artifact","git-dir","toolchain","support-pins"):
        parser.add_argument("--"+name,required=True)
    args = parser.parse_args(argv)
    try:
        result = capture_installed_validator(**vars(args))
    except CaptureError as error:
        print(json.dumps({"schema":SCHEMA,"diagnostic_only":True,"eligibility":"not-evaluated",
                          "status":"unavailable-or-failed","reason":str(error)},sort_keys=True))
        return 1
    print(json.dumps(result,sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
