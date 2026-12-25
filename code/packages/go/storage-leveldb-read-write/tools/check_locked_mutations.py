"""Run named opt-in directory-lease lifecycle mutations in source overlays."""

import json
import os
import subprocess
import tempfile
from pathlib import Path

package = Path(__file__).resolve().parents[1]
go = os.environ.get("GO", "go")
env = os.environ.copy()
env.update(
    {
        "GOWORK": "off",
        "GOTOOLCHAIN": "local",
        "GOPROXY": "off",
        "GOFLAGS": "-p=2 -mod=readonly",
        "GOMAXPROCS": "2",
    }
)

mutations = [
    {
        "name": "lock-before-manifest-discovery",
        "old": "func openLockedRootWithDiscovery(root *os.Root, open func() (DB, storageleveldbwaltailrestore.Receipt, error)) (DB, storageleveldbwaltailrestore.Receipt, error) {\n\tdb, receipt, err := openLockedRootWithDiscoveryReceipt(root, open, productionLockedOpenLifecycle())",
        "new": "func openLockedRootWithDiscovery(root *os.Root, open func() (DB, storageleveldbwaltailrestore.Receipt, error)) (DB, storageleveldbwaltailrestore.Receipt, error) {\n\tif _, _, err := open(); err != nil { return DB{}, storageleveldbwaltailrestore.Receipt{}, err }\n\tdb, receipt, err := openLockedRootWithDiscoveryReceipt(root, open, productionLockedOpenLifecycle())",
        "test": "^TestLockContentionPrecedesMalformedCurrent$",
        "witness": "contended malformed open error=",
    },
    {
        "name": "lease-attached-to-successful-owner",
        "old": "receipt.DirectoryLease.Transferred = true\n\treceipt.RotationAdapter.Transferred = rotationDir != nil",
        "new": "receipt.DirectoryLease.Transferred = false\n\treceipt.RotationAdapter.Transferred = rotationDir != nil",
        "test": "^TestLockedOpenReceiptTransfersResourcesToDBClose$",
        "witness": "lease was not transferred",
    },
    {
        "name": "failed-open-releases-lease",
        "old": "receipt.DirectoryLease.CloseError = lease.Close()",
        "new": "receipt.DirectoryLease.CloseError = nil",
        "test": "^TestLockedOpenReceiptPreservesPrimaryWALAndCleanupErrors$",
        "witness": "callback order=",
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
        "old": "return &ExistingDirectoryEntryError{Name: name}",
        "new": "return nil",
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
        command = [
            go,
            "test",
            f"-overlay={overlay}",
            "-count=1",
            "-run",
            mutation["test"],
            ".",
        ]
        result = subprocess.run(
            command,
            check=False,
            cwd=package,
            env=env,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        if (
            result.returncode == 0
            or mutation["witness"] not in result.stdout
            or "build failed" in result.stdout
        ):
            raise SystemExit(
                f"{mutation['name']} survived its witness:\n{result.stdout}"
            )
    print(f"PASS {mutation['name']}")
