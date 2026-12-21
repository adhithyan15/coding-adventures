// Package storagelsmrunintentreplay classifies typed operation evidence for
// temporary LSM runs. It has no journal, backend, or ambient I/O; callers
// supply the already trusted event values.
package storagelsmrunintentreplay

import (
	"errors"
	"math"

	storagelsmrunownershipmodel "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-ownership-model"
)

var (
	ErrInvalidNamespace = errors.New("LSM run intent replay: namespace token must be nonzero")
	ErrEventLimit       = errors.New("LSM run intent replay: event limit exceeded")
	ErrOperationLimit   = errors.New("LSM run intent replay: operation limit exceeded")
	ErrInvalidEvent     = errors.New("LSM run intent replay: invalid event shape")
	ErrInvalidIdentity  = errors.New("LSM run intent replay: invalid event identity")
	ErrOperationGap     = errors.New("LSM run intent replay: operation ID is not contiguous")
	ErrRunIDGap         = errors.New("LSM run intent replay: create run ID is not contiguous")
	ErrIntentPending    = errors.New("LSM run intent replay: a previous intent is still pending")
	ErrNoPendingIntent  = errors.New("LSM run intent replay: event has no pending intent")
	ErrStaleOperation   = errors.New("LSM run intent replay: event does not match the pending operation")
	ErrRunNotCreated    = errors.New("LSM run intent replay: cleanup target is not known-created")
	ErrRunAlreadyClean  = errors.New("LSM run intent replay: cleanup target was already acknowledged")
)

// Phase identifies one piece of evidence in the ordered transcript.
type Phase uint8

const (
	PhaseInvalid Phase = iota
	PhaseIntent
	PhaseResult
	PhaseFinalizeUnknown
)

// OperationKind binds evidence to creation or cleanup of a temporary run.
type OperationKind uint8

const (
	OperationInvalid OperationKind = iota
	OperationCreate
	OperationCleanup
)

// Outcome is the conservative result classification carried by a Result
// event. Its zero value is unresolved. Values inappropriate for an operation
// are normalized to the operation's unresolved classification.
type Outcome uint8

const (
	OutcomeUnknown Outcome = iota
	OutcomeCreated
	OutcomeNoEffect
	OutcomeAcknowledged
	OutcomeRefused
	OutcomeUncertain
)

// Event is one fixed-size item of caller-supplied protocol evidence. Intent
// and FinalizeUnknown events use OutcomeUnknown. A Result repeats the exact
// full operation identity from its intent.
type Event struct {
	Phase          Phase
	Kind           OperationKind
	NamespaceToken uint64
	RunID          uint64
	OperationID    uint64
	Outcome        Outcome
}

// Limits bound input processing and retained ownership observations. Zero is
// a valid strict cap. MaxEvents bounds every scanned scalar event; each
// admitted intent contributes at most one model record and output observation.
type Limits struct {
	MaxEvents     uint64
	MaxOperations uint64
}

// OperationIdentity is the exact namespace-scoped operation named by evidence.
type OperationIdentity struct {
	NamespaceToken uint64
	RunID          uint64
	OperationID    uint64
	Kind           OperationKind
}

// Observation is one create or cleanup classification and the corresponding
// ownership-model record. It is evidence only, never permission to delete.
type Observation struct {
	Operation OperationIdentity
	Outcome   Outcome
	Record    storagelsmrunownershipmodel.Record
}

// ReplayResult contains observations for admitted operations. A pending tail
// is conservatively observed as Unknown/Uncertain but cannot be followed by a
// new intent until the caller replays evidence containing FinalizeUnknown.
type ReplayResult struct {
	Observations   []Observation
	PendingTail    *OperationIdentity
	HasPendingTail bool
}

// Replay folds one ordered transcript atomically. Any invalid event refuses
// the complete call with a zero result. A final unmatched intent is different:
// it is returned as a conservative observation and exact pending tail, so a
// caller can wait for its result or explicitly close it with FinalizeUnknown
// in a later full replay.
func Replay(namespaceToken uint64, events []Event, limits Limits) (ReplayResult, error) {
	if namespaceToken == 0 {
		return ReplayResult{}, ErrInvalidNamespace
	}
	if uint64(len(events)) > limits.MaxEvents {
		return ReplayResult{}, ErrEventLimit
	}

	// Count actual intents before allocating state. Do not allocate from a
	// caller's large cap when its transcript has only a few operations.
	operationCount := 0
	for _, event := range events {
		if event.Phase == PhaseIntent {
			if uint64(operationCount) >= limits.MaxOperations {
				return ReplayResult{}, ErrOperationLimit
			}
			operationCount++
		}
	}
	model, err := storagelsmrunownershipmodel.New(namespaceToken, storagelsmrunownershipmodel.Limits{MaxRecords: operationCount})
	if err != nil {
		return ReplayResult{}, err
	}
	observations := make([]Observation, 0, operationCount)
	var pending *OperationIdentity
	var lastOperationID uint64
	var lastCreateRunID uint64

	// The transcript is single-flight: one intent must close by an exact
	// result or an explicit conservative finalizer before another can begin.
	// IDs advance at intent time, so a finalized or missing result still
	// consumes its original run and operation identity.
	for _, event := range events {
		identity := OperationIdentity{
			NamespaceToken: event.NamespaceToken,
			RunID:          event.RunID,
			OperationID:    event.OperationID,
			Kind:           event.Kind,
		}
		if err := validateIdentity(identity, namespaceToken); err != nil {
			return ReplayResult{}, err
		}
		switch event.Phase {
		case PhaseIntent:
			if event.Outcome != OutcomeUnknown {
				return ReplayResult{}, ErrInvalidEvent
			}
			if pending != nil {
				return ReplayResult{}, ErrIntentPending
			}
			if lastOperationID == math.MaxUint64 || identity.OperationID != lastOperationID+1 {
				return ReplayResult{}, ErrOperationGap
			}
			if identity.Kind == OperationCreate {
				if lastCreateRunID == math.MaxUint64 || identity.RunID != lastCreateRunID+1 {
					return ReplayResult{}, ErrRunIDGap
				}
			} else if err := admitCleanupTarget(model, identity); err != nil {
				return ReplayResult{}, err
			}
			copyIdentity := identity
			pending = &copyIdentity
			lastOperationID = identity.OperationID
			if identity.Kind == OperationCreate {
				lastCreateRunID = identity.RunID
			}

		case PhaseResult:
			if pending == nil {
				return ReplayResult{}, ErrNoPendingIntent
			}
			if identity != *pending {
				return ReplayResult{}, ErrStaleOperation
			}
			observation, err := classify(model, identity, normalizeOutcome(identity.Kind, event.Outcome))
			if err != nil {
				return ReplayResult{}, err
			}
			observations = append(observations, observation)
			pending = nil

		case PhaseFinalizeUnknown:
			if event.Outcome != OutcomeUnknown {
				return ReplayResult{}, ErrInvalidEvent
			}
			if pending == nil {
				return ReplayResult{}, ErrNoPendingIntent
			}
			if identity != *pending {
				return ReplayResult{}, ErrStaleOperation
			}
			outcome := OutcomeUnknown
			if identity.Kind == OperationCleanup {
				outcome = OutcomeUncertain
			}
			observation, err := classify(model, identity, outcome)
			if err != nil {
				return ReplayResult{}, err
			}
			observations = append(observations, observation)
			pending = nil

		default:
			return ReplayResult{}, ErrInvalidEvent
		}
	}

	// EOF with an open intent is only a view of this input prefix. Return its
	// conservative observation and exact tail, without inventing a result
	// event; callers can replay longer evidence into a fresh fold later.
	result := ReplayResult{Observations: observations}
	if pending != nil {
		outcome := OutcomeUnknown
		if pending.Kind == OperationCleanup {
			outcome = OutcomeUncertain
		}
		observation, err := classify(model, *pending, outcome)
		if err != nil {
			return ReplayResult{}, err
		}
		result.Observations = append(result.Observations, observation)
		copyPending := *pending
		result.PendingTail = &copyPending
		result.HasPendingTail = true
	}
	return result, nil
}

func validateIdentity(identity OperationIdentity, namespaceToken uint64) error {
	if identity.NamespaceToken == 0 || identity.RunID == 0 || identity.OperationID == 0 {
		return ErrInvalidIdentity
	}
	if identity.NamespaceToken != namespaceToken {
		return storagelsmrunownershipmodel.ErrWrongNamespace
	}
	if identity.Kind != OperationCreate && identity.Kind != OperationCleanup {
		return ErrInvalidEvent
	}
	return nil
}

func admitCleanupTarget(model *storagelsmrunownershipmodel.Model, identity OperationIdentity) error {
	record, found := model.Lookup(storagelsmrunownershipmodel.RunIdentity{
		NamespaceToken: identity.NamespaceToken,
		RunID:          identity.RunID,
	})
	if !found || record.CreateOutcome != storagelsmrunownershipmodel.CreateCreated {
		return ErrRunNotCreated
	}
	if record.CleanupOutcome == storagelsmrunownershipmodel.CleanupAcknowledged {
		return ErrRunAlreadyClean
	}
	return nil
}

func normalizeOutcome(kind OperationKind, outcome Outcome) Outcome {
	if kind == OperationCreate {
		if outcome == OutcomeCreated || outcome == OutcomeNoEffect {
			return outcome
		}
		return OutcomeUnknown
	}
	if outcome == OutcomeAcknowledged || outcome == OutcomeRefused {
		return outcome
	}
	return OutcomeUncertain
}

func classify(model *storagelsmrunownershipmodel.Model, identity OperationIdentity, outcome Outcome) (Observation, error) {
	runIdentity := storagelsmrunownershipmodel.RunIdentity{
		NamespaceToken: identity.NamespaceToken,
		RunID:          identity.RunID,
	}
	var record storagelsmrunownershipmodel.Record
	var err error
	if identity.Kind == OperationCreate {
		modelOutcome := storagelsmrunownershipmodel.CreateUnknown
		switch outcome {
		case OutcomeCreated:
			modelOutcome = storagelsmrunownershipmodel.CreateCreated
		case OutcomeNoEffect:
			modelOutcome = storagelsmrunownershipmodel.CreateNoEffect
		}
		record, err = model.ObserveCreate(runIdentity, modelOutcome)
	} else {
		modelOutcome := storagelsmrunownershipmodel.CleanupUncertain
		switch outcome {
		case OutcomeAcknowledged:
			modelOutcome = storagelsmrunownershipmodel.CleanupAcknowledged
		case OutcomeRefused:
			modelOutcome = storagelsmrunownershipmodel.CleanupRefused
		}
		record, err = model.ObserveCleanup(runIdentity, modelOutcome)
	}
	if err != nil {
		return Observation{}, err
	}
	return Observation{Operation: identity, Outcome: outcome, Record: record}, nil
}
