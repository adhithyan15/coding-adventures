# DB22zzgu — Select portable locked-create inventory mutation witnesses on Windows

1. **Observed failure.** Repair the Windows validation recipe for the existing bounded locked-create freshness inventory in storage-leveldb-read-write. On PR #22500 head 0e83a8fafa2a9df597449a884d86ef6b424c5310, Windows job 157456664323 in run 50998285073 failed at the budgeted-api-uses-bounded-freshness control with “expected inventory witness missing”. The package unit command succeeded first. The API-selection and create-pipeline mutations both choose TestCreateLockedRootWithDirectoryBudgetReceiptCountsLockAndStopsBeforeBootstrap, which skips unless runtime.GOOS == "linux"; these two controls cannot witness a mutation on native Windows. The production package and its Go dependency files are not the failure source.

2. **Recipe contract.** Keep the complete four-control inventory mutation run in Linux BUILD:

   ```sh
   python3 tools/check_locked_create_inventory_mutations.py
   ```

   In BUILD_windows, select only the portable controls:

   ```sh
   python3 tools/check_locked_create_inventory_mutations.py collector-receives-the-caller-cap within-cap-foreign-name-still-refuses
   ```

   These controls use the cross-platform collector cap-boundary test and the within-cap foreign-name test. Keep the existing go test, race, vet, receipt mutation and fuzz commands in both recipes. The inventory runner must keep rejecting an unknown name, and every selected control must still fail the command if its real witness is absent, the test unexpectedly passes, or compilation fails. Do not add automatic skip handling or weaken the witness check. Do not change production Go, go.mod, or go.sum bytes for this recipe repair.

3. **Portable and native evidence.** The Linux recipe retains all four mutation controls, including both Linux-native locked-create witnesses. The Windows recipe explicitly runs only the two portable inventory witnesses. Running this selected command on Linux confirms selection and witness behavior; it does not establish native Windows execution. The required Windows CI job must execute the selected recipe and pass before claiming native Windows acceptance. Local GOOS=windows GOARCH=amd64 and GOOS=linux GOARCH=386 checks are compile-only unless a native runner is used. Preserve the existing cap behavior, error identities, ordering, and create lifecycle.

4. **Metadata and lesson.** Amend only this PR's unpublished rank 00140 feature shard through the already registered, compiled doc-shard-cli from the intended worktree. Preserve its existing feature text and add the Linux-full versus Windows-portable validation distinction; recompute the generated shard filename and rendered history after the final bytes are fixed. Preserve all 14 already-published shard files byte-for-byte. Do not change rank 00150, any other shard, registry, floor, guard, or tracked aggregate; the rendered CHANGELOG.md remains untracked. Record a separate lesson that a mutation test skipped by its own OS guard is not an executed witness for a platform-specific recipe.

5. **Qualification.** Run both maintained build lists on Linux with their exact contents: BUILD exercises all four inventory controls; BUILD_windows exercises the two selected portable controls, along with its existing tests and fuzz targets. Report these as Linux-host recipe runs. Separately run focused Linux native inventory tests, the selected portable Windows witnesses on Linux, and the relevant Windows amd64/Linux386 compile-only commands. Recheck the compiled CLI root, target --check, and byte-exact changelog projection. Refresh the four affected automation-tool dependency inventories (npm-tools, python-tools, go-tools, and elixir-tools) against the final public base; carry other inventory results only with proof their inputs are unchanged. Preserve the existing public native regression evidence where source bytes are unchanged. Before updating the same PR, obtain a separate exact-head security review and public native-race review. Push only as one guarded fast-forward batch after fresh PR, remote, main, head, and ownership checks.
