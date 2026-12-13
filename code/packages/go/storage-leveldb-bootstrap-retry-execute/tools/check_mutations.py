"""Kill raw-error precedence and uncertain-publication receipt regressions."""
import json
import os
import subprocess
import tempfile
from pathlib import Path

package = Path(__file__).resolve().parents[1]
go = os.environ.get("GO", "go")
env = os.environ.copy()
env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2 -mod=readonly", "GOMAXPROCS": "2"})

mutations = [
    {
        "name": "preserve-first-operation-error-over-cleanup-close",
        "old": "receipt.CleanupCloseError = firstError(actionCleanupErr, closeHeld(held))\n\t\t\treturn receipt, err",
        "new": "receipt.CleanupCloseError = firstError(actionCleanupErr, closeHeld(held))\n\t\t\tif receipt.CleanupCloseError != nil { return receipt, receipt.CleanupCloseError }\n\t\t\treturn receipt, err",
        "test": "^TestApplyReturnsRawCallbackAndCloseErrors$",
        "witness": "error=close cleanup error",
    },
    {
        "name": "report-uncertain-current-publication",
        "old": "if action.Kind == storageleveldbbootstrapretryplan.OperationPublishNoReplace {\n\t\t\treceipt.CurrentMayBeVisible = true\n\t\t}",
        "new": "if action.Kind == storageleveldbbootstrapretryplan.OperationPublishNoReplace {\n\t\t\treceipt.CurrentMayBeVisible = false\n\t\t}",
        "test": "^TestApplyReportsUncertainNoReplacePublication$",
        "witness": "incorrect uncertain publication receipt",
    },
]

source = package / "execute.go"
original = source.read_text()
for mutation in mutations:
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor changed")
    with tempfile.TemporaryDirectory(prefix="bootstrap-retry-execute-mutant-") as tmp:
        mutant = Path(tmp) / "execute.go"
        overlay = Path(tmp) / "overlay.json"
        mutant.write_text(original.replace(mutation["old"], mutation["new"], 1))
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
        command = [go, "test", f"-overlay={overlay}", "-count=1", "-run", mutation["test"], "."]
        result = subprocess.run(command, cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            raise SystemExit(f"{mutation['name']} survived its witness:\n{result.stdout}")
    print(f"PASS {mutation['name']}")
