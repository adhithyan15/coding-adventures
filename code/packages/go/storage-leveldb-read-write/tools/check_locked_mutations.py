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
        "old": "func OpenLockedRoot(root *os.Root, limits storageleveldbdirectoryrecovery.Limits) (DB, storageleveldbwaltailrestore.Receipt, error) {\n\tlease, err := storageleveldbdirectorylock.Acquire(root)",
        "new": "func OpenLockedRoot(root *os.Root, limits storageleveldbdirectoryrecovery.Limits) (DB, storageleveldbwaltailrestore.Receipt, error) {\n\tif _, _, err := OpenRoot(root, limits); err != nil { return DB{}, storageleveldbwaltailrestore.Receipt{}, err }\n\tlease, err := storageleveldbdirectorylock.Acquire(root)",
        "test": "^TestLockContentionPrecedesMalformedCurrent$",
        "witness": "contended malformed open error=",
    },
    {
        "name": "lease-attached-to-successful-owner",
        "old": "db, receipt, err := OpenRoot(root, limits)\n\tif err != nil {\n\t\tif rotationDir != nil {\n\t\t\t_ = rotationDir.Close()\n\t\t}\n\t\t_ = lease.Close()\n\t\treturn DB{}, receipt, err\n\t}\n\tdb.state.directoryLease = lease\n\tdb.state.rotationDir = rotationDir\n\tdb.state.rotationErr = rotationErr",
        "new": "db, receipt, err := OpenRoot(root, limits)\n\tif err != nil {\n\t\tif rotationDir != nil {\n\t\t\t_ = rotationDir.Close()\n\t\t}\n\t\t_ = lease.Close()\n\t\treturn DB{}, receipt, err\n\t}\n\tdb.state.directoryLease = nil\n\tdb.state.rotationDir = rotationDir\n\tdb.state.rotationErr = rotationErr",
        "test": "^TestOpenLockedRootOwnsLeaseAcrossRootCloseAndReopen$",
        "witness": "lease not released after DB close:",
    },
    {
        "name": "failed-open-releases-lease",
        "old": "db, receipt, err := OpenRoot(root, limits)\n\tif err != nil {\n\t\tif rotationDir != nil {\n\t\t\t_ = rotationDir.Close()\n\t\t}\n\t\t_ = lease.Close()\n\t\treturn DB{}, receipt, err\n\t}",
        "new": "db, receipt, err := OpenRoot(root, limits)\n\tif err != nil {\n\t\tif rotationDir != nil {\n\t\t\t_ = rotationDir.Close()\n\t\t}\n\t\treturn DB{}, receipt, err\n\t}",
        "test": "^TestFailedLockedOpenReleasesLease$",
        "witness": "failed OpenLockedRoot leaked lock:",
    },
    {
        "name": "close-releases-lease-after-wal-error",
        "old": "if state.directoryLease != nil {",
        "new": "if false {",
        "test": "^TestCloseReleasesDirectoryLeaseAfterWALCloseError$",
        "witness": "lease retained after WAL close refusal:",
    },
    {
        "name": "create-rejects-orphan-files",
        "old": "return &ExistingDirectoryEntryError{Name: entry.Name()}",
        "new": "continue",
        "test": "^TestCreateLockedRootRefusesValidOrphanWALWithoutEffects$",
        "witness": "orphan refusal returned state/receipt:",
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
