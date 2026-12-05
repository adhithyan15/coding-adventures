"""Kill a changed-inode identity assertion with its maintained witness."""
import json
import os
import subprocess
import tempfile
from pathlib import Path

package = Path(__file__).resolve().parents[1]
source = package / "assess_linux.go"
original = source.read_text()
old = "return ErrEntryChanged"
new = "return nil"
if original.count(old) != 1:
    raise SystemExit("entry identity error anchor changed")

go = os.environ.get("GO", "go")
env = os.environ.copy()
env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2 -mod=readonly", "GOMAXPROCS": "2"})
with tempfile.TemporaryDirectory(prefix="bootstrap-linux-assess-mutant-") as tmp:
    mutant, overlay = Path(tmp) / "assess_linux.go", Path(tmp) / "overlay.json"
    mutant.write_text(original.replace(old, new, 1))
    overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
    command = [go, "test", f"-overlay={overlay}", "-count=1", "-run", "^TestVerifyIdentityDistinguishesChangedObject$", "."]
    result = subprocess.run(command, cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if result.returncode == 0 or "changed identity error=<nil>, want ErrEntryChanged" not in result.stdout or "build failed" in result.stdout:
        raise SystemExit(f"identity mutant survived its assertion witness:\n{result.stdout}")

print("PASS changed-inode-returns-entry-changed")
