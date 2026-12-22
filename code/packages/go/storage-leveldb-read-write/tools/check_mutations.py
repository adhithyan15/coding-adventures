"""Run focused public-owner mutations in disposable Go source overlays."""

import json
import os
import subprocess
import sys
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
        "GOFLAGS": "-p=2 -mod=mod",
        "GOMAXPROCS": "2",
    }
)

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
        "old": "if err != nil {\n\t\treturn DB{}, storageleveldbwaltailrestore.Receipt{}, err\n\t}\n\tvar wal storageleveldbwritablewalrecovery.Recovered",
        "new": "if err != nil { _ = tables.Close() }\n\tvar wal storageleveldbwritablewalrecovery.Recovered",
        "count": 1,
        "test": "^TestTableRefusalPreventsWritableWALOpen$",
        "witness": "Open error=LevelDB writable WAL",
    },
    {
        "name": "writable-open-does-not-bypass-wal-budget",
        "file": "read_write.go",
        "old": "wal, receipt, err = storageleveldbwritablewalrecovery.RecoverWithBudget(directory, discovery.Logs, discovery.Manifest.Snapshot.Counters.LastSequence, limits.WAL, open, *budget)",
        "new": "wal, receipt, err = storageleveldbwritablewalrecovery.Recover(directory, discovery.Logs, discovery.Manifest.Snapshot.Counters.LastSequence, limits.WAL, open)",
        "count": 1,
        "test": "^TestOpenWithWALBudgetSelectedCountAndTableOrdering$",
        "witness": "selected count refusal=",
    },
    {
        "name": "writable-open-forwards-active-byte-budget",
        "file": "read_write.go",
        "old": "wal, receipt, err = storageleveldbwritablewalrecovery.RecoverWithBudget(directory, discovery.Logs, discovery.Manifest.Snapshot.Counters.LastSequence, limits.WAL, open, *budget)",
        "new": "weakenedBudget := *budget\n\t\tweakenedBudget.MaxFileBytes = weakenedBudget.MaxTotalBytes\n\t\twal, receipt, err = storageleveldbwritablewalrecovery.RecoverWithBudget(directory, discovery.Logs, discovery.Manifest.Snapshot.Counters.LastSequence, limits.WAL, open, weakenedBudget)",
        "count": 1,
        "test": "^TestOpenWithWALBudgetActiveByteRefusalPrecedesRead$",
        "witness": "active byte refusal=",
    },
    {
        "name": "locked-budget-entry-point-forwards-budget",
        "file": "read_write.go",
        "old": "return openLockedRoot(root, limits, &budget)",
        "new": "return openLockedRoot(root, limits, nil)",
        "count": 1,
        "test": "^TestOpenLockedRootWithWALBudgetReleasesOnRefusalAndRetainsOnSuccess$",
        "witness": "locked refusal=",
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
        "file": "locked_create_receipt.go",
        "old": "receipt.DirectoryLease.Transferred = true",
        "new": "receipt.DirectoryLease.Transferred = false",
        "count": 1,
        "test": "^TestCreateLockedRootWithReceiptTransfersResourcesAndPreservesRotationRefusal$",
        "witness": "receipt=",
    },
    {
        "name": "create-releases-lock-after-publication-refusal",
        "file": "locked_create_receipt.go",
        "old": "if publishErr != nil {\n\t\tcloseLease()",
        "new": "if publishErr != nil {",
        "count": 1,
        "test": "^TestCreateLockedRootWithReceiptCleanupOrderingAndIdentity$",
        "witness": "cleanup errors=",
    },
    {
        "name": "retry-releases-lock-before-return",
        "file": "read_write_retry_linux.go",
        "old": "if closeErr := owned.Close(); closeErr != nil {",
        "new": "_ = session.Close()\n\tif closeErr := owned.Close(); closeErr != nil {",
        "count": 1,
        "test": "^TestRetryLockedRootOwnsSessionAfterBorrowedRootClose$",
        "witness": "RetryLockedRoot DB did not adopt returned assessment session",
    },
    {
        "name": "retry-session-adopted-by-db-owner",
        "file": "read_write_retry_linux.go",
        "old": "db.state.directoryLease = session",
        "new": "db.state.directoryLease = nil",
        "count": 1,
        "test": "^TestRetryLockedRootOwnsSessionAfterBorrowedRootClose$",
        "witness": "DB.Close did not release retained session:",
    },
]

mutations.extend(
    [
        {
            "name": "locked-open-forwards-directory-entry-cap",
            "file": "read_write.go",
            "old": "}, maxDirectoryEntries)",
            "new": "}, uint64(0))",
            "count": 1,
            "test": "^TestOpenLockedRootWithRecoveryBudgetCountsLockAndRetainsLease$",
            "witness": "exact cap=",
        },
        {
            "name": "rotation-cursor-includes-unbound-numeric-files",
            "file": "rotation.go",
            "old": "numbers = append(numbers, file.Number)",
            "new": "continue",
            "count": 1,
            "test": "^TestOpenSeedsRotationCursorFromSingleFullDirectoryListing$",
            "witness": "next file number=10, want 12",
        },
        {
            "name": "rotation-refuses-poisoned-writer-before-create",
            "file": "rotation.go",
            "old": "if _, err := state.wal.Writer.Write(nil); err != nil {\n\t\treturn RotationReceipt{}, err\n\t}",
            "new": "if false { return RotationReceipt{}, nil }",
            "count": 1,
            "test": "^TestRotateWALRejectsPoisonedWriterBeforeCreate$",
            "witness": "poisoned refusal",
        },
        {
            "name": "rotation-keeps-old-wal-in-read-order",
            "file": "read_write.go",
            "old": "if db.state.pending != nil {\n\t\tolderPoint, err := db.state.pending.Writer.Get(user)",
            "new": "if false {\n\t\tolderPoint, err := db.state.pending.Writer.Get(user)",
            "count": 1,
            "test": "^TestRotateWALKeepsOldAndNewDataVisibleAndColdRecoverable$",
            "witness": "old WAL read=",
        },
        {
            "name": "rotation-does-not-install-before-writer-attachment",
            "file": "rotation.go",
            "old": "device, ok := prepared.File.(preparedWriterDevice)",
            "new": "state.wal.ActiveLog.Number = prepared.Receipt.Candidate.ActiveWAL\n\tdevice, ok := prepared.File.(preparedWriterDevice)",
            "count": 1,
            "test": "^TestRotateWALKeepsOldWriterOnActivationRefusalAndReportsCleanup$",
            "witness": "failed activation changed live WAL state",
        },
        {
            "name": "rotation-blocks-while-immutable-wal-pending",
            "file": "rotation.go",
            "old": "if state.pending != nil {\n\t\treturn RotationReceipt{}, storageleveldbwalrotationplan.ErrImmutablePending\n\t}",
            "new": "if false {\n\t\treturn RotationReceipt{}, storageleveldbwalrotationplan.ErrImmutablePending\n\t}",
            "count": 1,
            "test": "^TestRotateWALKeepsOldAndNewDataVisibleAndColdRecoverable$",
            "witness": "second rotation error=",
        },
    ]
)

mutations.extend(
    [
        {
            "name": "cold-cleanup-admits-stale-manifest",
            "file": "wal_cleanup.go",
            "old": "if discovery.Manifest.Pointer.Name != manifest.Pointer.Name || discovery.Manifest.Pointer.Number != manifest.Pointer.Number || !sameManifestSnapshot(discovery.Manifest.Snapshot, manifest.Snapshot) {",
            "new": "if false {",
            "count": 1,
            "test": "^TestCleanupObsoleteWALsRefusesBusyPoisonedAndChangedViews$",
            "witness": "stale cleanup=",
        },
        {
            "name": "cold-cleanup-refuses-absent-newly-selected-number",
            "file": "wal_cleanup.go",
            "old": "if log.Number >= logNumber || log.Number == prevLogNumber {",
            "new": "if log.Number >= logNumber {",
            "count": 1,
            "test": "^TestCleanupRetryRefusesAbsentTargetSelectedByFreshCounters$",
            "witness": "absent newly selected target validation=",
        },
        {
            "name": "cold-cleanup-retains-pending-after-uncertain-sync",
            "file": "wal_cleanup.go",
            "old": "if err == nil && receipt.Stage == storageleveldbwalretirementexecute.StageDurable {",
            "new": "if true {",
            "count": 1,
            "test": "^TestCleanupObsoleteWALsRetriesLostDirectorySyncAfterAllNamesAbsent$",
            "witness": "retry=",
        },
    ]
)

selected = set(sys.argv[1:])
if selected:
    names = {mutation["name"] for mutation in mutations}
    unknown = selected - names
    if unknown:
        raise SystemExit(f"unknown mutation name(s): {', '.join(sorted(unknown))}")
    mutations = [mutation for mutation in mutations if mutation["name"] in selected]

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
            cwd=package,
            env=env,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if (
            result.returncode == 0
            or mutation["witness"] not in result.stdout
            or "build failed" in result.stdout
        ):
            raise SystemExit(
                f"{mutation['name']} was not killed by its expected witness:\n{result.stdout}"
            )
    print(f"PASS {mutation['name']}")
