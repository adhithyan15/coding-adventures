"""Kill barrier, publication receipt, and short-write regressions."""
import json
import os
import subprocess
import tempfile
from pathlib import Path

package = Path(__file__).resolve().parents[1]
source = package / "publish.go"
original = source.read_text()
go = os.environ.get("GO", "go")
env = os.environ.copy()
env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2 -mod=readonly", "GOMAXPROCS": "2"})
mutations = [
    ("durable-data-before-current", "if err := directory.Sync(); err != nil {", "if err := error(nil); err != nil {", "^TestPublishOrdersDurabilityBeforeAtomicCurrent$", "effects="),
    ("publish-error-may-be-visible", "receipt.CurrentMayBeVisible = true", "receipt.CurrentMayBeVisible = false", "^TestPublishErrorMayFollowAtomicRename$", "receipt/error="),
    ("exact-write-rejects-short-count", "if err := storageexactwriteat.Write(file, data, 0); err != nil {\n\t\treceipt.fail(currentPhase.effect)\n\t\treturn err\n\t}\n\treceipt.Stage = currentPhase.stage\n\treturn nil", "_ = storageexactwriteat.Write(file, data, 0)\n\treceipt.Stage = currentPhase.stage\n\treturn nil", "^TestShortWriteIsExact$", "short write error="),
]

for name, old, new, test, witness in mutations:
    if original.count(old) < 1:
        raise SystemExit(f"{name}: source anchor changed")
    with tempfile.TemporaryDirectory(prefix="bootstrap-publish-mutant-") as tmp:
        mutant, overlay = Path(tmp) / "publish.go", Path(tmp) / "overlay.json"
        mutant.write_text(original.replace(old, new, 1))
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
        baseline = subprocess.run([go, "test", "-mod=readonly", "-count=1", "-run", test, "."], cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if baseline.returncode:
            raise SystemExit(f"{name} baseline failed:\n{baseline.stdout}")
        result = subprocess.run([go, "test", "-mod=readonly", f"-overlay={overlay}", "-count=1", "-run", test, "."], cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if result.returncode == 0 or witness not in result.stdout or "build failed" in result.stdout:
            raise SystemExit(f"{name} survived its witness:\n{result.stdout}")
    print(f"PASS {name}")
