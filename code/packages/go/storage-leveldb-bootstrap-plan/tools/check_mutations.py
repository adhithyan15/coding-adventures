"""Run focused wire-shape and lower-error mutations in source overlays."""
import json
import os
import subprocess
import tempfile
from pathlib import Path

package = Path(__file__).resolve().parents[1]
source = package / "plan.go"
original = source.read_text()
go = os.environ.get("GO", "go")
env = os.environ.copy()
env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2 -mod=readonly", "GOMAXPROCS": "2"})
mutations = [
    ("canonical-bootstrap-wire", "Value: 2},", "Value: 4},", "^TestComposeMatchesLevelDB123BootstrapBytes$", "manifest="),
    ("preserve-first-version-edit-error", "payload, err := storageleveldbversionedit.Encode(edit, maxManifestRecordBytes, maxFieldBytes)\n\tif err != nil {\n\t\treturn Plan{}, err", "payload, err := storageleveldbversionedit.Encode(edit, maxManifestRecordBytes, maxFieldBytes)\n\tif err != nil {\n\t\treturn Plan{}, nil", "^TestComposePreservesVersionEditErrorsExactly$", "want exact"),
]

for name, old, new, test, witness in mutations:
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor changed")
    with tempfile.TemporaryDirectory(prefix="bootstrap-plan-mutant-") as tmp:
        mutant, overlay = Path(tmp) / "plan.go", Path(tmp) / "overlay.json"
        mutant.write_text(original.replace(old, new, 1))
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
        baseline = subprocess.run([go, "test", "-count=1", "-run", test, "."], cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if baseline.returncode:
            raise SystemExit(f"{name} baseline failed:\n{baseline.stdout}")
        result = subprocess.run([go, "test", f"-overlay={overlay}", "-count=1", "-run", test, "."], cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if result.returncode == 0 or witness not in result.stdout or "build failed" in result.stdout:
            raise SystemExit(f"{name} survived its witness:\n{result.stdout}")
    print(f"PASS {name}")
