"""Cold stdlib/socket-denied replay from a fresh private ZIP extraction."""

import hashlib
import json
import subprocess
import zipfile
from pathlib import Path, PurePosixPath

WORK = Path("/workspace/medical-extractor-design")
kit = WORK / "source-million-reader-and-replay-v1.zip"
root = WORK / "source-million-extracted-validation-v1"
root.mkdir(mode=0o700)
with zipfile.ZipFile(kit) as archive:
    if sum(i.file_size for i in archive.infolist()) > 256 * 1024 * 1024:
        raise RuntimeError("archive extraction budget exceeded")
    names = archive.namelist()
    if len(names) != len(set(names)):
        raise RuntimeError("duplicate archive names")
    for name in names:
        path = PurePosixPath(name)
        if path.is_absolute() or ".." in path.parts or "\\" in name:
            raise RuntimeError("unexpected owned archive name")
    archive.extractall(root)
summary_raw = (root / "results/summary.json").read_bytes()
summary = json.loads(summary_raw)
for name, identity in summary["packaged_runtime"].items():
    if hashlib.sha256((root / "runtime" / name).read_bytes()).hexdigest() != identity:
        raise RuntimeError("extracted runtime differs from frozen identity")
binaries = Path("/workspace/coding-adventures/code/packages/rust/target/debug")
command = [
    "/usr/bin/python3",
    str(root / "runtime/offline.py"),
    "/usr/bin/python3",
    "-m",
    "mycin_session.app",
    "--cli",
    str(binaries / "adj-lang-cli"),
    "--verify",
    str(binaries / "adj-verify"),
    "replay",
    str(root / "results/conflicting_results"),
]
result = subprocess.run(command, cwd=root / "runtime", capture_output=True, timeout=300)
with kit.open("rb") as stream:
    identity = hashlib.file_digest(stream, "sha256").hexdigest()
report = {
    "archive_sha256": identity,
    "archive_bytes": kit.stat().st_size,
    "producer_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
    "captured_summary_sha256": hashlib.sha256(summary_raw).hexdigest(),
    "exit_code": result.returncode,
    "stdout": result.stdout.decode(),
    "stderr": result.stderr.decode(),
    "runtime_pins_verified": len(summary["packaged_runtime"]),
    "clinical_validation": False,
}
(root / "validation.json").write_text(json.dumps(report, indent=2))
if result.returncode != 0:
    raise RuntimeError("extracted cold replay failed; inspect captured validation")
replay = json.loads(result.stdout)
if replay["model_calls"] or replay["neural_runtime_loaded"] or not replay["replayed"]:
    raise RuntimeError("cold replay unexpectedly used a neural runtime")
print(json.dumps(report), flush=True)
