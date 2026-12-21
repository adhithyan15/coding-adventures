// Package storagelsmrunownershipmodel folds caller-admitted temporary-run
// evidence into a bounded, pure state model. It does not touch a Store,
// namespace backend, directory, file, or cleanup operation.
package storagelsmrunownershipmodel

import (
	"errors"
	"sort"
)

var (
	ErrNilModel            = errors.New("LSM run ownership model: nil model")
	ErrInvalidLimits       = errors.New("LSM run ownership model: invalid limits")
	ErrInvalidNamespace    = errors.New("LSM run ownership model: namespace token must be nonzero")
	ErrInvalidRunID        = errors.New("LSM run ownership model: run ID must be nonzero")
	ErrWrongNamespace      = errors.New("LSM run ownership model: evidence belongs to another namespace")
	ErrRunIDGap            = errors.New("LSM run ownership model: create evidence skipped a run ID")
	ErrDuplicateRunID      = errors.New("LSM run ownership model: run ID was already admitted")
	ErrRecordCapacity      = errors.New("LSM run ownership model: record capacity reached")
	ErrUnknownRunID        = errors.New("LSM run ownership model: run ID has no admitted creation evidence")
	ErrCleanupNotOwned     = errors.New("LSM run ownership model: creation evidence does not establish cleanup ownership")
	ErrCleanupAcknowledged = errors.New("LSM run ownership model: cleanup was already acknowledged")
)

// RunIdentity is the exact logical identity named by one run attempt.
// NamespaceToken is caller-supplied and is not a cryptographic or physical
// identity proof. RunID is the Store-local monotonically issued identifier.
type RunIdentity struct {
	NamespaceToken uint64
	RunID          uint64
}

// CreateOutcome is domain evidence supplied to the model. Unknown is the zero
// value so omitted and out-of-range classifications remain unresolved.
type CreateOutcome uint8

const (
	CreateUnknown CreateOutcome = iota
	CreateCreated
	CreateNoEffect
)

// CleanupOutcome is the caller's classification of one exact-ID cleanup
// result. The zero value is not an acknowledgment.
type CleanupOutcome uint8

const (
	CleanupUncertain CleanupOutcome = iota
	CleanupNotAttempted
	CleanupRefused
	CleanupAcknowledged
)

// Record preserves one consumed Store ID forever in this model, including
// no-effect, unresolved, and cleaned identities. Keeping tombstones prevents
// an admitted identity from being reused while stale evidence may reappear.
type Record struct {
	Identity       RunIdentity
	CreateOutcome  CreateOutcome
	CleanupOutcome CleanupOutcome
}

// Limits bound retained creation records and tombstones. Cleanup observations
// update an existing record and do not consume record capacity.
type Limits struct {
	MaxRecords int
}

// Model is a caller-serialized handle to one state fold for one Store
// lifetime. Copying a Model copies the handle, not the state: all value copies
// share their namespace, limits, high-water mark, and records. Callers must
// serialize transitions across every copy. Its namespace token must be fresh
// whenever evidence or cleanup retries from an earlier Store lifetime may
// reappear. The model checks equality, not freshness. It retains no event
// transcript; callers bound replay work.
type Model struct{ state *modelState }

// modelState keeps the issuance cursor beside the map it protects. Storing a
// map on Model while keeping highWater as a Model scalar would let a value
// copy share records but retain a stale cursor, reopening an ID and replacing
// a tombstone.
type modelState struct {
	namespaceToken uint64
	limits         Limits
	highWater      uint64
	records        map[uint64]Record
}

// New binds a model to one caller-supplied Store-lifetime token. A zero record
// cap is useful for testing and refuses all creation evidence. The record map
// grows only as admitted evidence arrives.
func New(namespaceToken uint64, limits Limits) (*Model, error) {
	if namespaceToken == 0 {
		return nil, ErrInvalidNamespace
	}
	if limits.MaxRecords < 0 {
		return nil, ErrInvalidLimits
	}
	return &Model{
		state: &modelState{
			namespaceToken: namespaceToken,
			limits:         limits,
			records:        make(map[uint64]Record),
		},
	}, nil
}

// ObserveCreate admits one Store-issued ID in contiguous issuance order.
// Created, NoEffect, and Unknown all consume the ID and retain a record. An
// unrecognized domain value is normalized to Unknown. A gap or capacity
// refusal leaves the model unchanged and says nothing about physical effects.
func (model *Model) ObserveCreate(identity RunIdentity, outcome CreateOutcome) (Record, error) {
	if model == nil || model.state == nil {
		return Record{}, ErrNilModel
	}
	state := model.state
	if err := model.validateIdentity(identity); err != nil {
		return Record{}, err
	}
	if identity.RunID <= state.highWater {
		return Record{}, ErrDuplicateRunID
	}
	if identity.RunID != state.highWater+1 {
		return Record{}, ErrRunIDGap
	}
	if len(state.records) >= state.limits.MaxRecords {
		return Record{}, ErrRecordCapacity
	}

	record := Record{
		Identity:       identity,
		CreateOutcome:  normalizeCreateOutcome(outcome),
		CleanupOutcome: CleanupNotAttempted,
	}
	state.records[identity.RunID] = record
	state.highWater = identity.RunID
	return record, nil
}

// ObserveCleanup applies one result for an exact known-created identity.
// Refused and Uncertain preserve the created record for an exact retry;
// Acknowledged leaves a permanent tombstone. Unknown, no-effect, foreign, and
// already acknowledged identities cannot be used to alter cleanup state.
func (model *Model) ObserveCleanup(identity RunIdentity, outcome CleanupOutcome) (Record, error) {
	if model == nil || model.state == nil {
		return Record{}, ErrNilModel
	}
	state := model.state
	if err := model.validateIdentity(identity); err != nil {
		return Record{}, err
	}
	record, exists := state.records[identity.RunID]
	if !exists {
		return Record{}, ErrUnknownRunID
	}
	if record.CreateOutcome != CreateCreated {
		return Record{}, ErrCleanupNotOwned
	}
	if record.CleanupOutcome == CleanupAcknowledged {
		return Record{}, ErrCleanupAcknowledged
	}

	record.CleanupOutcome = normalizeCleanupOutcome(outcome)
	state.records[identity.RunID] = record
	return record, nil
}

// Lookup returns one detached record only when the exact namespace token and
// run ID match. A foreign namespace is indistinguishable from an absent key.
func (model *Model) Lookup(identity RunIdentity) (Record, bool) {
	if model == nil || model.state == nil || identity.NamespaceToken != model.state.namespaceToken || identity.RunID == 0 {
		return Record{}, false
	}
	record, exists := model.state.records[identity.RunID]
	return record, exists
}

// Snapshot returns a detached ascending-ID copy bounded by MaxRecords.
func (model *Model) Snapshot() []Record {
	if model == nil || model.state == nil || len(model.state.records) == 0 {
		return nil
	}
	records := make([]Record, 0, len(model.state.records))
	for _, record := range model.state.records {
		records = append(records, record)
	}
	sort.Slice(records, func(left, right int) bool {
		return records[left].Identity.RunID < records[right].Identity.RunID
	})
	return records
}

// NamespaceToken identifies the one namespace/incarnation accepted here.
func (model *Model) NamespaceToken() uint64 {
	if model == nil || model.state == nil {
		return 0
	}
	return model.state.namespaceToken
}

// HighWatermark reports the greatest contiguous create ID admitted so far.
func (model *Model) HighWatermark() uint64 {
	if model == nil || model.state == nil {
		return 0
	}
	return model.state.highWater
}

// RecordCount reports retained creation identities, including tombstones.
func (model *Model) RecordCount() int {
	if model == nil || model.state == nil {
		return 0
	}
	return len(model.state.records)
}

func (model *Model) validateIdentity(identity RunIdentity) error {
	if model == nil || model.state == nil {
		return ErrNilModel
	}
	if identity.NamespaceToken == 0 {
		return ErrInvalidNamespace
	}
	if identity.RunID == 0 {
		return ErrInvalidRunID
	}
	if identity.NamespaceToken != model.state.namespaceToken {
		return ErrWrongNamespace
	}
	return nil
}

func normalizeCreateOutcome(outcome CreateOutcome) CreateOutcome {
	switch outcome {
	case CreateCreated, CreateNoEffect:
		return outcome
	default:
		return CreateUnknown
	}
}

func normalizeCleanupOutcome(outcome CleanupOutcome) CleanupOutcome {
	switch outcome {
	case CleanupRefused, CleanupAcknowledged:
		return outcome
	default:
		return CleanupUncertain
	}
}
