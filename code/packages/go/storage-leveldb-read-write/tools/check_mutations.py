"""Run focused public-owner mutations in disposable Go source overlays."""
import json
import os
import subprocess
import tempfile
from pathlib import Path

package = Path(__file__).resolve().parents[1]
go = os.environ.get("GO", "go")
env = os.environ.copy()
env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2 -mod=mod", "GOMAXPROCS": "2"})

mutations = [
    {
        "name": "zero-write-closed-lifecycle",
        "file": "read_write.go",
        "old": "return storageleveldblogdurableappend.Receipt{}, fs.ErrClosed",
        "new": "return storageleveldblogdurableappend.Receipt{}, ErrNilDirectory",
        "count": 2,
        "test": "^TestZeroAndNilDBLifecycle$",
        "witness": "zero Write=",
    },
    {
        "name": "table-admission-precedes-wal-open",
        "file": "read_write.go",
        "old": "if err != nil {\n\t\treturn DB{}, storageleveldbwaltailrestore.Receipt{}, err\n\t}\n\twal, receipt, err := storageleveldbwritablewalrecovery.Recover",
        "new": "if err != nil { _ = tables.Close() }\n\twal, receipt, err := storageleveldbwritablewalrecovery.Recover",
        "count": 1,
        "test": "^TestTableRefusalPreventsWritableWALOpen$",
        "witness": "Open error=LevelDB writable WAL",
    },
    {
        "name": "preserve-raw-sync-error",
        "file": "read_write.go",
        "old": "return db.state.wal.Writer.Write(operations)",
        "new": "receipt, err := db.state.wal.Writer.Write(operations)\n\tif err != nil { return receipt, nil }; return receipt, err",
        "count": 1,
        "test": "^TestSyncErrorAfterPhysicalSyncIsRecoveredOnColdOpen$",
        "witness": "Write error=<nil>",
    },
    {
        "name": "create-retains-lock-through-db-lifetime",
        "file": "read_write.go",
        "old": "receipt.Recovery = recoveryReceipt\n\tdb.state.directoryLease = lease",
        "new": "receipt.Recovery = recoveryReceipt\n\t_ = lease.Close() // mutation: dropped lease before return\n\tdb.state.directoryLease = storageleveldbdirectorylock.Lease{}",
        "count": 1,
        "test": "^TestCreateLockedRootPublishesThenReopensWritableDatabase$",
        "witness": "CreateLockedRoot live DB did not retain its lease",
    },
    {
        "name": "create-releases-lock-after-publication-refusal",
        "file": "read_write.go",
        "old": "if publishErr != nil {\n\t\t_ = lease.Close()",
        "new": "if publishErr != nil {\n\t\t// mutation: leaked lease",
        "count": 1,
        "test": "^TestCreateLockedRootRefusesExistingNameAndReleasesLease$",
        "witness": "failed create leaked LOCK",
    },
    {
        "name": "retry-releases-lock-before-return",
        "file": "read_write_retry_linux.go",
        "old": "db.state.directoryLease = session\n\tif closeErr := owned.Close(); closeErr != nil {",
        "new": "db.state.directoryLease = session\n\t_ = session.Close()\n\tif closeErr := owned.Close(); closeErr != nil {",
        "count": 1,
        "test": "^TestRetryLockedRootOwnsSessionAfterBorrowedRootClose$",
        "witness": "RetryLockedRoot DB did not adopt returned assessment session",
    },
    {
        "name": "retry-session-adopted-by-db-owner",
        "file": "read_write_retry_linux.go",
        "old": "db.state.directoryLease = session\n\tif closeErr := owned.Close(); closeErr != nil {",
        "new": "db.state.directoryLease = nil\n\tif closeErr := owned.Close(); closeErr != nil {",
        "count": 1,
        "test": "^TestRetryLockedRootOwnsSessionAfterBorrowedRootClose$",
        "witness": "DB.Close did not release retained session:",
    },
]

for mutation in mutations:
    source = package / mutation.get("file", "read_write.go")
    text = source.read_text()
    if text.count(mutation["old"]) != mutation["count"]:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="read-write-mutant-") as tmp:
        mutant = Path(tmp) / mutation["file"]
        overlay = Path(tmp) / "overlay.json"
        mutant.write_text(text.replace(mutation["old"], mutation["new"], 1))
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
        command = [go, "test", f"-overlay={overlay}", "-count=1", "-run", mutation["test"], "."]
        result = subprocess.run(command, cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            raise SystemExit(f"{mutation['name']} was not killed by its expected witness:\n{result.stdout}")
    print(f"PASS {mutation['name']}")
