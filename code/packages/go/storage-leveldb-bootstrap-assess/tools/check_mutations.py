"""Kill a stage-order false admission with its maintained raw witness."""
import json
import os
import subprocess
import tempfile
from pathlib import Path

package = Path(__file__).resolve().parents[1]
source = package / "assess.go"
original = source.read_text()
old = "return snapshot.Manifest.Present && snapshot.WAL.Present && bytes.Equal(snapshot.Manifest.Data, plan.Manifest) && len(snapshot.WAL.Data) == 0"
new = "return snapshot.Manifest.Present && snapshot.WAL.Present && prefixOf(snapshot.Manifest.Data, plan.Manifest) && len(snapshot.WAL.Data) == 0"
if original.count(old) != 1:
    raise SystemExit("canonical data-file anchor changed")

go = os.environ.get("GO", "go")
env = os.environ.copy()
env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2 -mod=readonly", "GOMAXPROCS": "2"})
with tempfile.TemporaryDirectory(prefix="bootstrap-assess-mutant-") as tmp:
    mutant, overlay = Path(tmp) / "assess.go", Path(tmp) / "overlay.json"
    mutant.write_text(original.replace(old, new, 1))
    overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
    command = [go, "test", f"-overlay={overlay}", "-count=1", "-run", "^TestAssessRejectsUnorderedOrNoncanonicalEvidence$", "."]
    result = subprocess.run(command, cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if result.returncode == 0 or "want projection Unrecognized" not in result.stdout or "build failed" in result.stdout:
        raise SystemExit(f"stage-order mutant survived its partial-manifest-with-WAL witness:\n{result.stdout}")

print("PASS create-rejects-partial-manifest-with-WAL")
