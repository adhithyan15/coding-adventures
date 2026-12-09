"""Kill held-reader inode and session-lease regressions with named tests."""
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
        "name": "changed-inode-returns-entry-changed",
        "file": "assess_linux.go",
        "old": "return ErrEntryChanged",
        "new": "return nil",
        "test": "^TestVerifyIdentityDistinguishesChangedObject$",
        "witness": "changed identity error=<nil>, want ErrEntryChanged",
    },
    {
        "name": "session-retains-lock-through-shared-close",
        "file": "assess_linux.go",
        "old": "return &Session{state: &sessionState{",
        "new": "_ = lease.Close() // mutation: dropped retained session lease\n\treturn &Session{state: &sessionState{",
        "test": "^TestSessionRetainsLeaseAndDetachedSnapshotUntilClose$",
        "witness": "session lost LOCK between snapshots",
    },
]

for mutation in mutations:
    source = package / mutation["file"]
    original = source.read_text()
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor changed")
    with tempfile.TemporaryDirectory(prefix="bootstrap-assess-mutant-") as tmp:
        mutant, overlay = Path(tmp) / mutation["file"], Path(tmp) / "overlay.json"
        mutant.write_text(original.replace(mutation["old"], mutation["new"], 1))
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
        command = [go, "test", f"-overlay={overlay}", "-count=1", "-run", mutation["test"], "."]
        result = subprocess.run(command, cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            raise SystemExit(f"{mutation['name']} survived its witness:\n{result.stdout}")
    print(f"PASS {mutation['name']}")
