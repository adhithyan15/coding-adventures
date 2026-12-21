package storagelsmrunintentjournal

import (
	"errors"
	"io"
	"math"
	"testing"

	storageleveldblogdurableappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogrecordplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan"
	storagelsmrunintentcodec "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-codec"
	storagelsmrunintentreplay "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-replay"
)

var (
	errReadProbe  = errors.New("journal test: read refused")
	errWriteProbe = errors.New("journal test: write refused")
	errSyncProbe  = errors.New("journal test: sync refused")
)

type journalFile struct {
	data         []byte
	readCalls    int
	readBytes    uint64
	readOffsets  []int64
	writeCalls   int
	syncCalls    int
	readErrorAt  int
	writeErrorAt int
	partialWrite int
	writeError   error
	syncError    error
}

type nilMapJournalFile map[string]byte

func (nilMapJournalFile) ReadAt([]byte, int64) (int, error)  { panic("typed-nil source was called") }
func (nilMapJournalFile) WriteAt([]byte, int64) (int, error) { panic("typed-nil writer was called") }
func (nilMapJournalFile) Sync() error                        { panic("typed-nil writer was called") }

type valueJournalFile struct{}

func (valueJournalFile) ReadAt([]byte, int64) (int, error)           { return 0, io.EOF }
func (valueJournalFile) WriteAt(source []byte, _ int64) (int, error) { return len(source), nil }
func (valueJournalFile) Sync() error                                 { return nil }

func (file *journalFile) ReadAt(destination []byte, offset int64) (int, error) {
	file.readCalls++
	file.readBytes += uint64(len(destination))
	file.readOffsets = append(file.readOffsets, offset)
	if file.readErrorAt != 0 && file.readCalls == file.readErrorAt {
		return 0, errReadProbe
	}
	if offset < 0 || offset > int64(len(file.data)) {
		return 0, io.EOF
	}
	n := copy(destination, file.data[int(offset):])
	if n != len(destination) {
		return n, io.EOF
	}
	return n, nil
}

func (file *journalFile) WriteAt(source []byte, offset int64) (int, error) {
	file.writeCalls++
	if offset < 0 || offset > int64(math.MaxInt) {
		return 0, errors.New("journal test: invalid write offset")
	}
	if file.writeErrorAt != 0 && file.writeCalls == file.writeErrorAt {
		n := file.partialWrite
		if n > len(source) {
			n = len(source)
		}
		file.writeAt(source[:n], int(offset))
		if file.writeError == nil {
			return n, errWriteProbe
		}
		return n, file.writeError
	}
	file.writeAt(source, int(offset))
	return len(source), nil
}

func (file *journalFile) writeAt(source []byte, offset int) {
	end := offset + len(source)
	if end > len(file.data) {
		file.data = append(file.data, make([]byte, end-len(file.data))...)
	}
	copy(file.data[offset:end], source)
}

func (file *journalFile) Sync() error {
	file.syncCalls++
	return file.syncError
}

func testLimits() Limits {
	return Limits{MaxJournalBytes: 1 << 20, MaxReadBytes: 1 << 20, MaxEvents: 128, MaxOperations: 64, MaxWorkUnits: 1 << 20}
}

func openTestSession(t *testing.T, file *journalFile, token uint64, limits Limits) (*Session, RecoveryReceipt) {
	t.Helper()
	session, receipt, err := OpenSession(file, file, int64(len(file.data)), token, limits)
	if err != nil {
		t.Fatalf("OpenSession()=(%v,%+v,%v)", session, receipt, err)
	}
	return session, receipt
}

func TestJournalCreateCleanupRetryAndColdRecovery(t *testing.T) {
	file := &journalFile{}
	session, _ := openTestSession(t, file, 71, testLimits())
	create, intent, err := session.BeginCreate()
	if err != nil || !intent.Advanced || !intent.LowerCallAttempted || intent.Operation.RunID != 1 || intent.Operation.OperationID != 1 {
		t.Fatalf("BeginCreate()=(%+v,%+v,%v)", create.Identity(), intent, err)
	}
	created, err := session.Finish(create, OutcomeCreated)
	if err != nil || !created.Advanced || created.Observation == nil || created.Observation.Outcome != OutcomeCreated {
		t.Fatalf("Finish create=(%+v,%v)", created, err)
	}
	cleanup, cleanupIntent, err := session.BeginCleanup(1)
	if err != nil || !cleanupIntent.Advanced || cleanup.Identity().OperationID != 2 {
		t.Fatalf("BeginCleanup()=(%+v,%+v,%v)", cleanup.Identity(), cleanupIntent, err)
	}
	refused, err := session.Finish(cleanup, OutcomeRefused)
	if err != nil || !refused.Advanced || refused.Observation == nil || refused.Observation.Outcome != OutcomeRefused {
		t.Fatalf("Finish refused cleanup=(%+v,%v)", refused, err)
	}
	retry, retryIntent, err := session.BeginCleanup(1)
	if err != nil || !retryIntent.Advanced || retry.Identity().OperationID != 3 {
		t.Fatalf("BeginCleanup retry()=(%+v,%+v,%v)", retry.Identity(), retryIntent, err)
	}
	ack, err := session.Finish(retry, OutcomeAcknowledged)
	if err != nil || !ack.Advanced || ack.Observation == nil || ack.Observation.Outcome != OutcomeAcknowledged {
		t.Fatalf("Finish acknowledged cleanup=(%+v,%v)", ack, err)
	}

	recovered, receipt := openTestSession(t, file, 71, testLimits())
	if receipt.Pending != nil || len(receipt.Observations) != 3 || receipt.DecodedRecords != 6 {
		t.Fatalf("recovery receipt=%+v", receipt)
	}
	if receipt.Observations[0].Outcome != OutcomeCreated || receipt.Observations[1].Outcome != OutcomeRefused || receipt.Observations[2].Outcome != OutcomeAcknowledged {
		t.Fatalf("recovered observations=%+v", receipt.Observations)
	}
	if _, _, err := recovered.BeginCleanup(1); !errors.Is(err, storagelsmrunintentreplay.ErrRunAlreadyClean) {
		t.Fatalf("cleanup of acknowledged ID = %v", err)
	}
}

func TestRecoveredPendingIsConservativeAndOnlyTupleFinalizable(t *testing.T) {
	file := &journalFile{}
	first, _ := openTestSession(t, file, 900, testLimits())
	oldOperation, _, err := first.BeginCreate()
	if err != nil {
		t.Fatal(err)
	}
	reopened, receipt := openTestSession(t, file, 900, testLimits())
	if receipt.Pending == nil || *receipt.Pending != oldOperation.Identity() || len(receipt.Observations) != 1 || receipt.Observations[0].Outcome != OutcomeUnknown {
		t.Fatalf("pending recovery=%+v", receipt)
	}
	if _, err := reopened.Finish(oldOperation, OutcomeCreated); !errors.Is(err, ErrInvalidOperation) {
		t.Fatalf("old-session handle accepted after reopen: %v", err)
	}
	if _, err := reopened.FinalizeUnknown(oldOperation); !errors.Is(err, ErrInvalidOperation) {
		t.Fatalf("old-session handle finalized recovered intent: %v", err)
	}
	wrong := *receipt.Pending
	wrong.OperationID++
	if _, err := reopened.FinalizePendingUnknown(wrong); !errors.Is(err, ErrNoPendingOperation) {
		t.Fatalf("mismatched pending finalizer = %v", err)
	}
	finalized, err := reopened.FinalizePendingUnknown(*receipt.Pending)
	if err != nil || !finalized.Advanced || finalized.Observation == nil || finalized.Observation.Outcome != OutcomeUnknown {
		t.Fatalf("FinalizePendingUnknown()=(%+v,%v)", finalized, err)
	}
	if _, err := reopened.FinalizePendingUnknown(*receipt.Pending); !errors.Is(err, ErrNoPendingOperation) {
		t.Fatalf("stale repeated finalizer = %v", err)
	}
	next, _, err := reopened.BeginCreate()
	if err != nil || next.Identity().RunID != 2 || next.Identity().OperationID != 2 {
		t.Fatalf("new intent after finalization=(%+v,%v)", next.Identity(), err)
	}
	if _, err := reopened.Finish(next, OutcomeNoEffect); err != nil {
		t.Fatal(err)
	}
	third, _, err := reopened.BeginCreate()
	if err != nil || third.Identity().RunID != 3 || third.Identity().OperationID != 3 {
		t.Fatalf("create after finalized no-effect=(%+v,%v)", third.Identity(), err)
	}
}

func TestSessionCopiesSharePendingHandleAndCumulativeWork(t *testing.T) {
	file := &journalFile{}
	limits := testLimits()
	limits.MaxWorkUnits = 20
	session, _ := openTestSession(t, file, 777, limits)
	operation, _, err := session.BeginCreate()
	if err != nil {
		t.Fatal(err)
	}
	copyOfSession := *session
	finished, err := copyOfSession.Finish(operation, OutcomeCreated)
	if err != nil || !finished.Advanced || finished.Observation == nil {
		t.Fatalf("copied session Finish()=(%+v,%v)", finished, err)
	}
	if _, err := session.Finish(operation, OutcomeCreated); !errors.Is(err, ErrNoPendingOperation) {
		t.Fatalf("original session did not observe copied Finish: %v", err)
	}
	next, _, err := session.BeginCreate()
	if err != nil || next.Identity().RunID != 2 || next.Identity().OperationID != 2 {
		t.Fatalf("shared ID cursors after copied call=(%+v,%v)", next.Identity(), err)
	}
	if session.state != copyOfSession.state || session.state.work != copyOfSession.state.work {
		t.Fatal("Session value copy forked owner/work state")
	}
}

func TestActiveFinalizeUnknownClosesExactIntentWithoutPhysicalClaim(t *testing.T) {
	file := &journalFile{}
	session, _ := openTestSession(t, file, 42, testLimits())
	operation, _, err := session.BeginCreate()
	if err != nil {
		t.Fatal(err)
	}
	finalized, err := session.FinalizeUnknown(operation)
	if err != nil || !finalized.Advanced || finalized.Observation == nil || finalized.Observation.Outcome != OutcomeUnknown {
		t.Fatalf("FinalizeUnknown()=(%+v,%v)", finalized, err)
	}
	if _, err := session.FinalizeUnknown(operation); !errors.Is(err, ErrNoPendingOperation) {
		t.Fatalf("repeat FinalizeUnknown() = %v", err)
	}
	if _, _, err := session.BeginCleanup(operation.Identity().RunID); !errors.Is(err, storagelsmrunintentreplay.ErrRunNotCreated) {
		t.Fatalf("cleanup of finalized unknown create = %v", err)
	}
	if _, _, err := session.BeginCreate(); err != nil {
		t.Fatalf("new intent after conservative finalization: %v", err)
	}
}

func TestOperationHandlesAreBoundToTheirIssuingSession(t *testing.T) {
	leftFile, rightFile := &journalFile{}, &journalFile{}
	left, _ := openTestSession(t, leftFile, 88, testLimits())
	right, _ := openTestSession(t, rightFile, 88, testLimits())
	leftOperation, _, err := left.BeginCreate()
	if err != nil {
		t.Fatal(err)
	}
	rightOperation, _, err := right.BeginCreate()
	if err != nil {
		t.Fatal(err)
	}
	if leftOperation.Identity() != rightOperation.Identity() {
		t.Fatalf("test identities differ: %+v %+v", leftOperation.Identity(), rightOperation.Identity())
	}
	if _, err := right.Finish(leftOperation, OutcomeCreated); !errors.Is(err, ErrInvalidOperation) {
		t.Fatalf("foreign operation handle accepted: %v", err)
	}
	if _, err := right.FinalizeUnknown(leftOperation); !errors.Is(err, ErrInvalidOperation) {
		t.Fatalf("foreign finalizer handle accepted: %v", err)
	}
	if _, err := right.Finish(rightOperation, OutcomeCreated); err != nil {
		t.Fatalf("own operation handle refused after foreign handle: %v", err)
	}
}

func TestNilZeroSessionAndLocalOutcomeRefusals(t *testing.T) {
	var nilSession *Session
	if _, _, err := nilSession.BeginCreate(); !errors.Is(err, ErrNilSession) {
		t.Fatalf("nil Session BeginCreate()=%v", err)
	}
	if _, _, err := (&Session{}).BeginCleanup(1); !errors.Is(err, ErrNilSession) {
		t.Fatalf("zero Session BeginCleanup()=%v", err)
	}
	if _, err := nilSession.Finish(Operation{}, OutcomeUnknown); !errors.Is(err, ErrNilSession) {
		t.Fatalf("nil Session Finish()=%v", err)
	}
	if _, err := nilSession.FinalizeUnknown(Operation{}); !errors.Is(err, ErrNilSession) {
		t.Fatalf("nil Session FinalizeUnknown()=%v", err)
	}
	if _, err := nilSession.FinalizePendingUnknown(OperationIdentity{}); !errors.Is(err, ErrNilSession) {
		t.Fatalf("nil Session FinalizePendingUnknown()=%v", err)
	}
	if _, err := (&Session{}).FinalizePendingUnknown(OperationIdentity{}); !errors.Is(err, ErrNilSession) {
		t.Fatalf("zero Session FinalizePendingUnknown()=%v", err)
	}

	file := &journalFile{}
	session, _ := openTestSession(t, file, 8, testLimits())
	operation, _, err := session.BeginCreate()
	if err != nil {
		t.Fatal(err)
	}
	if _, _, err := session.BeginCreate(); !errors.Is(err, ErrOperationPending) {
		t.Fatalf("second BeginCreate while pending=%v", err)
	}
	if _, _, err := session.BeginCleanup(1); !errors.Is(err, ErrOperationPending) {
		t.Fatalf("BeginCleanup while pending=%v", err)
	}
	if _, err := session.Finish(operation, OutcomeAcknowledged); !errors.Is(err, storagelsmrunintentreplay.ErrInvalidEvent) {
		t.Fatalf("wrong-kind outcome=%v", err)
	}
	if _, err := session.Finish(operation, OutcomeCreated); err != nil {
		t.Fatalf("valid result after invalid local refusal=%v", err)
	}
}

func TestAppendEventAndOperationCapsRefuseBeforeLowerIO(t *testing.T) {
	limits := testLimits()
	limits.MaxEvents = 1
	file := &journalFile{}
	session, _ := openTestSession(t, file, 44, limits)
	operation, intent, err := session.BeginCreate()
	if err != nil || !intent.Advanced || file.writeCalls != 1 {
		t.Fatalf("initial create=(%+v,%+v,%v) writes=%d", operation.Identity(), intent, err, file.writeCalls)
	}
	beforeWrites := file.writeCalls
	finished, err := session.Finish(operation, OutcomeCreated)
	if !errors.Is(err, ErrEventLimit) || finished.LowerCallAttempted || finished.Advanced || file.writeCalls != beforeWrites {
		t.Fatalf("append event cap refusal=(%+v,%v) writes=%d", finished, err, file.writeCalls)
	}

	limits = testLimits()
	limits.MaxOperations = 0
	file = &journalFile{}
	session, _ = openTestSession(t, file, 45, limits)
	refused, receipt, err := session.BeginCreate()
	if !errors.Is(err, ErrOperationLimit) || refused.owner != nil || receipt.LowerCallAttempted || receipt.Advanced || file.writeCalls != 0 {
		t.Fatalf("append operation cap refusal=(%+v,%+v,%v) writes=%d", refused.Identity(), receipt, err, file.writeCalls)
	}

	limits = testLimits()
	file = &journalFile{}
	session, _ = openTestSession(t, file, 49, limits)
	invalid, receipt, err := session.BeginCleanup(0)
	if !errors.Is(err, storagelsmrunintentreplay.ErrInvalidIdentity) || invalid.owner != nil || receipt.LowerCallAttempted || receipt.Advanced || file.writeCalls != 0 {
		t.Fatalf("zero cleanup run identity refusal=(%+v,%+v,%v) writes=%d", invalid.Identity(), receipt, err, file.writeCalls)
	}
}

func TestFinishAndRecoveredFinalizerWriteFaultsPoisonRetries(t *testing.T) {
	limits := testLimits()
	file := &journalFile{writeErrorAt: 2, writeError: errWriteProbe}
	session, _ := openTestSession(t, file, 46, limits)
	operation, _, err := session.BeginCreate()
	if err != nil {
		t.Fatal(err)
	}
	finished, err := session.Finish(operation, OutcomeCreated)
	if err != errWriteProbe || finished.Lower.Stage != storageleveldblogdurableappend.StageWriteAttempted || !finished.Poisoned || !finished.LowerCallAttempted || finished.Advanced || finished.Observation != nil {
		t.Fatalf("Finish write fault=(%+v,%v)", finished, err)
	}
	beforeWrites := file.writeCalls
	retry, err := session.Finish(operation, OutcomeCreated)
	if !errors.Is(err, ErrSessionPoisoned) || !retry.Poisoned || retry.LowerCallAttempted || file.writeCalls != beforeWrites {
		t.Fatalf("Finish poisoned retry=(%+v,%v) writes=%d", retry, err, file.writeCalls)
	}

	file = &journalFile{}
	first, _ := openTestSession(t, file, 47, limits)
	if _, _, err := first.BeginCreate(); err != nil {
		t.Fatal(err)
	}
	file.writeErrorAt = file.writeCalls + 1
	file.writeError = errWriteProbe
	recovered, recovery, err := OpenSession(file, file, int64(len(file.data)), 47, limits)
	if err != nil || recovery.Pending == nil {
		t.Fatalf("OpenSession pending recovery=(%+v,%v)", recovery, err)
	}
	finalized, err := recovered.FinalizePendingUnknown(*recovery.Pending)
	if err != errWriteProbe || finalized.Lower.Stage != storageleveldblogdurableappend.StageWriteAttempted || !finalized.Poisoned || finalized.Advanced || !finalized.LowerCallAttempted || finalized.Observation != nil {
		t.Fatalf("FinalizePendingUnknown write fault=(%+v,%v)", finalized, err)
	}
	beforeWrites = file.writeCalls
	retry, err = recovered.FinalizePendingUnknown(*recovery.Pending)
	if !errors.Is(err, ErrSessionPoisoned) || !retry.Poisoned || retry.LowerCallAttempted || file.writeCalls != beforeWrites {
		t.Fatalf("recovered finalizer poisoned retry=(%+v,%v) writes=%d", retry, err, file.writeCalls)
	}
}

func TestFinishAndRecoveredFinalizerSyncFaultsPoisonRetries(t *testing.T) {
	limits := testLimits()
	file := &journalFile{}
	session, _ := openTestSession(t, file, 50, limits)
	operation, _, err := session.BeginCreate()
	if err != nil {
		t.Fatal(err)
	}
	file.syncError = errSyncProbe // The create intent was acknowledged; fail the result Sync.
	finished, err := session.Finish(operation, OutcomeCreated)
	if err != errSyncProbe || finished.Lower.Stage != storageleveldblogdurableappend.StageSyncUncertain || !finished.Poisoned || !finished.LowerCallAttempted || finished.Advanced || finished.Observation != nil {
		t.Fatalf("Finish Sync fault=(%+v,%v)", finished, err)
	}
	beforeWrites, beforeSyncs := file.writeCalls, file.syncCalls
	retry, err := session.Finish(operation, OutcomeCreated)
	if !errors.Is(err, ErrSessionPoisoned) || !retry.Poisoned || retry.LowerCallAttempted || file.writeCalls != beforeWrites || file.syncCalls != beforeSyncs {
		t.Fatalf("Finish poisoned Sync retry=(%+v,%v) writes/sync=%d/%d", retry, err, file.writeCalls, file.syncCalls)
	}

	file = &journalFile{}
	first, _ := openTestSession(t, file, 51, limits)
	if _, _, err := first.BeginCreate(); err != nil {
		t.Fatal(err)
	}
	recovered, recovery := openTestSession(t, file, 51, limits)
	file.syncError = errSyncProbe
	finalized, err := recovered.FinalizePendingUnknown(*recovery.Pending)
	if err != errSyncProbe || finalized.Lower.Stage != storageleveldblogdurableappend.StageSyncUncertain || !finalized.Poisoned || finalized.Advanced || !finalized.LowerCallAttempted || finalized.Observation != nil {
		t.Fatalf("FinalizePendingUnknown Sync fault=(%+v,%v)", finalized, err)
	}
	beforeWrites, beforeSyncs = file.writeCalls, file.syncCalls
	retry, err = recovered.FinalizePendingUnknown(*recovery.Pending)
	if !errors.Is(err, ErrSessionPoisoned) || !retry.Poisoned || retry.LowerCallAttempted || file.writeCalls != beforeWrites || file.syncCalls != beforeSyncs {
		t.Fatalf("recovered finalizer poisoned Sync retry=(%+v,%v) writes/sync=%d/%d", retry, err, file.writeCalls, file.syncCalls)
	}
}

func TestRecoveryReceiptCountsRequestedReadsAndNamedWork(t *testing.T) {
	file := &journalFile{}
	intent := Event{Phase: PhaseIntent, Kind: OperationCreate, NamespaceToken: 3, RunID: 1, OperationID: 1, Outcome: OutcomeUnknown}
	if _, err := storageleveldblogdurableappend.Append(file, 0, mustFrame(t, intent)); err != nil {
		t.Fatal(err)
	}
	limits := testLimits()
	_, receipt, err := OpenSession(file, file, int64(len(file.data)), 3, limits)
	if err != nil {
		t.Fatal(err)
	}
	if receipt.ReaderAtCalls != 1 || receipt.ReaderAtBytes != uint64(len(file.data)) || receipt.DecodedRecords != 1 || receipt.WorkUnits != 3 {
		t.Fatalf("receipt accounting=%+v fileSize=%d", receipt, len(file.data))
	}
}

func TestAppendPreflightAndDurabilityPoisoning(t *testing.T) {
	limits := testLimits()
	limits.MaxWorkUnits = 2
	file := &journalFile{}
	session, _ := openTestSession(t, file, 1, limits)
	operation, receipt, err := session.BeginCreate()
	if operation.owner != nil || !errors.Is(err, ErrWorkLimit) || receipt.LowerCallAttempted || receipt.WorkUnits != 0 || file.writeCalls != 0 || file.syncCalls != 0 {
		t.Fatalf("work refusal=(%+v,%+v,%v) lower=%d/%d", operation.Identity(), receipt, err, file.writeCalls, file.syncCalls)
	}

	limits = testLimits()
	limits.MaxJournalBytes = 70
	file = &journalFile{}
	session, _ = openTestSession(t, file, 2, limits)
	operation, receipt, err = session.BeginCreate()
	if operation.owner != nil || !errors.Is(err, ErrJournalByteLimit) || receipt.LowerCallAttempted || file.writeCalls != 0 {
		t.Fatalf("extent refusal=(%+v,%+v,%v) writes=%d", operation.Identity(), receipt, err, file.writeCalls)
	}

	limits = testLimits()
	file = &journalFile{writeErrorAt: 1, writeError: errWriteProbe}
	session, _ = openTestSession(t, file, 3, limits)
	operation, receipt, err = session.BeginCreate()
	if operation.owner != nil || err != errWriteProbe || receipt.Lower.Stage != storageleveldblogdurableappend.StageWriteAttempted || !receipt.Poisoned || !receipt.LowerCallAttempted {
		t.Fatalf("write refusal=(%+v,%+v,%v)", operation.Identity(), receipt, err)
	}
	if _, _, retryErr := session.BeginCreate(); !errors.Is(retryErr, ErrSessionPoisoned) {
		t.Fatalf("append after attempted write failure = %v", retryErr)
	}
	if _, finalizeErr := session.FinalizeUnknown(Operation{}); !errors.Is(finalizeErr, ErrSessionPoisoned) {
		t.Fatalf("finalizer after attempted write failure = %v", finalizeErr)
	}
	if _, _, cleanupErr := session.BeginCleanup(1); !errors.Is(cleanupErr, ErrSessionPoisoned) {
		t.Fatalf("cleanup after attempted write failure = %v", cleanupErr)
	}

	file = &journalFile{writeErrorAt: 1, writeError: errWriteProbe, partialWrite: 71}
	session, _ = openTestSession(t, file, 31, limits)
	operation, receipt, err = session.BeginCreate()
	if operation.owner != nil || err != errWriteProbe || receipt.Lower.Stage != storageleveldblogdurableappend.StageWriteAttempted || !receipt.Poisoned || file.syncCalls != 0 {
		t.Fatalf("full-write-then-error=(%+v,%+v,%v) sync=%d", operation.Identity(), receipt, err, file.syncCalls)
	}
	reopened, recovery := openTestSession(t, file, 31, limits)
	if recovery.Pending == nil || recovery.Pending.RunID != 1 || len(recovery.Observations) != 1 || recovery.Observations[0].Outcome != OutcomeUnknown {
		t.Fatalf("readable full-write-error recovery=%+v", recovery)
	}
	if _, err := reopened.FinalizePendingUnknown(*recovery.Pending); err != nil {
		t.Fatalf("finalize full-write-error pending intent: %v", err)
	}

	file = &journalFile{syncError: errSyncProbe}
	session, _ = openTestSession(t, file, 4, limits)
	operation, receipt, err = session.BeginCreate()
	if operation.owner != nil || err != errSyncProbe || receipt.Lower.Stage != storageleveldblogdurableappend.StageSyncUncertain || !receipt.Poisoned {
		t.Fatalf("sync refusal=(%+v,%+v,%v)", operation.Identity(), receipt, err)
	}
	reopened, recovery = openTestSession(t, file, 4, limits)
	if recovery.Pending == nil || recovery.Pending.RunID != 1 || len(recovery.Observations) != 1 || recovery.Observations[0].Outcome != OutcomeUnknown {
		t.Fatalf("sync-uncertain visible bytes recovery=%+v", recovery)
	}
	file.syncError = nil
	if _, err := reopened.FinalizePendingUnknown(*recovery.Pending); err != nil {
		t.Fatalf("finalize recovered sync-uncertain intent: %v", err)
	}
}

func TestOpenLimitsRefuseBeforeTheirWorkBoundary(t *testing.T) {
	file := &journalFile{}
	limits := testLimits()
	limits.MaxJournalBytes = 0
	if _, receipt, err := OpenSession(file, file, 1, 1, limits); !errors.Is(err, ErrJournalByteLimit) || file.readCalls != 0 || receipt.ReaderAtCalls != 0 {
		t.Fatalf("journal cap result=(%+v,%v) reads=%d", receipt, err, file.readCalls)
	}
	limits = testLimits()
	limits.MaxReadBytes = 0
	if _, receipt, err := OpenSession(file, file, 1, 1, limits); !errors.Is(err, ErrReadByteLimit) || file.readCalls != 0 {
		t.Fatalf("read-byte cap result=(%+v,%v) reads=%d", receipt, err, file.readCalls)
	}
	zero := Limits{}
	if _, receipt, err := OpenSession(file, file, 0, 1, zero); err != nil || receipt.ReaderAtCalls != 0 || receipt.WorkUnits != 0 {
		t.Fatalf("zero-cap empty journal=(%+v,%v)", receipt, err)
	}
	intent := Event{Phase: PhaseIntent, Kind: OperationCreate, NamespaceToken: 1, RunID: 1, OperationID: 1, Outcome: OutcomeUnknown}
	file = &journalFile{}
	writer, err := storageleveldblogdurableappend.Append(file, 0, mustFrame(t, intent))
	if err != nil || writer.Stage != storageleveldblogdurableappend.StageDurable {
		t.Fatalf("fixture append=(%+v,%v)", writer, err)
	}
	limits = testLimits()
	limits.MaxWorkUnits = 1 // block ReaderAt call is charged; Decode is refused.
	_, receipt, err := OpenSession(file, file, int64(len(file.data)), 1, limits)
	if !errors.Is(err, ErrWorkLimit) || receipt.ReaderAtCalls == 0 || receipt.DecodedRecords != 0 || receipt.Observations != nil {
		t.Fatalf("work cap result=(%+v,%v)", receipt, err)
	}

	limits = testLimits()
	limits.MaxEvents = 0
	_, receipt, err = OpenSession(file, file, int64(len(file.data)), 1, limits)
	if !errors.Is(err, ErrEventLimit) || receipt.DecodedRecords != 0 || receipt.Observations != nil {
		t.Fatalf("event cap result=(%+v,%v)", receipt, err)
	}
	limits = testLimits()
	limits.MaxOperations = 0
	_, receipt, err = OpenSession(file, file, int64(len(file.data)), 1, limits)
	if !errors.Is(err, storagelsmrunintentcodec.ErrOperationLimit) || receipt.DecodedRecords != 0 || receipt.Observations != nil {
		t.Fatalf("operation cap result=(%+v,%v)", receipt, err)
	}
}

func TestOpenIdentityExtentAndFinalReplayWorkRefusals(t *testing.T) {
	file := &journalFile{}
	if session, receipt, err := OpenSession(file, file, 0, 0, testLimits()); session != nil || !errors.Is(err, storagelsmrunintentreplay.ErrInvalidNamespace) || receipt.ReaderAtCalls != 0 || file.readCalls != 0 || file.writeCalls != 0 || file.syncCalls != 0 {
		t.Fatalf("zero namespace refusal=(%v,%+v,%v) reads/writes/sync=%d/%d/%d", session, receipt, err, file.readCalls, file.writeCalls, file.syncCalls)
	}
	if session, receipt, err := OpenSession(file, file, -1, 1, testLimits()); session != nil || !errors.Is(err, ErrNegativeFileSize) || receipt.ReaderAtCalls != 0 || file.readCalls != 0 || file.writeCalls != 0 || file.syncCalls != 0 {
		t.Fatalf("negative extent refusal=(%v,%+v,%v) reads/writes/sync=%d/%d/%d", session, receipt, err, file.readCalls, file.writeCalls, file.syncCalls)
	}
	limits := testLimits()
	limits.MaxWorkUnits = 0
	if session, receipt, err := OpenSession(file, file, 1, 1, limits); session != nil || !errors.Is(err, ErrWorkLimit) || receipt.ReaderAtCalls != 0 || file.readCalls != 0 {
		t.Fatalf("zero work pre-read refusal=(%v,%+v,%v) reads=%d", session, receipt, err, file.readCalls)
	}

	intent := Event{Phase: PhaseIntent, Kind: OperationCreate, NamespaceToken: 48, RunID: 1, OperationID: 1, Outcome: OutcomeUnknown}
	file = &journalFile{}
	if _, err := storageleveldblogdurableappend.Append(file, 0, mustFrame(t, intent)); err != nil {
		t.Fatal(err)
	}
	limits = testLimits()
	limits.MaxWorkUnits = 2 // Read call + Decode succeed; final semantic Replay is refused.
	if session, receipt, err := OpenSession(file, file, int64(len(file.data)), 48, limits); session != nil || !errors.Is(err, ErrWorkLimit) || receipt.ReaderAtCalls != 1 || receipt.DecodedRecords != 1 || receipt.WorkUnits != 2 || receipt.Observations != nil {
		t.Fatalf("post-decode replay work refusal=(%v,%+v,%v)", session, receipt, err)
	}
}

func TestWorkBudgetIsCumulativeAcrossSemanticRefusals(t *testing.T) {
	file := &journalFile{}
	limits := testLimits()
	limits.MaxWorkUnits = 12
	session, _ := openTestSession(t, file, 55, limits)
	create, first, err := session.BeginCreate()
	if err != nil || first.WorkUnits != 3 {
		t.Fatalf("BeginCreate=(%+v,%v)", first, err)
	}
	finished, err := session.Finish(create, OutcomeUnknown)
	if err != nil || finished.WorkUnits != 4 {
		t.Fatalf("Finish Unknown=(%+v,%v)", finished, err)
	}
	beforeWrites := file.writeCalls
	_, refused, err := session.BeginCleanup(1)
	if !errors.Is(err, storagelsmrunintentreplay.ErrRunNotCreated) || refused.LowerCallAttempted || refused.WorkUnits != 3 || file.writeCalls != beforeWrites {
		t.Fatalf("semantic cleanup refusal=(%+v,%v) writes=%d", refused, err, file.writeCalls)
	}
	_, limited, err := session.BeginCreate()
	if !errors.Is(err, ErrWorkLimit) || limited.LowerCallAttempted || limited.WorkUnits != 0 || file.writeCalls != beforeWrites {
		t.Fatalf("cumulative work refusal=(%+v,%v) writes=%d", limited, err, file.writeCalls)
	}
}

func TestOpenRejectsTypedNilAndPreservesReaderAtError(t *testing.T) {
	var typedNil *journalFile
	var typedNilMap nilMapJournalFile
	writer := &journalFile{}
	if session, receipt, err := OpenSession(nil, writer, 0, 1, testLimits()); session != nil || receipt.ReaderAtCalls != 0 || !errors.Is(err, ErrNilSource) || writer.readCalls != 0 {
		t.Fatalf("nil source=(%v,%+v,%v) reads=%d", session, receipt, err, writer.readCalls)
	}
	if session, receipt, err := OpenSession(writer, nil, 0, 1, testLimits()); session != nil || receipt.ReaderAtCalls != 0 || !errors.Is(err, ErrNilWriter) || writer.readCalls != 0 {
		t.Fatalf("nil writer=(%v,%+v,%v) reads=%d", session, receipt, err, writer.readCalls)
	}
	if session, receipt, err := OpenSession(typedNil, writer, 0, 1, testLimits()); session != nil || receipt.ReaderAtCalls != 0 || !errors.Is(err, ErrNilSource) {
		t.Fatalf("typed-nil source=(%v,%+v,%v)", session, receipt, err)
	}
	if session, receipt, err := OpenSession(writer, typedNil, 0, 1, testLimits()); session != nil || receipt.ReaderAtCalls != 0 || !errors.Is(err, ErrNilWriter) {
		t.Fatalf("typed-nil writer=(%v,%+v,%v)", session, receipt, err)
	}
	if session, receipt, err := OpenSession(typedNilMap, writer, 0, 1, testLimits()); session != nil || receipt.ReaderAtCalls != 0 || !errors.Is(err, ErrNilSource) {
		t.Fatalf("typed-nil map source=(%v,%+v,%v)", session, receipt, err)
	}
	if session, receipt, err := OpenSession(writer, typedNilMap, 0, 1, testLimits()); session != nil || receipt.ReaderAtCalls != 0 || !errors.Is(err, ErrNilWriter) {
		t.Fatalf("typed-nil map writer=(%v,%+v,%v)", session, receipt, err)
	}
	if session, _, err := OpenSession(valueJournalFile{}, valueJournalFile{}, 0, 1, testLimits()); session == nil || err != nil {
		t.Fatalf("non-nil value collaborators=(%v,%v)", session, err)
	}
	file := &journalFile{readErrorAt: 1}
	if session, receipt, err := OpenSession(file, file, 64, 1, testLimits()); session != nil || err != errReadProbe || receipt.ReaderAtCalls != 1 || receipt.ReaderAtBytes == 0 {
		t.Fatalf("ReaderAt error=(%v,%+v,%v)", session, receipt, err)
	}
}

func TestOpenRejectsWrongNamespaceAndPhysicalCorruptionAtomically(t *testing.T) {
	wrong := &journalFile{}
	event := Event{Phase: PhaseIntent, Kind: OperationCreate, NamespaceToken: 82, RunID: 1, OperationID: 1, Outcome: OutcomeUnknown}
	if _, err := storageleveldblogdurableappend.Append(wrong, 0, mustFrame(t, event)); err != nil {
		t.Fatal(err)
	}
	if session, receipt, err := OpenSession(wrong, wrong, int64(len(wrong.data)), 81, testLimits()); session != nil || err == nil || receipt.Observations != nil || receipt.Pending != nil {
		t.Fatalf("wrong namespace=(%v,%+v,%v)", session, receipt, err)
	}
	late := &journalFile{}
	goodIdentity := OperationIdentity{NamespaceToken: 81, RunID: 1, OperationID: 1, Kind: OperationCreate}
	for _, event := range []Event{eventFor(goodIdentity, PhaseIntent, OutcomeUnknown), eventFor(goodIdentity, PhaseResult, OutcomeNoEffect), {Phase: PhaseIntent, Kind: OperationCreate, NamespaceToken: 82, RunID: 2, OperationID: 2, Outcome: OutcomeUnknown}} {
		if _, err := storageleveldblogdurableappend.Append(late, int64(len(late.data)), mustFrame(t, event)); err != nil {
			t.Fatal(err)
		}
	}
	if session, receipt, err := OpenSession(late, late, int64(len(late.data)), 81, testLimits()); session != nil || err == nil || receipt.DecodedRecords != 3 || receipt.Observations != nil || receipt.Pending != nil {
		t.Fatalf("invalid late semantic record=(%v,%+v,%v)", session, receipt, err)
	}

	physical := &journalFile{}
	event.NamespaceToken = 81
	if _, err := storageleveldblogdurableappend.Append(physical, 0, mustFrame(t, event)); err != nil {
		t.Fatal(err)
	}
	physical.data[7] ^= 0x80
	if session, receipt, err := OpenSession(physical, physical, int64(len(physical.data)), 81, testLimits()); session != nil || !errors.Is(err, ErrCorruptionReport) || receipt.Observations != nil {
		t.Fatalf("physical corruption=(%v,%+v,%v)", session, receipt, err)
	}
}

func TestOpenRejectsInnerCorruptionTruncationAndTrailingBytes(t *testing.T) {
	intent := Event{Phase: PhaseIntent, Kind: OperationCreate, NamespaceToken: 81, RunID: 1, OperationID: 1, Outcome: OutcomeUnknown}
	shortRecord := &journalFile{}
	if _, err := storageleveldblogdurableappend.Append(shortRecord, 0, make([]byte, eventFrameBytes-1)); err != nil {
		t.Fatal(err)
	}
	if session, receipt, err := OpenSession(shortRecord, shortRecord, int64(len(shortRecord.data)), 81, testLimits()); session != nil || !errors.Is(err, ErrRecordGeometry) || receipt.Observations != nil {
		t.Fatalf("short logical record=(%v,%+v,%v)", session, receipt, err)
	}
	split := &journalFile{}
	frame := mustFrame(t, intent)
	first, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.First, frame[:32])
	if err != nil {
		t.Fatal(err)
	}
	last, err := storageleveldblogfragment.Encode(int64(len(first)), storageleveldblogfragment.Last, frame[32:])
	if err != nil {
		t.Fatal(err)
	}
	split.data = append(first, last...)
	split.data = append(split.data, make([]byte, storageleveldblogfragment.BlockBytes-len(split.data))...)
	second := eventFor(identityFromEvent(intent), PhaseResult, OutcomeCreated)
	secondFragment, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, mustFrame(t, second))
	if err != nil {
		t.Fatal(err)
	}
	split.data = append(split.data, secondFragment...)
	if session, receipt, err := OpenSession(split, split, int64(len(split.data)), 81, testLimits()); session != nil || !errors.Is(err, ErrRecordGeometry) || receipt.Observations != nil || split.writeCalls != 0 || split.readCalls != 1 || len(split.readOffsets) != 1 || split.readOffsets[0] != 0 {
		t.Fatalf("split record with noncanonical planned end=(%v,%+v,%v) reads=%v writes=%d", session, receipt, err, split.readOffsets, split.writeCalls)
	}
	result := eventFor(identityFromEvent(intent), PhaseResult, OutcomeCreated)
	multiFrame, err := storagelsmrunintentcodec.EncodeTranscript([]Event{intent, result}, storagelsmrunintentcodec.Limits{MaxBytes: 96, MaxEvents: 2, MaxOperations: 1})
	if err != nil {
		t.Fatal(err)
	}
	multi := &journalFile{}
	if _, err := storageleveldblogdurableappend.Append(multi, 0, multiFrame); err != nil {
		t.Fatal(err)
	}
	if session, receipt, err := OpenSession(multi, multi, int64(len(multi.data)), 81, testLimits()); session != nil || err == nil || receipt.Observations != nil {
		t.Fatalf("two-event DBRI record=(%v,%+v,%v)", session, receipt, err)
	}

	inner := mustFrame(t, intent)
	inner[20] ^= 0x40 // Recompute the outer LevelDB checksum, not the DBRF checksum.
	corrupt := &journalFile{}
	if _, err := storageleveldblogdurableappend.Append(corrupt, 0, inner); err != nil {
		t.Fatal(err)
	}
	if session, receipt, err := OpenSession(corrupt, corrupt, int64(len(corrupt.data)), 81, testLimits()); session != nil || err == nil || errors.Is(err, ErrCorruptionReport) || receipt.Observations != nil {
		t.Fatalf("inner checksum corruption=(%v,%+v,%v)", session, receipt, err)
	}

	valid := &journalFile{}
	if _, err := storageleveldblogdurableappend.Append(valid, 0, mustFrame(t, intent)); err != nil {
		t.Fatal(err)
	}
	for cut := 1; cut < len(valid.data); cut++ {
		truncated := &journalFile{data: append([]byte(nil), valid.data[:cut]...)}
		if session, receipt, err := OpenSession(truncated, truncated, int64(cut), 81, testLimits()); session != nil || err == nil || receipt.Observations != nil || receipt.Pending != nil {
			t.Fatalf("truncated prefix %d=(%v,%+v,%v)", cut, session, receipt, err)
		}
	}
	trailing := &journalFile{data: append(append([]byte(nil), valid.data...), 0)}
	if session, receipt, err := OpenSession(trailing, trailing, int64(len(trailing.data)), 81, testLimits()); session != nil || err == nil || receipt.Observations != nil || receipt.Pending != nil {
		t.Fatalf("trailing byte=(%v,%+v,%v)", session, receipt, err)
	}
	zeroSlot := &journalFile{data: make([]byte, 7)}
	if session, receipt, err := OpenSession(zeroSlot, zeroSlot, 7, 81, testLimits()); session != nil || !errors.Is(err, ErrTrailingBytes) || receipt.Observations != nil {
		t.Fatalf("zero-type slot=(%v,%+v,%v)", session, receipt, err)
	}
}

func TestRecordPlanPaddingBoundaryVectors(t *testing.T) {
	for padding := int64(0); padding <= 6; padding++ {
		plan, err := storageleveldblogrecordplan.New(32768-padding, eventFrameBytes)
		if err != nil {
			t.Fatal(err)
		}
		cursor := plan.Cursor()
		first, ok := cursor.Next()
		if !ok || first.PaddingBytes != padding || first.Offset != 32768 {
			t.Fatalf("padding=%d first=%+v ok=%v", padding, first, ok)
		}
	}
	plan, err := storageleveldblogrecordplan.New(32768-7, eventFrameBytes)
	if err != nil {
		t.Fatal(err)
	}
	cursor := plan.Cursor()
	first, ok := cursor.Next()
	if !ok || first.Type != storageleveldblogfragment.First || first.PayloadLength != 0 || first.PaddingBytes != 0 {
		t.Fatalf("exact-seven planner vector=%+v ok=%v", first, ok)
	}
}

func TestCanonicalJournalPaddingAndZeroPaddingRefusal(t *testing.T) {
	file := &journalFile{}
	limits := testLimits()
	limits.MaxEvents = 4096
	limits.MaxOperations = 2048
	limits.MaxWorkUnits = 20000
	var offset int64
	var targetPadding int64 = -1
	var targetOffset int64
	var targetRecord int
	for index := 0; index < 4096; index++ {
		runID := uint64(index/2 + 1)
		identity := OperationIdentity{NamespaceToken: 91, RunID: runID, OperationID: runID, Kind: OperationCreate}
		phase, outcome := PhaseIntent, OutcomeUnknown
		if index%2 != 0 {
			phase, outcome = PhaseResult, OutcomeNoEffect
		}
		plan, err := storageleveldblogrecordplan.New(offset, eventFrameBytes)
		if err != nil {
			t.Fatal(err)
		}
		cursor := plan.Cursor()
		first, _ := cursor.Next()
		if first.PaddingBytes > 0 && targetPadding < 0 {
			targetPadding, targetOffset = first.PaddingBytes, first.PaddingOffset
			targetRecord = index
		}
		appendReceipt, appendErr := storageleveldblogdurableappend.Append(file, offset, mustFrame(t, eventFor(identity, phase, outcome)))
		if appendErr != nil || appendReceipt.End != plan.End() {
			t.Fatalf("fixture record %d=(%+v,%v) planEnd=%d", index, appendReceipt, appendErr, plan.End())
		}
		offset = plan.End()
		if targetPadding >= 0 {
			break
		}
	}
	if targetPadding < 0 {
		t.Fatal("fixture did not reach planned short trailer")
	}
	if targetPadding != 4 || targetRecord != 3230 || targetOffset != 229372 || len(file.data) != 229447 {
		t.Fatalf("canonical geometry first gap width=%d offset=%d record=%d extent=%d; want 4, 229372, 3230, 229447", targetPadding, targetOffset, targetRecord, len(file.data))
	}
	_, receipt, err := OpenSession(file, file, int64(len(file.data)), 91, limits)
	if err != nil || receipt.Pending == nil {
		t.Fatalf("zero-padding scan=(%+v,%v)", receipt, err)
	}
	if receipt.ReaderAtBytes != uint64(len(file.data))+uint64(targetPadding) || receipt.ReaderAtCalls < 2 || receipt.DecodedRecords%2 != 1 {
		t.Fatalf("padding probe accounting=%+v padding=%d size=%d", receipt, targetPadding, len(file.data))
	}
	tight := limits
	tight.MaxReadBytes = uint64(len(file.data))
	if session, refused, err := OpenSession(file, file, int64(len(file.data)), 91, tight); session != nil || !errors.Is(err, ErrReadByteLimit) || refused.ReaderAtBytes != uint64(len(file.data)) || refused.Observations != nil {
		t.Fatalf("padding read-byte cap=(%v,%+v,%v)", session, refused, err)
	}
	file.data[targetOffset] = 1
	if session, receipt, err := OpenSession(file, file, int64(len(file.data)), 91, limits); session != nil || !errors.Is(err, ErrNonzeroPadding) || receipt.Observations != nil {
		t.Fatalf("nonzero-padding refusal=(%v,%+v,%v)", session, receipt, err)
	}
}

func TestCanonicalJournalCursorRecurrence(t *testing.T) {
	var offset int64
	paddingRecords := make([]int, 0, 2)
	for index := 0; index <= 6460; index++ {
		plan, err := storageleveldblogrecordplan.New(offset, eventFrameBytes)
		if err != nil {
			t.Fatalf("record %d plan: %v", index, err)
		}
		cursor := plan.Cursor()
		first, ok := cursor.Next()
		if !ok {
			t.Fatalf("record %d has no first fragment", index)
		}
		if first.PaddingBytes != 0 && first.PaddingBytes != 4 {
			t.Fatalf("record %d reached unsupported canonical padding %d", index, first.PaddingBytes)
		}
		if first.PaddingBytes != 0 {
			paddingRecords = append(paddingRecords, index)
		}
		offset = plan.End()
	}
	if len(paddingRecords) != 2 || paddingRecords[0] != 3230 || paddingRecords[1] != 6460 {
		t.Fatalf("canonical padding recurrence positions=%v; want [3230 6460]", paddingRecords)
	}
}

func mustFrame(t *testing.T, event Event) []byte {
	t.Helper()
	frame, err := storagelsmrunintentcodec.EncodeTranscript([]Event{event}, storagelsmrunintentcodec.Limits{MaxBytes: 64, MaxEvents: 1, MaxOperations: 1})
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func FuzzJournalCreateResultRoundTrip(f *testing.F) {
	f.Add(byte(0), byte(0))
	f.Add(byte(1), byte(1))
	f.Add(byte(2), byte(4))
	f.Fuzz(func(t *testing.T, rawOutcome, count byte) {
		file := &journalFile{}
		limits := testLimits()
		limits.MaxOperations = 16
		limits.MaxEvents = 32
		session, _, err := OpenSession(file, file, 0, 99, limits)
		if err != nil {
			t.Fatal(err)
		}
		records := int(count % 8)
		var transcript []Event
		for index := 0; index < records; index++ {
			operation, _, err := session.BeginCreate()
			if err != nil {
				t.Fatal(err)
			}
			identity := operation.Identity()
			transcript = append(transcript, eventFor(identity, PhaseIntent, OutcomeUnknown))
			outcome := OutcomeUnknown
			switch (rawOutcome + byte(index)) % 3 {
			case 1:
				outcome = OutcomeCreated
			case 2:
				outcome = OutcomeNoEffect
			}
			if _, err := session.Finish(operation, outcome); err != nil {
				t.Fatal(err)
			}
			transcript = append(transcript, eventFor(identity, PhaseResult, outcome))
		}
		reopened, recovered, err := OpenSession(file, file, int64(len(file.data)), 99, limits)
		if err != nil {
			t.Fatalf("round-trip OpenSession: %v", err)
		}
		oracle, err := storagelsmrunintentreplay.Replay(99, transcript, storagelsmrunintentreplay.Limits{MaxEvents: limits.MaxEvents, MaxOperations: limits.MaxOperations})
		if err != nil {
			t.Fatal(err)
		}
		if recovered.Pending != nil || len(recovered.Observations) != len(oracle.Observations) {
			t.Fatalf("recovered=%+v oracle=%+v", recovered, oracle)
		}
		for index := range oracle.Observations {
			if recovered.Observations[index] != oracle.Observations[index] {
				t.Fatalf("observation[%d]=%+v want %+v", index, recovered.Observations[index], oracle.Observations[index])
			}
		}
		if reopened.state.cursor != int64(len(file.data)) {
			t.Fatalf("cursor=%d size=%d", reopened.state.cursor, len(file.data))
		}
	})
}

func FuzzJournalCrashPrefixAtomic(f *testing.F) {
	for _, cut := range []byte{0, 1, 6, 7, 35, 63, 70, 71} {
		f.Add(cut)
	}
	f.Fuzz(func(t *testing.T, rawCut byte) {
		full := &journalFile{}
		event := Event{Phase: PhaseIntent, Kind: OperationCreate, NamespaceToken: 31, RunID: 1, OperationID: 1, Outcome: OutcomeUnknown}
		if _, err := storageleveldblogdurableappend.Append(full, 0, mustFrame(t, event)); err != nil {
			t.Fatal(err)
		}
		cut := int(rawCut) % (len(full.data) + 1)
		prefix := &journalFile{data: append([]byte(nil), full.data[:cut]...)}
		session, receipt, err := OpenSession(prefix, prefix, int64(cut), 31, testLimits())
		if cut == 0 {
			if err != nil || session == nil || receipt.DecodedRecords != 0 || receipt.Pending != nil {
				t.Fatalf("empty prefix=(%v,%+v,%v)", session, receipt, err)
			}
			return
		}
		if cut == len(full.data) {
			if err != nil || session == nil || receipt.Pending == nil || receipt.DecodedRecords != 1 {
				t.Fatalf("complete prefix=(%v,%+v,%v)", session, receipt, err)
			}
			return
		}
		if session != nil || err == nil || receipt.Observations != nil || receipt.Pending != nil {
			t.Fatalf("torn prefix %d=(%v,%+v,%v)", cut, session, receipt, err)
		}
	})
}
