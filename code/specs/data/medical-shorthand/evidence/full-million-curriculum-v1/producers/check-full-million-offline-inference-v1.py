"""Owned application: fresh model-to-ADJ execution with socket syscalls denied.

The pre-existing bacteremia development note is fixed infrastructure input, not
a new accuracy benchmark. This observes the complete local inference path. The
separate stdlib replay observes that the saved computation needs no neural code.
No source, trained asset or existing case is modified.
"""

import argparse
import hashlib
import json
import os
import subprocess
import sys
import time
import zipfile
from pathlib import Path, PurePosixPath

WORK = Path("/workspace/medical-extractor-design")
BASE = Path("/workspace/coding-adventures/code/specs/data/medical-shorthand")
ROOT = WORK / "full-million-cold-inference-v1"
SELF = Path(__file__).read_bytes()
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--after-pid", type=int, required=True)
arguments = parser.parse_args()
if arguments.after_pid <= 1:
    raise RuntimeError("invalid bound packager process")
EXPECTED_PACKAGER = "3f5f2807e6e8a8df49f383bcd5b77b96637bc73e39f4ddf3107f2ccd6f787cd4"
EXPECTED_REPLAY = "1a72a8cfd7dea7b2fba16fe19c58f4416db92a5eb030bae3eb709b27ad00866b"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def raw(path):
    if path.is_symlink() or any(p.is_symlink() for p in path.parents) or not path.is_file():
        raise RuntimeError("input is not an owned regular file")
    with path.open("rb") as stream:
        data = stream.read(32 * 1024 * 1024 + 1)
    if len(data) > 32 * 1024 * 1024:
        raise RuntimeError("bounded input exceeded")
    return data


def file_hash(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def publish(name, data):
    p = PurePosixPath(name)
    if p.is_absolute() or ".." in p.parts or "\\" in name:
        raise RuntimeError("unsafe owned publication path")
    path = ROOT / name
    path.parent.mkdir(parents=True, mode=0o700, exist_ok=True)
    if any(p.is_symlink() for p in path.parents):
        raise RuntimeError("owned output parent link rejected")
    with path.open("xb") as stream:
        stream.write(data)


while Path(f"/proc/{arguments.after_pid}").exists():
    time.sleep(15)
kit_record_raw = raw(WORK / "full-million-training-kit-v1.json")
kit_record = json.loads(kit_record_raw)
kit = WORK / "full-million-cpu-training-kit-v1.zip"
if (kit_record["producer_sha256"] != EXPECTED_PACKAGER or kit.is_symlink()
        or file_hash(kit) != kit_record["sha256"]):
    raise RuntimeError("completed kit identity differs")
ROOT.mkdir(mode=0o700)
with zipfile.ZipFile(kit) as z:
    if len(z.namelist()) != len(set(z.namelist())):
        raise RuntimeError("duplicate kit member")
    summary_raw = z.read("results/summary.json")
    summary = json.loads(summary_raw)
    if summary["postprocessor_sha256"] != EXPECTED_REPLAY:
        raise RuntimeError("unexpected replay producer")
    report_raw = z.read("training/report.json")
    report = json.loads(report_raw)
    if report["stage"] != "complete" or digest(report_raw) != summary["training_report_sha256"]:
        raise RuntimeError("training report differs")
    runtime = {}
    clinical = {}
    for name, identity in summary["packaged_runtime"].items():
        data = z.read("runtime/" + name)
        if digest(data) != identity:
            raise RuntimeError("frozen runtime identity differs")
        publish("runtime/" + name, data)
        runtime[name] = data
    for name, identity in summary["clinical_source_pins"].items():
        data = z.read("clinical-assets/" + name)
        if digest(data) != identity:
            raise RuntimeError("clinical source identity differs")
        publish("clinical-assets/" + name, data)
        clinical[name] = data
    for name, key in (("manifest.json", "manifest_sha256"), ("weights.npz", "weights_sha256")):
        data = z.read("reader/" + name)
        if digest(data) != report["evaluated_reader"][key]:
            raise RuntimeError("offline reader differs from evaluated selection")
        publish("reader/" + name, data)
note = b"adult; urinary source; no neutropenia"
publish("note.txt", note)
binaries = BASE.parents[2] / "packages/rust/target/debug"
cli, verify = binaries / "adj-lang-cli", binaries / "adj-verify"
if {"cli": file_hash(cli), "verify": file_hash(verify)} != summary["native_binaries"]:
    raise RuntimeError("offline native epoch differs")
# Run the public application API from a fresh child. -c keeps its import root at
# the selected frozen cwd; no module globals or import paths are monkey-patched.
child_source = b'''import json,sys
from pathlib import Path
from runtime import Native
from mycin_session.app import create
r=create(Path(sys.argv[1]),Path(sys.argv[2]),Path(sys.argv[3]),
         Native(Path(sys.argv[5]),Path(sys.argv[6])),clinical_root=Path(sys.argv[4]),
         domain_name="bacteremia",catalog_path=Path("source_synth/catalog.json"),reader_mode="single_pass")
print(json.dumps({"reader":r["reader"],"new_model_calls":r["new_model_calls"],
                  "clinical_validation":False,"numpy_loaded":"numpy" in sys.modules,
                  "jax_loaded":any(n=="jax" or n.startswith("jax.") for n in sys.modules)}))
'''
publish("child-create.py", child_source)
python_binary = Path(sys.executable).resolve(strict=True)
python_identity = file_hash(python_binary)
environment = {"PATH": os.defpath, "LANG": "C.UTF-8", "LC_ALL": "C.UTF-8", "OPENBLAS_NUM_THREADS": "1"}
command = [sys.executable, str(ROOT / "runtime/offline.py"), sys.executable, "-c", child_source.decode(),
           str(ROOT / "note.txt"), str(ROOT / "case"), str(ROOT / "reader"), str(ROOT / "clinical-assets"),
           str(cli), str(verify)]
completed = subprocess.run(command, cwd=ROOT / "runtime", env=environment, capture_output=True, timeout=300)
publish("create.stdout", completed.stdout)
publish("create.stderr", completed.stderr)
if completed.returncode:
    raise RuntimeError("socket-denied fresh inference failed; inspect captured stderr")
created = json.loads(completed.stdout)
if (created["reader"] != summary["reader"] or created["new_model_calls"] != 1
        or not created["numpy_loaded"] or created["jax_loaded"]):
    raise RuntimeError("fresh inference did not execute the expected local NumPy reader")
command = ["/usr/bin/python3", str(ROOT / "runtime/offline.py"), "/usr/bin/python3", "-m", "mycin_session.app",
           "--cli", str(cli), "--verify", str(verify), "replay", str(ROOT / "case")]
completed = subprocess.run(command, cwd=ROOT / "runtime", env=environment, capture_output=True, timeout=300)
publish("replay.stdout", completed.stdout)
publish("replay.stderr", completed.stderr)
if completed.returncode:
    raise RuntimeError("socket-denied stdlib replay failed; inspect captured stderr")
replay = json.loads(completed.stdout)
if replay["model_calls"] or replay["neural_runtime_loaded"] or not replay["replayed"]:
    raise RuntimeError("stdlib replay unexpectedly used neural inference")
if (Path(__file__).read_bytes() != SELF or file_hash(kit) != kit_record["sha256"]
        or raw(WORK / "full-million-training-kit-v1.json") != kit_record_raw):
    raise RuntimeError("offline proof inputs changed")
for folder, snapshot in (("runtime", runtime), ("clinical-assets", clinical)):
    for name, data in snapshot.items():
        if raw(ROOT / folder / name) != data:
            raise RuntimeError("frozen runtime or clinical source changed")
if file_hash(python_binary) != python_identity:
    raise RuntimeError("selected inference interpreter changed")
result = {"producer_sha256": digest(SELF), "child_source_sha256": digest(child_source),
          "python_executable_sha256": python_identity, "python_version": sys.version,
          "training_report_sha256": digest(report_raw), "training_kit_sha256": kit_record["sha256"],
          "note_sha256": digest(note), "runtime_pins_verified": len(runtime),
          "cold_create": created, "cold_stdlib_replay": replay, "native_binaries": summary["native_binaries"],
          "clinical_validation": False,
          "scope": "fixed development note; fresh extraction and native ADJ under Linux socket-denial filter, then stdlib replay; no accuracy benchmark or full OS confinement claim"}
publish("report.json", json.dumps(result, sort_keys=True, indent=2).encode())
print(json.dumps(result), flush=True)
