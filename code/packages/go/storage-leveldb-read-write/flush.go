package storageleveldbreadwrite

import (
	"bytes"
	"errors"
	"io/fs"
	"os"

	storageleveldbdurabletablewrite "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-table-write"
	storageleveldbflushbuild "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-flush-table-build"
	storageleveldbflushedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-flush-version-edit"
	storageleveldbheldmanifestwriter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-manifest-writer"
	storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"
	storageleveldblivetableset "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-live-table-set"
	storageleveldbmanifestlinuxreopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-manifest-linux-reopen"
	storageleveldbretaineddirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory"
	storageleveldbtablecatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-catalog"
	storageleveldbtablelinuxdirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-linux-directory"
	storageleveldbversionapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-apply"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbversionfileedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-file-edit"
	storageleveldbversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-recovery"
	storageleveldbversionscalars "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars"
	storageleveldbwalcatalogrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery"
	storageleveldbwalretirementexecute "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-retirement-execute"
	storageleveldbwalretirementplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-retirement-plan"
	storageleveldbwalsealinput "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-seal-input"
	storagessttableassemble "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-assemble"
)

var (
	// ErrFlushUnavailable reports an owner without retained Linux flush resources.
	ErrFlushUnavailable = errors.New("LevelDB read-write: flush is unavailable for this owner")
	// ErrFlushPending reports that no immutable WAL is ready to seal.
	ErrFlushPending = errors.New("LevelDB read-write: no sealed WAL is pending")
	// ErrFlushInProgress reports another registered flush worker.
	ErrFlushInProgress = errors.New("LevelDB read-write: flush is already in progress")
	// ErrFlushPoisoned reports that a prior MANIFEST append was uncertain.
	ErrFlushPoisoned = errors.New("LevelDB read-write: flush metadata owner requires reopen")
	// ErrFlushViewChanged reports that lazy MANIFEST selection no longer matches Open.
	ErrFlushViewChanged = errors.New("LevelDB read-write: recovered MANIFEST view changed under the owner")
)

// FlushLimits bounds the assembled SST and its in-memory construction. Its
// MaxTableBytes field also caps the durable table publication.
type FlushLimits = storagessttableassemble.Limits

// FlushReceipt keeps progress from assembly, table publication, and MANIFEST
// append separate. MetadataAcknowledged means the append Sync returned nil;
// Installed means the live version and table set were both published in memory.
type FlushReceipt struct {
	// Build contains entry/block counts and byte extent, but no table bytes.
	Build storagessttableassemble.Receipt
	// HasTable reports whether sealed data produced a table.
	HasTable bool
	// Table records exclusive-create, file-sync, close, and directory-sync progress.
	Table storageleveldbdurabletablewrite.Receipt
	// Manifest records the append and Sync acknowledgement.
	Manifest storageleveldbheldmanifestwriter.Receipt
	// Cutoff is the maximum sequence represented by the sealed WAL input.
	Cutoff uint64
	// MetadataAcknowledged means the MANIFEST Sync returned nil.
	MetadataAcknowledged bool
	// Installed means the manifest version and held-table set are visible in memory.
	Installed bool
	// CleanupError is a secondary candidate or pending-handle close failure.
	CleanupError error
	// Retirement contains the exact ordered WAL unlink and directory-sync progress.
	Retirement storageleveldbwalretirementexecute.Receipt
	// RetirementError preserves the exact retirement failure, including an internal admission refusal.
	RetirementError error
	// RetirementTicket authorizes a same-owner retry only when the first retirement pass had an uncertain effect.
	RetirementTicket WALRetirementTicket
}

// Flush freezes the one pending WAL, builds and durably publishes its SST,
// then appends one MANIFEST edit. Active writes continue during table building. After acknowledged
// publication and installation, Flush attempts old-WAL retirement before returning; a retirement
// error is reported separately in FlushReceipt.RetirementError and does not undo installed data.
// A locked Open/Create/Retry owner is required; the caller must keep the
// database's exclusive namespace ownership contract. On any uncertain effect,
// receipts retain lower progress and a created SST name is never reused.
func (db DB) Flush(limits FlushLimits) (FlushReceipt, error) {
	if db.state == nil {
		return FlushReceipt{}, fs.ErrClosed
	}
	state := db.state
	state.mu.Lock()
	if state.closed {
		state.mu.Unlock()
		return FlushReceipt{}, fs.ErrClosed
	}
	if state.flushPoison != nil {
		err := errors.Join(ErrFlushPoisoned, state.flushPoison)
		state.mu.Unlock()
		return FlushReceipt{}, err
	}
	if state.flushDone != nil {
		state.mu.Unlock()
		return FlushReceipt{}, ErrFlushInProgress
	}
	if state.flushWriter == nil && state.flushRoot == nil {
		err := state.flushUnavailable
		if err == nil {
			err = ErrFlushUnavailable
		}
		state.mu.Unlock()
		return FlushReceipt{}, err
	}
	if state.pending == nil {
		state.mu.Unlock()
		return FlushReceipt{}, ErrFlushPending
	}
	if state.fileCursorErr != nil {
		err := state.fileCursorErr
		state.mu.Unlock()
		return FlushReceipt{}, err
	}
	if _, err := state.wal.Writer.Write(nil); err != nil {
		state.mu.Unlock()
		return FlushReceipt{}, err
	}
	pending := state.pending
	activeNumber := state.wal.ActiveLog.Number
	olderWAL := state.older.WAL
	prior := state.older.Manifest.Snapshot
	cursor := state.fileCursor
	manifestLimits := state.manifestLimits
	done := make(chan struct{})
	state.flushDone = done
	state.mu.Unlock()

	var receipt FlushReceipt
	defer func() {
		state.mu.Lock()
		close(done)
		state.flushDone = nil
		state.mu.Unlock()
	}()

	frozen, err := pending.Writer.FreezeRuns()
	if err != nil {
		return receipt, err
	}
	input, err := storageleveldbwalsealinput.Compose(pending.ActiveLog, frozen, olderWAL)
	if err != nil {
		return receipt, err
	}
	receipt.Cutoff = input.LastSequence
	built, err := storageleveldbflushbuild.Build(input, limits)
	if err != nil {
		return receipt, err
	}
	receipt.Build = built.Receipt
	receipt.HasTable = built.HasTable

	if state.flushWriter == nil && state.flushRoot != nil {
		configureFlushOwner(state, state.flushRoot, manifestLimits)
	}
	if state.flushWriter == nil || state.tableDirectory == nil || state.tableReadDirectory == nil {
		if state.flushUnavailable != nil {
			return receipt, state.flushUnavailable
		}
		return receipt, ErrFlushUnavailable
	}

	state.mu.Lock()
	if state.closed {
		state.mu.Unlock()
		return receipt, fs.ErrClosed
	}
	if state.pending != pending || state.wal.ActiveLog.Number != activeNumber {
		state.mu.Unlock()
		return receipt, ErrFlushPending
	}
	tableDirectory := state.tableDirectory
	tableReadDirectory := state.tableReadDirectory
	manifestWriter := state.flushWriter
	state.mu.Unlock()

	var candidate storageleveldblivetableset.Candidate
	if built.HasTable {
		written, writeErr := storageleveldbdurabletablewrite.Write(cursor, built.Data, storageleveldbdurabletablewrite.Limits{MaxTableBytes: limits.MaxTableBytes}, tableDirectory)
		receipt.Table = written
		if written.CreateAttempted {
			state.mu.Lock()
			state.fileCursor = written.NextCursor
			state.mu.Unlock()
		}
		if writeErr != nil {
			return receipt, writeErr
		}
		candidate, err = prepareFlushTable(state.tables, tableReadDirectory, written, built)
		if err != nil {
			return receipt, err
		}
	}

	state.mu.Lock()
	if state.closed {
		state.mu.Unlock()
		receipt.CleanupError = candidate.Abort()
		return receipt, fs.ErrClosed
	}
	if state.pending != pending || state.wal.ActiveLog.Number != activeNumber {
		state.mu.Unlock()
		receipt.CleanupError = candidate.Abort()
		return receipt, ErrFlushPending
	}
	if _, err := state.wal.Writer.Write(nil); err != nil {
		state.mu.Unlock()
		receipt.CleanupError = candidate.Abort()
		return receipt, err
	}
	activeSequence, seqErr := state.wal.Writer.LastSequence()
	if seqErr != nil {
		state.mu.Unlock()
		receipt.CleanupError = candidate.Abort()
		return receipt, seqErr
	}
	inputEdit := storageleveldbflushedit.Input{
		Prior: prior.Counters, ActiveWAL: activeNumber, ActiveSequence: activeSequence,
		FlushCutoff: input.LastSequence, NextFileNumber: state.fileCursor.Next(), HasTable: built.HasTable,
	}
	if built.HasTable {
		inputEdit.Table = storageleveldbflushedit.TableInfo{
			Number: receipt.Table.FileNumber, FileSize: uint64(len(built.Data)),
			SmallestInternalKey: built.SmallestInternalKey, LargestInternalKey: built.LargestInternalKey,
		}
	}
	plan, err := storageleveldbflushedit.Compose(inputEdit, state.manifestLimits.MaxRecordBytes, state.manifestLimits.MaxFieldBytes)
	if err != nil {
		state.mu.Unlock()
		receipt.CleanupError = candidate.Abort()
		return receipt, err
	}
	patch, err := storageleveldbversionfileedit.Prepare(plan.Edit)
	if err != nil {
		state.mu.Unlock()
		receipt.CleanupError = candidate.Abort()
		return receipt, err
	}
	nextFiles, err := storageleveldbversionapply.Apply(prior.Files, patch)
	if err != nil {
		state.mu.Unlock()
		receipt.CleanupError = candidate.Abort()
		return receipt, err
	}
	scalars := storageleveldbversionscalars.New("leveldb.BytewiseComparator")
	seed := storageleveldbversionedit.Edit{
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: prior.Counters.NextFileNumber},
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: prior.Counters.LogNumber},
		PrevLogNumber:  storageleveldbversionedit.OptionalNumber{Present: true, Value: prior.Counters.PrevLogNumber},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: prior.Counters.LastSequence},
	}
	scalars, err = scalars.Apply(seed)
	if err == nil {
		scalars, err = scalars.Apply(plan.Edit)
	}
	var nextCounters storageleveldbversionscalars.Counters
	if err == nil {
		nextCounters, err = scalars.Finish()
	}
	if err != nil {
		state.mu.Unlock()
		receipt.CleanupError = candidate.Abort()
		return receipt, err
	}
	pointers, err := prior.CompactionPointers.Apply(plan.Edit)
	if err != nil {
		state.mu.Unlock()
		receipt.CleanupError = candidate.Abort()
		return receipt, err
	}
	receipt.Manifest, err = manifestWriter.Append(plan.Edit)
	if err != nil {
		if poison := manifestWriter.Poisoned(); poison != nil {
			state.flushPoison = poison
		}
		state.mu.Unlock()
		receipt.CleanupError = candidate.Abort()
		return receipt, err
	}
	receipt.MetadataAcknowledged = true
	if built.HasTable {
		if err = state.tables.Install(candidate); err != nil {
			state.flushPoison = err
			state.mu.Unlock()
			receipt.CleanupError = candidate.Abort()
			return receipt, err
		}
	}
	receipt.Installed = true
	state.older.Manifest.Snapshot = storageleveldbversionrecovery.Snapshot{Counters: nextCounters, Files: nextFiles, CompactionPointers: pointers}
	state.older.WAL = storageleveldbwalcatalogrecovery.Recovered{}
	state.older.LastSequence = input.LastSequence
	if built.HasTable {
		state.older.Tables = append(state.older.Tables, storageleveldbtablecatalog.Table{
			Number: receipt.Table.FileNumber, Name: receipt.Table.FileName, DeclaredSize: uint64(len(built.Data)),
		})
	}
	state.cutoff = input.LastSequence
	state.pending = nil
	state.mu.Unlock()
	if err := pending.Close(); err != nil {
		receipt.CleanupError = err
		return receipt, err
	}
	retirementInput := storageleveldbwalretirementplan.Input{
		RetirementLogs:       input.RetirementLogs,
		SealedSequence:       input.LastSequence,
		ActiveWAL:            inputEdit.ActiveWAL,
		Prior:                prior.Counters,
		Committed:            nextCounters,
		MetadataAcknowledged: receipt.MetadataAcknowledged,
		VersionInstalled:     receipt.Installed,
	}
	retirement, retirementErr := storageleveldbwalretirementexecute.Execute(retirementInput, state.rotationDir)
	receipt.Retirement = retirement
	receipt.RetirementError = retirementErr
	if retirementErr != nil && (retirement.Stage == storageleveldbwalretirementexecute.StageRemovalsIncomplete || retirement.Stage == storageleveldbwalretirementexecute.StageDirectorySyncUncertain) {
		plan, planErr := storageleveldbwalretirementplan.Compose(retirementInput)
		if planErr == nil && len(plan.Retire) != 0 {
			receipt.RetirementTicket = newWALRetirementTicket(state, retirementInput, plan.Retire)
		}
	}
	return receipt, nil
}

func prepareFlushTable(set storageleveldblivetableset.Set, directory *storageleveldbretaineddirectory.Directory, written storageleveldbdurabletablewrite.Receipt, built storageleveldbflushbuild.Result) (storageleveldblivetableset.Candidate, error) {
	return set.Prepare(retainedTableFS{directory: directory, name: written.FileName}, storageleveldbtablecatalog.Table{
		Number: written.FileNumber, Name: written.FileName, DeclaredSize: uint64(len(built.Data)),
	})
}

type retainedTableFS struct {
	directory *storageleveldbretaineddirectory.Directory
	name      string
}

func (directory retainedTableFS) Open(name string) (fs.File, error) {
	if name != directory.name {
		return nil, fs.ErrNotExist
	}
	return directory.directory.OpenRegular(name, storageleveldbretaineddirectory.ReadOnly)
}

func configureFlushOwner(state *state, borrowed *os.Root, limits storageleveldbheldversionrecovery.Limits) {
	fail := func(first error, manifest *os.File, table *storageleveldbtablelinuxdirectory.Adapter, root *os.Root) {
		state.flushUnavailable = first
		if manifest != nil {
			_ = manifest.Close()
		}
		if table != nil {
			_ = table.Close()
		}
		// Keep the retained root so a later Flush can retry a no-effect setup refusal.
	}
	if borrowed == nil {
		fail(ErrFlushUnavailable, nil, nil, nil)
		return
	}
	root := borrowed
	if root == nil {
		fail(ErrFlushUnavailable, nil, nil, nil)
		return
	}
	retained, err := storageleveldbretaineddirectory.Open(root)
	if err != nil {
		fail(err, nil, nil, root)
		return
	}
	opened, repair, err := storageleveldbmanifestlinuxreopen.Open(retained, "leveldb.BytewiseComparator", limits)
	retainedCloseErr := retained.Close()
	if err != nil {
		fail(err, nil, nil, root)
		return
	}
	if retainedCloseErr != nil {
		fail(retainedCloseErr, opened.File, nil, root)
		return
	}
	priorPointer := state.older.Manifest.Pointer
	priorCounters := state.older.Manifest.Snapshot.Counters
	if opened.Pointer.Name != priorPointer.Name || opened.Pointer.Number != priorPointer.Number || opened.Snapshot.Counters != priorCounters || !sameManifestSnapshot(opened.Snapshot, state.older.Manifest.Snapshot) {
		fail(ErrFlushViewChanged, opened.File, nil, root)
		return
	}
	writer, err := storageleveldbheldmanifestwriter.Open(opened.File, repair.AppendEnd, storageleveldbheldmanifestwriter.Limits{
		MaxRecordBytes: limits.MaxRecordBytes, MaxEntries: limits.MaxEntries, MaxFieldBytes: limits.MaxFieldBytes,
	})
	if err != nil {
		fail(err, opened.File, nil, root)
		return
	}
	table, err := storageleveldbtablelinuxdirectory.Open(root)
	if err != nil {
		fail(err, opened.File, nil, root)
		return
	}
	tableReadDirectory, err := storageleveldbretaineddirectory.Open(root)
	if err != nil {
		fail(err, opened.File, table, root)
		return
	}
	state.manifestFile = opened.File
	state.flushWriter = writer
	state.tableDirectory = table
	state.tableReadDirectory = tableReadDirectory
	state.flushUnavailable = nil
	// Keep the root until DB.Close; it preserves the exact directory identity
	// if a later stage needs to reopen an existing file after a refusal.
}

func sameManifestSnapshot(left, right storageleveldbversionrecovery.Snapshot) bool {
	if left.Counters != right.Counters {
		return false
	}
	for level := uint32(0); level < 7; level++ {
		leftFiles, leftOK := left.Files.Level(level)
		rightFiles, rightOK := right.Files.Level(level)
		if leftOK != rightOK {
			return false
		}
		if !leftOK {
			continue
		}
		if leftFiles.Len() != rightFiles.Len() {
			return false
		}
		for index := 0; index < leftFiles.Len(); index++ {
			leftFile, leftOK := leftFiles.At(index)
			rightFile, rightOK := rightFiles.At(index)
			if !leftOK || !rightOK {
				return false
			}
			leftEntry, rightEntry := leftFile.Entry(), rightFile.Entry()
			if leftEntry.Level != rightEntry.Level || leftEntry.Number != rightEntry.Number || leftEntry.FileSize != rightEntry.FileSize || !bytes.Equal(leftEntry.Smallest, rightEntry.Smallest) || !bytes.Equal(leftEntry.Largest, rightEntry.Largest) {
				return false
			}
		}
		leftPointer, leftPresent := left.CompactionPointers.At(level)
		rightPointer, rightPresent := right.CompactionPointers.At(level)
		if leftPresent != rightPresent || !bytes.Equal(leftPointer, rightPointer) {
			return false
		}
	}
	return true
}
