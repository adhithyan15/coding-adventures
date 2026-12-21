// Package storagelsmrunintentjournal stores bounded run-operation evidence as
// one DBRI event frame per LevelDB logical log record. It does not discover,
// repair, delete, or physically identify a journal file.
package storagelsmrunintentjournal

import (
	"errors"
	"io"
	"math"
	"reflect"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldblogdurableappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append"
	storageleveldblogrecordplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan"
	storageleveldblogreplaystream "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-stream"
	storagelsmrunintentcodec "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-codec"
	storagelsmrunintentreplay "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-replay"
)

var (
	ErrNilSource           = errors.New("LSM run intent journal: nil or typed-nil ReaderAt")
	ErrNilWriter           = errors.New("LSM run intent journal: nil or typed-nil SyncWriter")
	ErrNegativeFileSize    = errors.New("LSM run intent journal: negative file size")
	ErrJournalByteLimit    = errors.New("LSM run intent journal: declared journal byte limit exceeded")
	ErrReadByteLimit       = errors.New("LSM run intent journal: ReaderAt byte limit exceeded")
	ErrEventLimit          = errors.New("LSM run intent journal: event limit exceeded")
	ErrOperationLimit      = errors.New("LSM run intent journal: operation limit exceeded")
	ErrWorkLimit           = errors.New("LSM run intent journal: work limit exceeded")
	ErrCorruptionReport    = errors.New("LSM run intent journal: lower log reader reported corruption")
	ErrRecordGeometry      = errors.New("LSM run intent journal: physical record geometry mismatch")
	ErrNonzeroPadding      = errors.New("LSM run intent journal: nonzero LevelDB record padding")
	ErrTrailingBytes       = errors.New("LSM run intent journal: physical extent is not fully planned")
	ErrNilSession          = errors.New("LSM run intent journal: nil or zero Session")
	ErrSessionPoisoned     = errors.New("LSM run intent journal: session is poisoned; strict recovery required")
	ErrOperationPending    = errors.New("LSM run intent journal: an operation is already pending")
	ErrInvalidOperation    = errors.New("LSM run intent journal: operation handle is invalid for this session")
	ErrNoPendingOperation  = errors.New("LSM run intent journal: no matching pending operation")
	ErrAppendContract      = errors.New("LSM run intent journal: lower durable append receipt violates its contract")
	ErrIdentifierExhausted = errors.New("LSM run intent journal: operation or run identifier exhausted")
)

type Event = storagelsmrunintentreplay.Event
type Outcome = storagelsmrunintentreplay.Outcome
type OperationIdentity = storagelsmrunintentreplay.OperationIdentity
type Observation = storagelsmrunintentreplay.Observation
type OperationKind = storagelsmrunintentreplay.OperationKind

const (
	PhaseIntent          = storagelsmrunintentreplay.PhaseIntent
	PhaseResult          = storagelsmrunintentreplay.PhaseResult
	PhaseFinalizeUnknown = storagelsmrunintentreplay.PhaseFinalizeUnknown

	OperationCreate  = storagelsmrunintentreplay.OperationCreate
	OperationCleanup = storagelsmrunintentreplay.OperationCleanup

	OutcomeUnknown      = storagelsmrunintentreplay.OutcomeUnknown
	OutcomeCreated      = storagelsmrunintentreplay.OutcomeCreated
	OutcomeNoEffect     = storagelsmrunintentreplay.OutcomeNoEffect
	OutcomeAcknowledged = storagelsmrunintentreplay.OutcomeAcknowledged
	OutcomeRefused      = storagelsmrunintentreplay.OutcomeRefused
	OutcomeUncertain    = storagelsmrunintentreplay.OutcomeUncertain
)

const eventFrameBytes = 64

// SyncWriter is the positional writer used for an append and its Sync
// acknowledgement. The caller retains exclusive append-position ownership.
type SyncWriter interface {
	io.WriterAt
	Sync() error
}

// Limits bound declared extent, all requested ReaderAt bytes, event/operation
// counts, and named deterministic work units. Every zero cap is strict.
type Limits struct {
	MaxJournalBytes uint64
	MaxReadBytes    uint64
	MaxEvents       uint64
	MaxOperations   uint64
	MaxWorkUnits    uint64
}

// RecoveryReceipt reports work attempted while scanning this input. Its
// observations are detached evidence, never cleanup permission or proof that
// a historical append received a successful Sync acknowledgement.
type RecoveryReceipt struct {
	Observations   []Observation
	Pending        *OperationIdentity
	ReaderAtCalls  uint64
	ReaderAtBytes  uint64
	DecodedRecords uint64
	WorkUnits      uint64
}

// AppendReceipt keeps lower append progress separate from semantic progress.
// WorkUnits includes charged work even when the semantic cursor did not
// advance. LowerCallAttempted distinguishes local refusal from StageNoEffects.
type AppendReceipt struct {
	Operation          OperationIdentity
	LowerCallAttempted bool
	Lower              storageleveldblogdurableappend.Receipt
	Observation        *Observation
	WorkUnits          uint64
	Advanced           bool
	Poisoned           bool
}

// Session is a caller-serialized append handle. Value copies share one
// private state; callers must serialize non-overlapping calls across every
// copy and must not reenter from ReaderAt or SyncWriter callbacks.
type Session struct{ state *sessionState }

type sessionState struct {
	writer             SyncWriter
	namespaceToken     uint64
	limits             Limits
	cursor             int64
	events             []Event
	operations         uint64
	creates            uint64
	nextOperationID    uint64
	nextRunID          uint64
	operationExhausted bool
	runExhausted       bool
	pending            *OperationIdentity
	pendingRecovered   bool
	poisoned           bool
	work               uint64
}

// Operation is an exact pending intent handle issued by one Session owner.
// Its fields are private so a caller cannot manufacture a resumable handle.
type Operation struct {
	identity OperationIdentity
	owner    *sessionState
}

// Identity returns a detached scalar tuple for receipts and diagnostics.
func (operation Operation) Identity() OperationIdentity { return operation.identity }

// OpenSession strictly scans the complete stable file view and returns a
// serialized append session positioned at its verified physical end. It does
// not Sync or write during recovery.
func OpenSession(source io.ReaderAt, writer SyncWriter, fileSize int64, namespaceToken uint64, limits Limits) (*Session, RecoveryReceipt, error) {
	var receipt RecoveryReceipt
	if absent(source) {
		return nil, receipt, ErrNilSource
	}
	if absent(writer) {
		return nil, receipt, ErrNilWriter
	}
	if namespaceToken == 0 {
		return nil, receipt, storagelsmrunintentreplay.ErrInvalidNamespace
	}
	if fileSize < 0 {
		return nil, receipt, ErrNegativeFileSize
	}
	declared := uint64(fileSize)
	if declared > limits.MaxJournalBytes {
		return nil, receipt, ErrJournalByteLimit
	}
	if declared > limits.MaxReadBytes {
		return nil, receipt, ErrReadByteLimit
	}

	budget := &readBudget{source: source, maxBytes: limits.MaxReadBytes, maxWork: limits.MaxWorkUnits}
	reader, err := storageleveldblogreplaystream.NewWithReportPolicy(budget, fileSize, eventFrameBytes, func(storageleveldblogreplaystream.Report) error {
		return ErrCorruptionReport
	})
	if err != nil {
		return nil, recoveryReceipt(receipt, budget), err
	}

	events := make([]Event, 0)
	var operationCount uint64
	var end int64
	for {
		record, more, nextErr := reader.Next()
		if nextErr != nil {
			return nil, recoveryReceipt(receipt, budget), nextErr
		}
		if !more {
			break
		}
		if uint64(len(events)) >= limits.MaxEvents || len(events) == int(^uint(0)>>1) {
			return nil, recoveryReceipt(receipt, budget), ErrEventLimit
		}
		plan, planErr := storageleveldblogrecordplan.New(end, eventFrameBytes)
		if planErr != nil {
			return nil, recoveryReceipt(receipt, budget), planErr
		}
		cursor := plan.Cursor()
		first, ok := cursor.Next()
		if !ok || record.Offset != first.Offset || int64(len(record.Bytes)) != eventFrameBytes {
			return nil, recoveryReceipt(receipt, budget), ErrRecordGeometry
		}
		if first.PaddingBytes > 0 {
			var padding [6]byte
			gap := padding[:int(first.PaddingBytes)]
			if readErr := storageexactreadat.Read(budget, gap, first.PaddingOffset); readErr != nil {
				return nil, recoveryReceipt(receipt, budget), readErr
			}
			for _, value := range gap {
				if value != 0 {
					return nil, recoveryReceipt(receipt, budget), ErrNonzeroPadding
				}
			}
		}
		if !budget.consumeWork(1) {
			return nil, recoveryReceipt(receipt, budget), ErrWorkLimit
		}
		decoded, decodeErr := storagelsmrunintentcodec.DecodeTranscript(record.Bytes, storagelsmrunintentcodec.Limits{
			MaxBytes: eventFrameBytes, MaxEvents: 1, MaxOperations: limits.MaxOperations - operationCount,
		})
		if decodeErr != nil {
			return nil, recoveryReceipt(receipt, budget), decodeErr
		}
		if len(decoded) != 1 {
			return nil, recoveryReceipt(receipt, budget), ErrRecordGeometry
		}
		if decoded[0].Phase == PhaseIntent {
			if operationCount >= limits.MaxOperations {
				return nil, recoveryReceipt(receipt, budget), ErrOperationLimit
			}
			operationCount++
		}
		events = append(events, decoded[0])
		end = plan.End()
		actualEnd, hasActualEnd := reader.LastRecordEnd()
		if !hasActualEnd || actualEnd != end {
			return nil, recoveryReceipt(receipt, budget), ErrRecordGeometry
		}
		if end > fileSize {
			return nil, recoveryReceipt(receipt, budget), ErrTrailingBytes
		}
		receipt.DecodedRecords++
	}

	lastEnd, hasLast := reader.LastRecordEnd()
	if end != fileSize || (fileSize == 0 && hasLast) || (fileSize != 0 && (!hasLast || lastEnd != fileSize)) {
		return nil, recoveryReceipt(receipt, budget), ErrTrailingBytes
	}
	if !budget.consumeWork(uint64(len(events))) {
		return nil, recoveryReceipt(receipt, budget), ErrWorkLimit
	}
	replayed, replayErr := storagelsmrunintentreplay.Replay(namespaceToken, events, storagelsmrunintentreplay.Limits{
		MaxEvents: limits.MaxEvents, MaxOperations: limits.MaxOperations,
	})
	if replayErr != nil {
		return nil, recoveryReceipt(receipt, budget), replayErr
	}
	state := &sessionState{
		writer: writer, namespaceToken: namespaceToken, limits: limits,
		cursor: end, events: events, operations: operationCount, work: budget.work,
		nextOperationID: operationCount + 1, nextRunID: 1,
	}
	for _, event := range events {
		if event.Phase == PhaseIntent && event.Kind == OperationCreate {
			state.creates++
		}
	}
	if replayed.HasPendingTail && replayed.PendingTail != nil {
		pending := *replayed.PendingTail
		state.pending = &pending
		state.pendingRecovered = true
	}
	if operationCount == math.MaxUint64 {
		state.operationExhausted = true
	} else {
		state.nextOperationID = operationCount + 1
	}
	if state.creates == math.MaxUint64 {
		state.runExhausted = true
	} else {
		state.nextRunID = state.creates + 1
	}
	receipt.Observations = cloneObservations(replayed.Observations)
	if replayed.PendingTail != nil {
		pending := *replayed.PendingTail
		receipt.Pending = &pending
	}
	return &Session{state: state}, recoveryReceipt(receipt, budget), nil
}

// BeginCreate durably appends an intent for the next contiguous journal-local
// run-evidence ID. It does not prove a mapping to a future Store ID.
func (session *Session) BeginCreate() (Operation, AppendReceipt, error) {
	state, err := sessionStateOf(session)
	if err != nil {
		return Operation{}, AppendReceipt{}, err
	}
	if state.poisoned {
		return Operation{}, AppendReceipt{Poisoned: true}, ErrSessionPoisoned
	}
	if state.pending != nil {
		return Operation{}, AppendReceipt{}, ErrOperationPending
	}
	if state.operationExhausted || state.runExhausted {
		return Operation{}, AppendReceipt{}, ErrIdentifierExhausted
	}
	identity := OperationIdentity{NamespaceToken: state.namespaceToken, RunID: state.nextRunID, OperationID: state.nextOperationID, Kind: OperationCreate}
	event := eventFor(identity, PhaseIntent, OutcomeUnknown)
	receipt, _, err := session.appendEvent(event)
	if err != nil || !receipt.Advanced {
		return Operation{}, receipt, err
	}
	state.pending = identityPointer(identity)
	state.pendingRecovered = false
	state.operations++
	state.creates++
	if state.nextOperationID == math.MaxUint64 {
		state.operationExhausted = true
	} else {
		state.nextOperationID++
	}
	if state.nextRunID == math.MaxUint64 {
		state.runExhausted = true
	} else {
		state.nextRunID++
	}
	return Operation{identity: identity, owner: state}, receipt, nil
}

// BeginCleanup durably appends an intent for an exact run whose replayed
// evidence establishes creation and does not acknowledge cleanup.
func (session *Session) BeginCleanup(runID uint64) (Operation, AppendReceipt, error) {
	state, err := sessionStateOf(session)
	if err != nil {
		return Operation{}, AppendReceipt{}, err
	}
	if state.poisoned {
		return Operation{}, AppendReceipt{Poisoned: true}, ErrSessionPoisoned
	}
	if state.pending != nil {
		return Operation{}, AppendReceipt{}, ErrOperationPending
	}
	if state.operationExhausted {
		return Operation{}, AppendReceipt{}, ErrIdentifierExhausted
	}
	identity := OperationIdentity{NamespaceToken: state.namespaceToken, RunID: runID, OperationID: state.nextOperationID, Kind: OperationCleanup}
	returned, replayed, err := session.appendEvent(eventFor(identity, PhaseIntent, OutcomeUnknown))
	if err != nil || !returned.Advanced {
		return Operation{}, returned, err
	}
	state.pending = identityPointer(identity)
	state.pendingRecovered = false
	state.operations++
	if state.nextOperationID == math.MaxUint64 {
		state.operationExhausted = true
	} else {
		state.nextOperationID++
	}
	_ = replayed // Intent appends expose no outcome observation.
	return Operation{identity: identity, owner: state}, returned, nil
}

// Finish durably appends the exact result for an active operation handle.
func (session *Session) Finish(operation Operation, outcome Outcome) (AppendReceipt, error) {
	state, err := sessionStateOf(session)
	if err != nil {
		return AppendReceipt{}, err
	}
	if state.poisoned {
		return AppendReceipt{Poisoned: true}, ErrSessionPoisoned
	}
	if !validHandle(state, operation) || state.pendingRecovered {
		return AppendReceipt{}, ErrInvalidOperation
	}
	if state.pending == nil || *state.pending != operation.identity {
		return AppendReceipt{}, ErrNoPendingOperation
	}
	if !validOutcome(operation.identity.Kind, outcome) {
		return AppendReceipt{}, storagelsmrunintentreplay.ErrInvalidEvent
	}
	receipt, replayed, err := session.appendEvent(eventFor(operation.identity, PhaseResult, outcome))
	if err != nil || !receipt.Advanced {
		return receipt, err
	}
	state.pending = nil
	state.pendingRecovered = false
	attachLastObservation(&receipt, replayed)
	return receipt, nil
}

// FinalizeUnknown durably closes an active operation as conservative
// Unknown/Uncertain evidence. It does not assert what happened physically.
func (session *Session) FinalizeUnknown(operation Operation) (AppendReceipt, error) {
	state, err := sessionStateOf(session)
	if err != nil {
		return AppendReceipt{}, err
	}
	if state.poisoned {
		return AppendReceipt{Poisoned: true}, ErrSessionPoisoned
	}
	if !validHandle(state, operation) || state.pendingRecovered {
		return AppendReceipt{}, ErrInvalidOperation
	}
	return session.finalizeIdentity(operation.identity)
}

// FinalizePendingUnknown closes only the exact pending tuple returned by cold
// recovery. It never creates a resumable Operation handle.
func (session *Session) FinalizePendingUnknown(pending OperationIdentity) (AppendReceipt, error) {
	state, err := sessionStateOf(session)
	if err != nil {
		return AppendReceipt{}, err
	}
	if state.poisoned {
		return AppendReceipt{Poisoned: true}, ErrSessionPoisoned
	}
	if !state.pendingRecovered || state.pending == nil || *state.pending != pending {
		return AppendReceipt{}, ErrNoPendingOperation
	}
	return session.finalizeIdentity(pending)
}

func (session *Session) finalizeIdentity(identity OperationIdentity) (AppendReceipt, error) {
	state := session.state
	if state.pending == nil || *state.pending != identity {
		return AppendReceipt{}, ErrNoPendingOperation
	}
	receipt, replayed, err := session.appendEvent(eventFor(identity, PhaseFinalizeUnknown, OutcomeUnknown))
	if err != nil || !receipt.Advanced {
		return receipt, err
	}
	state.pending = nil
	state.pendingRecovered = false
	attachLastObservation(&receipt, replayed)
	return receipt, nil
}

func (session *Session) appendEvent(event Event) (AppendReceipt, *storagelsmrunintentreplay.ReplayResult, error) {
	return session.appendEventWith(event, storageleveldblogdurableappend.Append)
}

func (session *Session) appendEventWith(event Event, appendFn func(storageleveldblogdurableappend.SyncWriter, int64, []byte) (storageleveldblogdurableappend.Receipt, error)) (AppendReceipt, *storagelsmrunintentreplay.ReplayResult, error) {
	state := session.state
	receipt := AppendReceipt{Operation: identityFromEvent(event)}
	if appendFn == nil {
		return receipt, nil, ErrAppendContract
	}
	if state.poisoned {
		receipt.Poisoned = true
		return receipt, nil, ErrSessionPoisoned
	}
	if len(state.events) == int(^uint(0)>>1) || uint64(len(state.events)) >= state.limits.MaxEvents {
		return receipt, nil, ErrEventLimit
	}
	if event.Phase == PhaseIntent && state.operations >= state.limits.MaxOperations {
		return receipt, nil, ErrOperationLimit
	}
	plan, err := storageleveldblogrecordplan.New(state.cursor, eventFrameBytes)
	if err != nil {
		return receipt, nil, err
	}
	plannedEnd := plan.End()
	if plannedEnd < state.cursor || uint64(plannedEnd) > state.limits.MaxJournalBytes {
		return receipt, nil, ErrJournalByteLimit
	}
	candidateCount := uint64(len(state.events)) + 1
	workNeed := candidateCount + 2 // one encode, each replay visit, one append
	if workNeed < candidateCount || workNeed > state.limits.MaxWorkUnits-state.work {
		return receipt, nil, ErrWorkLimit
	}
	candidate := make([]Event, len(state.events)+1)
	copy(candidate, state.events)
	candidate[len(state.events)] = event
	if !consumeStateWork(state, candidateCount) {
		return receipt, nil, ErrWorkLimit
	}
	replayed, err := storagelsmrunintentreplay.Replay(state.namespaceToken, candidate, storagelsmrunintentreplay.Limits{
		MaxEvents: state.limits.MaxEvents, MaxOperations: state.limits.MaxOperations,
	})
	receipt.WorkUnits += candidateCount
	if err != nil {
		return receipt, nil, err
	}
	if !consumeStateWork(state, 1) {
		return receipt, nil, ErrWorkLimit
	}
	frame, err := storagelsmrunintentcodec.EncodeTranscript([]Event{event}, storagelsmrunintentcodec.Limits{
		MaxBytes: eventFrameBytes, MaxEvents: 1, MaxOperations: 1,
	})
	receipt.WorkUnits++
	if err != nil {
		return receipt, nil, err
	}
	if !consumeStateWork(state, 1) {
		return receipt, nil, ErrWorkLimit
	}
	receipt.LowerCallAttempted = true
	lower, appendErr := appendFn(state.writer, state.cursor, frame)
	receipt.Lower = lower
	receipt.WorkUnits++
	switch lower.Stage {
	case storageleveldblogdurableappend.StageNoEffects:
		if lower.End != 0 {
			state.poisoned = true
			receipt.Poisoned = true
			return receipt, nil, ErrAppendContract
		}
		if appendErr == nil {
			return receipt, nil, ErrAppendContract
		}
		return receipt, nil, appendErr
	case storageleveldblogdurableappend.StageWriteAttempted, storageleveldblogdurableappend.StageSyncUncertain:
		state.poisoned = true
		receipt.Poisoned = true
		if appendErr != nil {
			return receipt, nil, appendErr
		}
		return receipt, nil, ErrAppendContract
	case storageleveldblogdurableappend.StageDurable:
		if appendErr != nil || lower.End != plannedEnd {
			state.poisoned = true
			receipt.Poisoned = true
			if appendErr != nil {
				return receipt, nil, appendErr
			}
			return receipt, nil, ErrAppendContract
		}
	default:
		state.poisoned = true
		receipt.Poisoned = true
		if appendErr != nil {
			return receipt, nil, appendErr
		}
		return receipt, nil, ErrAppendContract
	}
	state.cursor = plannedEnd
	state.events = candidate
	receipt.Advanced = true
	return receipt, &replayed, nil
}

type readBudget struct {
	source   io.ReaderAt
	maxBytes uint64
	maxWork  uint64
	calls    uint64
	bytes    uint64
	work     uint64
}

func (reader *readBudget) ReadAt(destination []byte, offset int64) (int, error) {
	length := uint64(len(destination))
	if length > reader.maxBytes-reader.bytes {
		return 0, ErrReadByteLimit
	}
	if reader.calls == math.MaxUint64 || reader.work == reader.maxWork {
		return 0, ErrWorkLimit
	}
	reader.calls++
	reader.bytes += length
	reader.work++
	return reader.source.ReadAt(destination, offset)
}

func (reader *readBudget) consumeWork(units uint64) bool {
	if units > reader.maxWork-reader.work {
		return false
	}
	reader.work += units
	return true
}

func recoveryReceipt(receipt RecoveryReceipt, budget *readBudget) RecoveryReceipt {
	if budget != nil {
		receipt.ReaderAtCalls = budget.calls
		receipt.ReaderAtBytes = budget.bytes
		receipt.WorkUnits = budget.work
	}
	return receipt
}

func sessionStateOf(session *Session) (*sessionState, error) {
	if session == nil || session.state == nil {
		return nil, ErrNilSession
	}
	return session.state, nil
}

func validHandle(state *sessionState, operation Operation) bool {
	return operation.owner == state &&
		operation.identity.NamespaceToken == state.namespaceToken &&
		operation.identity.RunID != 0 && operation.identity.OperationID != 0 &&
		(operation.identity.Kind == OperationCreate || operation.identity.Kind == OperationCleanup)
}

func validOutcome(kind OperationKind, outcome Outcome) bool {
	if kind == OperationCreate {
		return outcome == OutcomeUnknown || outcome == OutcomeCreated || outcome == OutcomeNoEffect
	}
	return kind == OperationCleanup && (outcome == OutcomeUnknown || outcome == OutcomeAcknowledged || outcome == OutcomeRefused || outcome == OutcomeUncertain)
}

func eventFor(identity OperationIdentity, phase storagelsmrunintentreplay.Phase, outcome Outcome) Event {
	return Event{
		Phase: phase, Kind: identity.Kind, NamespaceToken: identity.NamespaceToken,
		RunID: identity.RunID, OperationID: identity.OperationID, Outcome: outcome,
	}
}

func identityFromEvent(event Event) OperationIdentity {
	return OperationIdentity{
		NamespaceToken: event.NamespaceToken, RunID: event.RunID,
		OperationID: event.OperationID, Kind: event.Kind,
	}
}

func identityPointer(identity OperationIdentity) *OperationIdentity {
	copy := identity
	return &copy
}

func consumeStateWork(state *sessionState, units uint64) bool {
	if units > state.limits.MaxWorkUnits-state.work {
		return false
	}
	state.work += units
	return true
}

func attachLastObservation(receipt *AppendReceipt, replayed *storagelsmrunintentreplay.ReplayResult) {
	if replayed == nil || len(replayed.Observations) == 0 {
		return
	}
	observation := replayed.Observations[len(replayed.Observations)-1]
	receipt.Observation = &observation
}

func cloneObservations(observations []Observation) []Observation {
	if len(observations) == 0 {
		return nil
	}
	detached := make([]Observation, len(observations))
	copy(detached, observations)
	return detached
}

func absent(value any) bool {
	if value == nil {
		return true
	}
	reflected := reflect.ValueOf(value)
	switch reflected.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice, reflect.UnsafePointer:
		return reflected.IsNil()
	default:
		return false
	}
}
