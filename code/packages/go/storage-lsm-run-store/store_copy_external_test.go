package storagelsmrunstore_test

import (
	"errors"
	"io"
	"io/fs"
	"testing"

	orderedrun "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-ordered-run"
	runstore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-store"
)

var errCopyProbeUnknown = errors.New("copy probe: ambiguous create")

type copyProbeBackend struct {
	ids      []runstore.ID
	outcomes []runstore.CreateOutcome
}

func (backend *copyProbeBackend) CreateExclusive(id runstore.ID) (io.WriteCloser, runstore.CreateOutcome, error) {
	backend.ids = append(backend.ids, id)
	outcome := runstore.CreateUnknown
	if len(backend.outcomes) > 0 {
		outcome = backend.outcomes[0]
		backend.outcomes = backend.outcomes[1:]
	}
	if outcome == runstore.CreateNoEffect {
		return nil, outcome, fs.ErrExist
	}
	return nil, outcome, errCopyProbeUnknown
}

func (*copyProbeBackend) Open(runstore.ID) (runstore.ReadAtCloser, int64, error) {
	return nil, 0, fs.ErrNotExist
}

func (*copyProbeBackend) Remove(runstore.ID) error { return fs.ErrNotExist }

func TestCopiedStoreSharesRunQuotaAndIdentifierHighWater(t *testing.T) {
	limits := runstore.Limits{
		Run:         orderedrun.Limits{MaxRunBytes: 2048, MaxEntries: 1, MaxKeyBytes: 64, MaxValueBytes: 128},
		MaxAttempts: 8, MaxRuns: 2, MaxOpenReaders: 1, MaxRetainedBytes: 4096,
	}
	backend := &copyProbeBackend{outcomes: []runstore.CreateOutcome{
		runstore.CreateUnknown, runstore.CreateNoEffect, runstore.CreateNoEffect,
		runstore.CreateUnknown, runstore.CreateUnknown,
	}}
	store, err := runstore.New(backend, limits)
	if err != nil {
		t.Fatal(err)
	}
	alias := *store

	_, first, err := store.Begin()
	if first.ID != 1 || first.Outcome != runstore.CreateUnknown || err != errCopyProbeUnknown {
		t.Fatalf("original Unknown Begin = (%+v, %v)", first, err)
	}
	for index, expectedID := range []runstore.ID{2, 3} {
		_, attempt, err := alias.Begin()
		if attempt.ID != expectedID || attempt.Outcome != runstore.CreateNoEffect || err != fs.ErrExist {
			t.Fatalf("alias NoEffect Begin %d = (%+v, %v), want ID %d", index+1, attempt, err, expectedID)
		}
	}
	_, second, err := store.Begin()
	if second.ID != 4 || second.Outcome != runstore.CreateUnknown || err != errCopyProbeUnknown {
		t.Fatalf("second original Unknown Begin = (%+v, %v), want globally fresh ID 4", second, err)
	}

	callCount := len(backend.ids)
	writer, refused, err := alias.Begin()
	if writer != nil || refused.ID != 0 || err != runstore.ErrRunLimit {
		t.Fatalf("fifth Begin = (%v, %+v, %v), want run-limit refusal before an ID", writer, refused, err)
	}
	if len(backend.ids) != callCount {
		t.Fatalf("quota refusal called Backend: IDs=%v", backend.ids)
	}
	for name, copy := range map[string]*runstore.Store{"original": store, "alias": &alias} {
		if copy.Attempts() != 4 || copy.LiveRuns() != 2 || copy.RetainedBytes() != 2*limits.Run.MaxRunBytes {
			t.Errorf("%s counters attempts=%d live=%d bytes=%d", name, copy.Attempts(), copy.LiveRuns(), copy.RetainedBytes())
		}
	}
	if got := backend.ids; len(got) != 4 || got[0] != 1 || got[1] != 2 || got[2] != 3 || got[3] != 4 {
		t.Fatalf("backend callback IDs=%v, want [1 2 3 4]", got)
	}
	if err := alias.Close(); err != nil {
		t.Fatal(err)
	}
	if err := store.Close(); err != nil {
		t.Fatal(err)
	}
}
