"""Kill an offset regression with the maintained staging-prefix witness."""
import json
import os
import subprocess
import tempfile
from pathlib import Path

package = Path(__file__).resolve().parents[1]
source = package / "plan.go"
original = source.read_text()
old = "appendWrite(storageleveldbbootstrappublish.CurrentTempName, len(prefix), bootstrap.Current[len(prefix):])"
new = "appendWrite(storageleveldbbootstrappublish.CurrentTempName, 0, bootstrap.Current[len(prefix):])"
if original.count(old) != 1:
    raise SystemExit("CURRENT suffix offset anchor changed")

go = os.environ.get("GO", "go")
env = os.environ.copy()
env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2 -mod=readonly", "GOMAXPROCS": "2"})
with tempfile.TemporaryDirectory(prefix="bootstrap-retry-plan-mutant-") as tmp:
    mutant, overlay = Path(tmp) / "plan.go", Path(tmp) / "overlay.json"
    mutant.write_text(original.replace(old, new, 1))
    overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
    command = [go, "test", f"-overlay={overlay}", "-count=1", "-run", "^TestComposeCurrentTempWritesOnlySuffixAndOmitsEmptySuffix$", "."]
    result = subprocess.run(command, cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if result.returncode == 0 or "temp prefix offset=" not in result.stdout or "build failed" in result.stdout:
        raise SystemExit(f"suffix-offset mutant survived its witness:\n{result.stdout}")

print("PASS retry-preserves-current-temp-prefix-offset")
