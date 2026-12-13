// Package storageleveldbwalretirementplan plans which captured WAL names are
// no longer selected by one committed LevelDB manifest version.
package storageleveldbwalretirementplan

import (
	"errors"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbversionscalars "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
)

var (
	// ErrMetadataNotAcknowledged means durable metadata publication was not confirmed.
	ErrMetadataNotAcknowledged = errors.New("WAL retirement plan: MANIFEST acknowledgement is absent")
	// ErrVersionNotInstalled means the committed version was not installed in memory.
	ErrVersionNotInstalled = errors.New("WAL retirement plan: committed version is not installed in memory")
	// ErrInvalidCounters means the prior and committed scalar counters are inconsistent.
	ErrInvalidCounters = errors.New("WAL retirement plan: invalid or regressed scalar counters")
	// ErrInvalidActiveWAL means the active WAL does not match the committed log counter.
	ErrInvalidActiveWAL = errors.New("WAL retirement plan: active WAL disagrees with committed counters")
	// ErrInvalidSequence means the committed sequence is below a prior or sealed cutoff.
	ErrInvalidSequence = errors.New("WAL retirement plan: committed sequence is below sealed cutoff")
	// ErrInvalidLogIdentity means a captured basename and positive log number disagree.
	ErrInvalidLogIdentity = errors.New("WAL retirement plan: captured basename and positive log number disagree")
	// ErrDuplicateLogIdentity means a captured log number or basename is repeated.
	ErrDuplicateLogIdentity = errors.New("WAL retirement plan: duplicate captured number or basename")
	// ErrRetirementOrder means captured identities are not strictly ascending by number.
	ErrRetirementOrder = errors.New("WAL retirement plan: captured logs are not strictly ascending")
	// ErrCapturedActiveWAL means the separately attested active WAL was captured for retirement.
	ErrCapturedActiveWAL = errors.New("WAL retirement plan: active WAL was included in the captured retirement set")
)

// Input is the small owner-authored projection needed after a flush commits.
// RetirementLogs and SealedSequence come from the same seal-input snapshot;
// ActiveWAL is sampled from the current writer; Prior and Committed are the
// exact scalar versions before and after the same flush. The two booleans are
// caller claims that MANIFEST Sync was acknowledged and the version was
// installed in memory. This pure planner cannot attest fabricated claims or
// physical namespace state; the caller must serialize it under the DB lease.
type Input struct {
	RetirementLogs       []storageleveldbwalcatalog.Log
	SealedSequence       uint64
	ActiveWAL            uint64
	Prior                storageleveldbversionscalars.Counters
	Committed            storageleveldbversionscalars.Counters
	MetadataAcknowledged bool
	VersionInstalled     bool
}

// Plan contains detached exact observed WAL identities. Retire may be passed
// to a later effect executor only while the same database lease is held. Keep
// contains captured names that remain selected by committed LogNumber or
// PrevLogNumber and must stay available for recovery.
type Plan struct {
	Retire []storageleveldbwalcatalog.Log
	Keep   []storageleveldbwalcatalog.Log
}

// Compose validates one owner-authored post-commit projection and identifies
// captured WAL files no longer selected by the committed manifest counters.
// It preserves the seal-input ascending order and exact observed spellings,
// and performs no filesystem operations. A later executor must recheck names
// under the same lease and treat unlink acknowledgements as uncertain until
// directory Sync succeeds.
func Compose(input Input) (Plan, error) {
	if !input.MetadataAcknowledged {
		return Plan{}, ErrMetadataNotAcknowledged
	}
	if !input.VersionInstalled {
		return Plan{}, ErrVersionNotInstalled
	}
	if input.Prior.NextFileNumber == 0 || input.Committed.NextFileNumber < input.Prior.NextFileNumber ||
		input.Committed.LogNumber < input.Prior.LogNumber || input.Committed.LogNumber == 0 ||
		input.Committed.LogNumber >= input.Committed.NextFileNumber {
		return Plan{}, ErrInvalidCounters
	}
	if input.ActiveWAL == 0 || input.ActiveWAL != input.Committed.LogNumber {
		return Plan{}, ErrInvalidActiveWAL
	}
	if input.Prior.LastSequence > storageleveldbinternalkey.MaxSequence ||
		input.Committed.LastSequence > storageleveldbinternalkey.MaxSequence ||
		input.SealedSequence > storageleveldbinternalkey.MaxSequence ||
		input.Committed.LastSequence < input.Prior.LastSequence || input.Committed.LastSequence < input.SealedSequence {
		return Plan{}, ErrInvalidSequence
	}

	byNumber := make(map[uint64]string, len(input.RetirementLogs))
	names := make([]string, len(input.RetirementLogs))
	for index, log := range input.RetirementLogs {
		parsed, err := storageleveldbfilename.Parse(log.Name)
		if log.Number == 0 || err != nil || parsed.Kind != storageleveldbfilename.Log || parsed.Number != log.Number {
			return Plan{}, ErrInvalidLogIdentity
		}
		if _, exists := byNumber[log.Number]; exists {
			return Plan{}, ErrDuplicateLogIdentity
		}
		if index > 0 && log.Number <= input.RetirementLogs[index-1].Number {
			return Plan{}, ErrRetirementOrder
		}
		if log.Number == input.ActiveWAL {
			return Plan{}, ErrCapturedActiveWAL
		}
		byNumber[log.Number] = log.Name
		names[index] = log.Name
	}

	selected, err := storageleveldbwalcatalog.Select(names, input.Committed.LogNumber, input.Committed.PrevLogNumber)
	if err != nil {
		return Plan{}, err
	}
	selectedByNumber := make(map[uint64]struct{}, len(selected))
	for _, log := range selected {
		selectedByNumber[log.Number] = struct{}{}
	}

	plan := Plan{
		Retire: make([]storageleveldbwalcatalog.Log, 0, len(input.RetirementLogs)),
		Keep:   make([]storageleveldbwalcatalog.Log, 0, len(selected)),
	}
	for _, log := range input.RetirementLogs {
		if _, keep := selectedByNumber[log.Number]; keep {
			plan.Keep = append(plan.Keep, log)
		} else {
			plan.Retire = append(plan.Retire, log)
		}
	}
	return plan, nil
}
