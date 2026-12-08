"""Run named behavioral controls for cold WAL retention classification."""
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
        "name": "keep-number-at-log-floor",
        "old": "file.Number >= input.LogNumber",
        "new": "file.Number > input.LogNumber",
        "test": "^TestComposeColdCleanupMatchesNativeWALRetentionPredicate$",
        "witness": "obsolete=",
    },
    {
        "name": "retain-zero-previous-log",
        "old": "file.Number == input.PrevLogNumber",
        "new": "file.Number == input.PrevLogNumber && input.PrevLogNumber != 0",
        "test": "^TestComposeColdCleanupRetainsZeroByNativePreviousRule$",
        "witness": "Compose=",
    },
    {
        "name": "preserve-distinct-obsolete-aliases",
        "old": "if _, duplicate := seen[name]; duplicate {\n\t\t\tcontinue\n\t\t}\n\t\tseen[name] = struct{}{}",
        "new": "numberAlias := string(rune(file.Number))\n\t\tif _, duplicate := seen[numberAlias]; duplicate {\n\t\t\tcontinue\n\t\t}\n\t\tseen[numberAlias] = struct{}{}",
        "test": "^TestComposeColdCleanupRefusesSelectedAliasesButPreservesObsoleteAliases$",
        "witness": "obsolete alias missing: 000004.log",
    },
]

source = package / "plan.go"
original = source.read_text()
for mutation in mutations:
    old = mutation["old"]
    if original.count(old) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="cold-wal-plan-mutant-") as tmp:
        mutant = Path(tmp) / "plan.go"
        overlay = Path(tmp) / "overlay.json"
        mutant.write_text(original.replace(old, mutation["new"], 1))
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
        command = [go, "test", f"-overlay={overlay}", "-count=1", "-run", mutation["test"], "."]
        result = subprocess.run(command, cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            raise SystemExit(f"{mutation['name']} survived its witness:\n{result.stdout}")
    print(f"PASS {mutation['name']}")
