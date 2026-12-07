"""Kill a POSIX-lock regression that loses descriptor-scoped ownership."""
import json
import os
import subprocess
import tempfile
from pathlib import Path

package = Path(__file__).resolve().parents[1]
source = package / "lock_linux.go"
text = source.read_text()
old, new = "const fOFDSetLK = 37", "const fOFDSetLK = 6"
if text.count(old) != 1:
    raise SystemExit("OFD command anchor changed")
env = os.environ.copy()
env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2", "GOMAXPROCS": "2"})
test = "^TestAcquireContentionCopyCloseAndReuse$"
with tempfile.TemporaryDirectory(prefix="directory-lock-mutant-") as tmp:
    mutant, overlay = Path(tmp) / "lock_linux.go", Path(tmp) / "overlay.json"
    mutant.write_text(text.replace(old, new, 1))
    overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
    baseline = subprocess.run([os.environ.get("GO", "go"), "test", "-count=1", "-run", test, "."], cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if baseline.returncode:
        raise SystemExit("baseline failed:\n" + baseline.stdout)
    result = subprocess.run([os.environ.get("GO", "go"), "test", f"-overlay={overlay}", "-count=1", "-run", test, "."], cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if result.returncode == 0 or "unexpectedly succeeded while lock was held" not in result.stdout or "build failed" in result.stdout:
        raise SystemExit("POSIX-lock mutation survived its behavioral witness:\n" + result.stdout)
print("PASS descriptor-scoped-kernel-lock")
