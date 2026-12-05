"""Run bounded behavioral controls for public WAL flush ordering."""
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
        "name": "include-older-wal-runs-in-seal",
        "file": "flush.go",
        "old": "olderWAL := state.older.WAL",
        "new": "olderWAL := storageleveldbwalcatalogrecovery.Recovered{}",
        "test": "^TestFlushSealsOlderRecoveredWALAndPendingWALTogether$",
        "witness": "multi-WAL Flush=",
    },
    {
        "name": "install-table-after-manifest-ack",
        "file": "flush.go",
        "old": "if built.HasTable {\n\t\tif err = state.tables.Install(candidate); err != nil {",
        "new": "if false && built.HasTable {\n\t\tif err = state.tables.Install(candidate); err != nil {",
        "test": "^TestLockedFlushPublishesCompleteTableAndKeepsActiveWrites$",
        "witness": "Get(\"keep\")",
    },
    {
        "name": "close-waits-for-registered-flush",
        "file": "read_write.go",
        "old": "if done != nil {\n\t\t\t<-done\n\t\t}",
        "new": "if false && done != nil {\n\t\t\t<-done\n\t\t}",
        "test": "^TestCloseWaitsForBlockedTableSyncAndFlushKeepsOldView$",
        "witness": "Close returned before blocked sync release:",
    },
    {
        "name": "retirement-follows-installed-flush",
        "file": "flush.go",
        "old": "storageleveldbwalretirementexecute.Execute(retirementInput, state.rotationDir)",
        "new": "storageleveldbwalretirementexecute.Execute(retirementInput, nil)",
        "test": "^TestLockedFlushPublishesCompleteTableAndKeepsActiveWrites$",
        "witness": "first retirement=",
    },
    {
        "name": "retirement-revalidates-current-selection",
        "file": "retirement.go",
        "old": "if len(selected) != 0 {",
        "new": "if false && len(selected) != 0 {",
        "test": "^TestRetirementTicketRevalidatesManifestAndWriterSlots$",
        "witness": "stale ticket=",
    },
    {
        "name": "durable-retirement-consumes-copied-ticket",
        "file": "retirement.go",
        "old": "ticket.ticket.done = true",
        "new": "ticket.ticket.done = false",
        "test": "^TestRetirementTicketIsOwnerBoundRetryableAndCopySafe$",
        "witness": "completed alias retry=",
    },
]
for mutation in mutations:
    source = package / mutation["file"]
    original = source.read_text()
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor changed")
    with tempfile.TemporaryDirectory(prefix="flush-owner-mutant-") as tmp:
        mutant = Path(tmp) / mutation["file"]
        overlay = Path(tmp) / "overlay.json"
        mutant.write_text(original.replace(mutation["old"], mutation["new"], 1))
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
        command = [go, "test", f"-overlay={overlay}", "-count=1", "-run", mutation["test"], "."]
        result = subprocess.run(command, cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            raise SystemExit(f"{mutation['name']} survived its witness:\n{result.stdout}")
    print(f"PASS {mutation['name']}")
