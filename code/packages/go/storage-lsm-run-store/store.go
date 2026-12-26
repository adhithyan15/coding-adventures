// Package storagelsmrunstore owns bounded, disposable ordered-run files behind
// a caller-supplied namespace. It does not open or name filesystem paths.
package storagelsmrunstore

import (
	"errors"
	"io"
	"io/fs"
	"math"
	"reflect"
	"sort"

	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	orderedrun "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-ordered-run"
)

var (
	ErrNilBackend          = errors.New("LSM run store: nil backend")
	ErrInvalidLimits       = errors.New("LSM run store: invalid limits")
	ErrStoreClosed         = errors.New("LSM run store: store is closed")
	ErrWriterActive        = errors.New("LSM run store: a writer is active")
	ErrAttemptLimit        = errors.New("LSM run store: attempt limit reached")
	ErrRunLimit            = errors.New("LSM run store: live run limit reached")
	ErrReaderLimit         = errors.New("LSM run store: reader limit reached")
	ErrRetainedLimit       = errors.New("LSM run store: retained byte limit reached")
	ErrIdentifierExhausted = errors.New("LSM run store: run identifiers exhausted")
	ErrUnknownID           = errors.New("LSM run store: unknown run identifier")
	ErrNotOwned            = errors.New("LSM run store: run ownership is not established")
	ErrRunUnsealed         = errors.New("LSM run store: run is not sealed")
	ErrRunOpen             = errors.New("LSM run store: run has an open handle")
	ErrNilFile             = errors.New("LSM run store: backend returned a nil file")
	ErrBackendContract     = errors.New("LSM run store: backend contract violation")
	ErrExtentMismatch      = errors.New("LSM run store: advertised extent changed")
	ErrReceiptMismatch     = errors.New("LSM run store: verified receipt changed")
	ErrReaderClosed        = errors.New("LSM run store: reader is closed")
	ErrWriterClosed        = errors.New("LSM run store: writer is closed")
)

// ID is a store-issued, monotonically increasing identifier. The backend maps
// it into its private namespace; callers cannot provide or alter a basename.
type ID uint64

// CreateOutcome is the backend's assertion about namespace effect. Unknown is
// the zero value so an omitted classification never authorizes cleanup.
type CreateOutcome uint8

const (
	CreateUnknown CreateOutcome = iota
	CreateCreated
	CreateNoEffect
)

// ReadAtCloser is one caller-owned stable view of a completed run extent.
type ReadAtCloser interface {
	io.ReaderAt
	io.Closer
}

// Backend owns the mapping from IDs to a private namespace and must be bound to
// exactly one Store; reusing it across Stores can alias their monotonic IDs.
// CreateExclusive must classify the outcome: Created establishes this ID's ownership, NoEffect
// guarantees no entry was created, and Unknown establishes neither. Any
// nonnil returned handle transfers to the store even with an error. NoEffect
// must return no handle. Open reports the exact stable extent; Remove must
// operate only on the exact ID. The store preserves all non-absence errors.
type Backend interface {
	CreateExclusive(ID) (io.WriteCloser, CreateOutcome, error)
	Open(ID) (ReadAtCloser, int64, error)
	Remove(ID) error
}

// Limits bound attempts, simultaneously retained runs, open readers, and
// aggregate retained bytes. A live incomplete or uncertain creation reserves
// the full Run.MaxRunBytes until it is removed; sealed runs account for their
// exact verified file size. MaxAttempts also bounds retained catalog metadata.
type Limits struct {
	Run              orderedrun.Limits
	MaxAttempts      uint64
	MaxRuns          uint64
	MaxOpenReaders   uint64
	MaxRetainedBytes uint64
}

// Attempt reports the ID consumed by Begin, including when Begin returns an
// error. CleanupError records a close refusal without replacing the operation
// error. NoEffect attempts consume their ID but do not occupy the run catalog.
type Attempt struct {
	ID           ID
	Outcome      CreateOutcome
	CleanupError error
}

// RunReceipt is available on Finish. Sealed is true only if the codec footer
// and the underlying handle close both succeeded.
type RunReceipt struct {
	ID           ID
	Run          orderedrun.Receipt
	Sealed       bool
	CleanupError error
}

// OpenReceipt preserves cleanup facts from one OpenWithReceipt admission.
// HandleAcquired means Backend.Open returned a nonnil handle. CloseAttempted
// records the one close attempt made after a later admission refusal; a nil
// CloseError then means that attempt returned nil. A nonnil CloseError does
// not prove that the backend released the handle.
type OpenReceipt struct {
	ID             ID
	HandleAcquired bool
	CloseAttempted bool
	CloseError     error
}

type runState uint8

const (
	runUnknown runState = iota
	runOwnedOpen
	runOwnedUnsealed
	runSealed
)

type runRecord struct {
	state       runState
	reservation uint64
	receipt     orderedrun.Receipt
	writer      *Writer
}

// Store is a caller-serialized owner. Calls through every alias must be
// non-overlapping, including Backend callbacks; callback reentry is
// unsupported. Store supports one writer at a time and bounded
// concurrent-by-lifecycle readers, but methods are not safe for concurrent
// use. Close is terminal for create/open/write operations; explicit Remove
// remains available afterward for known-owned IDs.
type Store struct {
	state *storeState
}

// storeState is the one mutable owner shared by every value copy of a
// constructed Store. Resource handles retain this state rather than the
// exported Store wrapper, which a caller can reassign.
type storeState struct {
	backend Backend
	limits  Limits

	attempts  uint64
	nextID    uint64
	exhausted bool
	liveRuns  uint64
	retained  uint64
	active    *Writer
	readers   map[ID]*RunReader
	records   map[ID]*runRecord
	closed    bool
	closeErr  error
}

// New validates limits and borrows backend for the Store lifetime. At least
// one maximum-size run must fit in the retained-byte budget.
func New(backend Backend, limits Limits) (*Store, error) {
	if absent(backend) {
		return nil, ErrNilBackend
	}
	if err := validateLimits(limits); err != nil {
		return nil, err
	}
	return &Store{state: &storeState{
		backend: backend,
		limits:  limits,
		nextID:  1,
		readers: make(map[ID]*RunReader),
		records: make(map[ID]*runRecord),
	}}, nil
}

// Begin reserves a fresh ID, run slot, and MaxRunBytes before calling the
// backend. The returned writer owns a Created handle. An Unknown outcome keeps
// its full reservation and is never removable by this store; retry uses a new
// ID. A NoEffect outcome releases the reservation but consumes the ID.
func (store *Store) Begin() (*Writer, Attempt, error) {
	if store == nil {
		return nil, Attempt{}, ErrNilBackend
	}
	state := store.state
	if state == nil {
		return nil, Attempt{}, ErrAttemptLimit
	}
	if state.closed {
		return nil, Attempt{}, ErrStoreClosed
	}
	if state.active != nil {
		return nil, Attempt{}, ErrWriterActive
	}
	if state.attempts >= state.limits.MaxAttempts {
		return nil, Attempt{}, ErrAttemptLimit
	}
	if state.liveRuns >= state.limits.MaxRuns {
		return nil, Attempt{}, ErrRunLimit
	}
	maximum := state.limits.Run.MaxRunBytes
	if maximum > state.limits.MaxRetainedBytes-state.retained {
		return nil, Attempt{}, ErrRetainedLimit
	}
	if state.exhausted || state.nextID == 0 {
		return nil, Attempt{}, ErrIdentifierExhausted
	}
	id := ID(state.nextID)
	if state.nextID == math.MaxUint64 {
		state.exhausted = true
	} else {
		state.nextID++
	}
	state.attempts++
	state.liveRuns++
	state.retained += maximum
	file, outcome, createErr := state.backend.CreateExclusive(id)
	attempt := Attempt{ID: id, Outcome: outcome}
	if absent(file) {
		file = nil
	}
	switch outcome {
	case CreateNoEffect:
		state.liveRuns--
		state.retained -= maximum
		if file != nil {
			attempt.CleanupError = file.Close()
			if createErr == nil {
				createErr = ErrBackendContract
			}
			return nil, attempt, createErr
		}
		if createErr == nil {
			createErr = ErrBackendContract
		}
		return nil, attempt, createErr
	case CreateUnknown:
		state.records[id] = &runRecord{state: runUnknown, reservation: maximum}
		if file != nil {
			attempt.CleanupError = file.Close()
		}
		if createErr == nil {
			createErr = ErrBackendContract
		}
		return nil, attempt, createErr
	case CreateCreated:
		record := &runRecord{state: runOwnedUnsealed, reservation: maximum}
		state.records[id] = record
		if createErr != nil {
			if file != nil {
				attempt.CleanupError = file.Close()
			}
			return nil, attempt, createErr
		}
		if file == nil {
			return nil, attempt, ErrNilFile
		}
		codec, err := orderedrun.NewWriter(file, state.limits.Run)
		if err != nil {
			attempt.CleanupError = file.Close()
			return nil, attempt, err
		}
		writer := &Writer{owner: state, id: id, record: record, file: file, codec: codec}
		record.state = runOwnedOpen
		record.writer = writer
		state.active = writer
		return writer, attempt, nil
	default:
		state.records[id] = &runRecord{state: runUnknown, reservation: maximum}
		if file != nil {
			attempt.CleanupError = file.Close()
		}
		if createErr != nil {
			return nil, attempt, createErr
		}
		return nil, attempt, ErrBackendContract
	}
}

// Open admits at most one reader per ID and at most MaxOpenReaders globally.
// It checks the backend's advertised extent before constructing the codec;
// terminal Next must verify an identical receipt before clean EOF is exposed.
func (store *Store) Open(id ID) (*RunReader, error) {
	reader, _, err := store.OpenWithReceipt(id)
	return reader, err
}

// OpenWithReceipt admits one reader and reports whether a backend handle was
// acquired and whether failed admission attempted to close it. Its returned
// error is the unchanged primary admission error; close refusal remains
// separate in the receipt. A successfully admitted handle is owned by the
// returned RunReader and is not closed by this method.
func (store *Store) OpenWithReceipt(id ID) (*RunReader, OpenReceipt, error) {
	receipt := OpenReceipt{ID: id}
	if store == nil {
		return nil, receipt, ErrNilBackend
	}
	state := store.state
	if state == nil {
		return nil, receipt, ErrUnknownID
	}
	if state.closed {
		return nil, receipt, ErrStoreClosed
	}
	record := state.records[id]
	if record == nil {
		return nil, receipt, ErrUnknownID
	}
	if record.state != runSealed {
		return nil, receipt, ErrRunUnsealed
	}
	if state.readers[id] != nil {
		return nil, receipt, ErrRunOpen
	}
	if uint64(len(state.readers)) >= state.limits.MaxOpenReaders {
		return nil, receipt, ErrReaderLimit
	}
	file, size, err := state.backend.Open(id)
	if absent(file) {
		file = nil
	}
	receipt.HandleAcquired = file != nil
	if err != nil {
		if file != nil {
			receipt.CloseAttempted = true
			receipt.CloseError = file.Close()
		}
		return nil, receipt, err
	}
	if file == nil {
		return nil, receipt, ErrNilFile
	}
	if size < 0 || uint64(size) != record.receipt.FileBytes {
		receipt.CloseAttempted = true
		receipt.CloseError = file.Close()
		return nil, receipt, ErrExtentMismatch
	}
	codec, err := orderedrun.Open(file, size, state.limits.Run)
	if err != nil {
		receipt.CloseAttempted = true
		receipt.CloseError = file.Close()
		return nil, receipt, err
	}
	reader := &RunReader{owner: state, id: id, record: record, file: file, codec: codec}
	state.readers[id] = reader
	return reader, receipt, nil
}

// Remove retries cleanup for one known-created ID. It never removes Unknown
// or NoEffect outcomes. A missing entry is treated as successful completion,
// which makes a retry after a lost remove acknowledgement idempotent.
func (store *Store) Remove(id ID) error {
	if store == nil {
		return ErrNilBackend
	}
	state := store.state
	if state == nil {
		return ErrUnknownID
	}
	record := state.records[id]
	if record == nil {
		return ErrUnknownID
	}
	if record.state == runUnknown {
		return ErrNotOwned
	}
	if record.state == runOwnedOpen || record.writer != nil || state.readers[id] != nil {
		return ErrRunOpen
	}
	if err := state.backend.Remove(id); err != nil && !errors.Is(err, fs.ErrNotExist) {
		return err
	}
	delete(state.records, id)
	state.liveRuns--
	state.retained -= record.reservation
	return nil
}

// Close is terminal and attempts every open descriptor exactly once, closing
// the active writer first and then readers in ascending ID order. It returns
// the first close error in that order and never writes an active writer footer.
// It does not remove files; known-owned entries remain available to explicit
// Remove afterward.
func (store *Store) Close() error {
	if store == nil {
		return nil
	}
	state := store.state
	if state == nil {
		store.state = &storeState{closed: true}
		return nil
	}
	if state.closed {
		return state.closeErr
	}
	state.closed = true
	if state.active != nil {
		writer := state.active
		state.active = nil
		writerErr := writer.closeFile()
		if writerErr != nil && state.closeErr == nil {
			state.closeErr = writerErr
		}
		writer.aborted = true
		writer.record.writer = nil
		writer.record.state = runOwnedUnsealed
	}
	readerIDs := make([]ID, 0, len(state.readers))
	for id := range state.readers {
		readerIDs = append(readerIDs, id)
	}
	sort.Slice(readerIDs, func(left, right int) bool { return readerIDs[left] < readerIDs[right] })
	for _, id := range readerIDs {
		reader := state.readers[id]
		if err := reader.closeFile(); err != nil && state.closeErr == nil {
			state.closeErr = err
		}
	}
	return state.closeErr
}

// RetainedBytes is a detached accounting snapshot. It includes the full
// conservative reservation for every incomplete or uncertain attempt.
func (store *Store) RetainedBytes() uint64 {
	if store == nil || store.state == nil {
		return 0
	}
	state := store.state
	return state.retained
}

// RemainingAttempts reports remaining MaxAttempts quota only. Other admission
// conditions can still refuse Begin; the snapshot lets a serialized scheduler
// reject a plan that cannot fit this quota before it starts.
func (store *Store) RemainingAttempts() uint64 {
	if store == nil || store.state == nil || store.state.attempts >= store.state.limits.MaxAttempts {
		return 0
	}
	state := store.state
	return state.limits.MaxAttempts - state.attempts
}

// MaxRunBytes reports the Store's full reservation for one in-progress output.
// Schedulers can use it to reserve aggregate temporary space before Begin.
func (store *Store) MaxRunBytes() uint64 {
	if store == nil || store.state == nil {
		return 0
	}
	state := store.state
	return state.limits.Run.MaxRunBytes
}

// Attempts returns the number of IDs consumed, including known-no-effect
// attempts. It never exceeds Limits.MaxAttempts.
func (store *Store) Attempts() uint64 {
	if store == nil || store.state == nil {
		return 0
	}
	state := store.state
	return state.attempts
}

// LiveRuns reports owned or uncertain entries still charged against MaxRuns.
func (store *Store) LiveRuns() uint64 {
	if store == nil || store.state == nil {
		return 0
	}
	state := store.state
	return state.liveRuns
}

func validateLimits(limits Limits) error {
	if limits.MaxAttempts == 0 || limits.MaxRuns == 0 || limits.MaxOpenReaders == 0 || limits.MaxRetainedBytes < limits.Run.MaxRunBytes {
		return ErrInvalidLimits
	}
	if limits.Run.MaxRunBytes < 40 || limits.Run.MaxRunBytes > math.MaxInt64 || limits.Run.MaxKeyBytes > internalkey.MaxEncodedKeyBytes {
		return ErrInvalidLimits
	}
	return nil
}

func absent(value any) bool {
	if value == nil {
		return true
	}
	ref := reflect.ValueOf(value)
	switch ref.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return ref.IsNil()
	default:
		return false
	}
}
