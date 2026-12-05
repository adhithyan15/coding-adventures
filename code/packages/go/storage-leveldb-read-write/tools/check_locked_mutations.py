"""Run named opt-in directory-lease lifecycle mutations in source overlays."""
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
        "name": "lock-before-manifest-discovery",
        "old": "lease, err := storageleveldbdirectorylock.Acquire(root)",
        "new": "if _, _, err := OpenRoot(root, limits); err != nil { return DB{}, storageleveldbwaltailrestore.Receipt{}, err }\n\tlease, err := storageleveldbdirectorylock.Acquire(root)",
        "test": "^TestLockContentionPrecedesMalformedCurrent$",
        "witness": "contended malformed open error=",
    },
    {
        "name": "lease-attached-to-successful-owner",
        "old": "db.state.directoryLease = lease",
        "new": "_ = lease",
        "test": "^TestOpenLockedRootOwnsLeaseAcrossRootCloseAndReopen$",
        "witness": "lease not released after DB close:",
    },
    {
        "name": "failed-open-releases-lease",
        "old": "_ = lease.Close()\n\t\treturn DB{}, receipt, err",
        "new": "_ = DB{}.Close()\n\t\treturn DB{}, receipt, err",
        "test": "^TestFailedLockedOpenReleasesLease$",
        "witness": "failed OpenLockedRoot leaked lock:",
    },
    {
        "name": "close-releases-lease-after-wal-error",
        "old": "if err := state.directoryLease.Close(); state.closeErr == nil {\n\t\t\tstate.closeErr = err\n\t\t}",
        "new": "if false { state.closeErr = nil }",
        "test": "^TestCloseReleasesDirectoryLeaseAfterWALCloseError$",
        "witness": "lease retained after WAL close refusal:",
    },
]

source = package / "read_write.go"
original = source.read_text()
for mutation in mutations:
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor changed")
    with tempfile.TemporaryDirectory(prefix="locked-owner-mutant-") as tmp:
        mutant, overlay = Path(tmp) / "read_write.go", Path(tmp) / "overlay.json"
        mutant.write_text(original.replace(mutation["old"], mutation["new"], 1))
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
        command = [go, "test", f"-overlay={overlay}", "-count=1", "-run", mutation["test"], "."]
        result = subprocess.run(command, cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            raise SystemExit(f"{mutation['name']} survived its witness:\n{result.stdout}")
    print(f"PASS {mutation['name']}")
