package storageleveldblivetableset

import (
	"errors"
	"io/fs"
	"sync"
	"sync/atomic"
	"testing"
)

func TestPrepareHoldsVerifiedTableUntilInstallAndInstallDoesNoFileIO(t *testing.T) {
	data := tableBytes(t, "key", "candidate")
	file := &testFile{name: "000009.ldb", data: data}
	directory := &testFS{files: map[string]*testFile{file.name: file}}
	set, err := Open(nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	candidate, err := set.Prepare(directory, binding(9, file.name, data))
	if err != nil {
		t.Fatal(err)
	}
	if _, err := set.Lookup(metadata(9, uint64(len(data))), []byte("key"), 9); err != ErrUnknownFileNumber {
		t.Fatalf("prepared table became visible before install: %v", err)
	}
	opens, reads := len(directory.opens), file.reads
	if err := set.Install(candidate); err != nil {
		t.Fatal(err)
	}
	if len(directory.opens) != opens || file.reads != reads {
		t.Fatalf("Install performed file I/O: opens %d->%d reads %d->%d", opens, len(directory.opens), reads, file.reads)
	}
	if err := candidate.Abort(); err != nil {
		t.Fatalf("Abort after install=%v", err)
	}
	if file.closes != 0 {
		t.Fatalf("installed table closed by candidate Abort: %d", file.closes)
	}
	got, err := set.Lookup(metadata(9, uint64(len(data))), []byte("key"), 9)
	if err != nil || string(got.Value) != "candidate" {
		t.Fatalf("installed table lookup=(%+v,%v)", got, err)
	}
	if err := set.Close(); err != nil {
		t.Fatal(err)
	}
	if file.closes != 1 {
		t.Fatalf("set close count=%d", file.closes)
	}
	if err := set.Install(candidate); err != ErrCandidateConsumed {
		t.Fatalf("reinstall consumed candidate error=%v", err)
	}
}

func FuzzCandidateTransitionModel(f *testing.F) {
	f.Add([]byte{0, 1, 2, 0, 3, 1})
	f.Add([]byte{3, 0, 2, 1, 0})
	f.Add([]byte{1, 1, 1})
	f.Fuzz(func(t *testing.T, actions []byte) {
		if len(actions) > 16 {
			t.Skip()
		}
		data := tableBytes(t, "key", "value")
		file := &testFile{name: "000013.ldb", data: data}
		directory := &testFS{files: map[string]*testFile{file.name: file}}
		owner, err := Open(nil, nil)
		if err != nil {
			t.Fatal(err)
		}
		other, err := Open(nil, nil)
		if err != nil {
			t.Fatal(err)
		}
		candidate, err := owner.Prepare(directory, binding(13, file.name, data))
		if err != nil {
			t.Fatal(err)
		}
		alias := candidate
		const (
			pending = iota
			installed
			aborted
		)
		model := pending
		ownerClosed := false
		readsAfterPrepare, opensAfterPrepare := file.reads, len(directory.opens)
		for position, action := range actions {
			selected := candidate
			if position%2 == 1 {
				selected = alias
			}
			switch action % 4 {
			case 0: // install in originating set
				got := owner.Install(selected)
				var want error
				switch {
				case model != pending:
					want = ErrCandidateConsumed
				case ownerClosed:
					want = fs.ErrClosed
				default:
					model = installed
				}
				if got != want {
					t.Fatalf("action %d owner install=%v, want %v", action, got, want)
				}
				if file.reads != readsAfterPrepare || len(directory.opens) != opensAfterPrepare {
					t.Fatal("Install performed file I/O")
				}
			case 1: // abort any copied alias
				if err := selected.Abort(); err != nil {
					t.Fatal(err)
				}
				if model == pending {
					model = aborted
				}
			case 2: // wrong-set attempt must leave the ticket untouched
				if err := other.Install(selected); err != ErrCandidateOwner {
					t.Fatalf("wrong-owner install=%v", err)
				}
			case 3: // close originating owner
				if err := owner.Close(); err != nil {
					t.Fatal(err)
				}
				ownerClosed = true
			}
			wantCloses := 0
			if model == aborted || (model == installed && ownerClosed) {
				wantCloses = 1
			}
			if file.closes != wantCloses {
				t.Fatalf("action %d model=%d ownerClosed=%v file closes=%d want=%d", action, model, ownerClosed, file.closes, wantCloses)
			}
		}
		if model == pending {
			if err := candidate.Abort(); err != nil {
				t.Fatal(err)
			}
			model = aborted
		}
		if err := owner.Close(); err != nil {
			t.Fatal(err)
		}
		if err := other.Close(); err != nil {
			t.Fatal(err)
		}
		if file.closes != 1 {
			t.Fatalf("final model=%d closes=%d", model, file.closes)
		}
	})
}

func TestCandidateAliasesShareAbortAndCloseResult(t *testing.T) {
	closeErr := errors.New("candidate close refused")
	data := tableBytes(t, "key", "value")
	file := &testFile{name: "000003.ldb", data: data, closeErr: closeErr}
	set, err := Open(nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	candidate, err := set.Prepare(&testFS{files: map[string]*testFile{file.name: file}}, binding(3, file.name, data))
	if err != nil {
		t.Fatal(err)
	}
	alias := candidate
	if err := alias.Abort(); err != closeErr {
		t.Fatalf("first Abort error=%v", err)
	}
	if err := candidate.Abort(); err != closeErr {
		t.Fatalf("copied Abort error=%v", err)
	}
	if file.closes != 1 {
		t.Fatalf("shared candidate closed %d times", file.closes)
	}
	if err := set.Install(candidate); err != ErrCandidateConsumed {
		t.Fatalf("install after alias abort=%v", err)
	}
	if err := set.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestCandidateForAnotherSetDoesNotGetConsumed(t *testing.T) {
	data := tableBytes(t, "key", "value")
	file := &testFile{name: "000004.ldb", data: data}
	directory := &testFS{files: map[string]*testFile{file.name: file}}
	owner, err := Open(nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	other, err := Open(nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	candidate, err := owner.Prepare(directory, binding(4, file.name, data))
	if err != nil {
		t.Fatal(err)
	}
	if err := other.Install(candidate); err != ErrCandidateOwner {
		t.Fatalf("cross-set install=%v", err)
	}
	if err := owner.Install(candidate); err != nil {
		t.Fatalf("owner install after wrong-owner refusal=%v", err)
	}
	if err := candidate.Abort(); err != nil || file.closes != 0 {
		t.Fatalf("Abort after owner adoption=(%v), closes=%d", err, file.closes)
	}
	if err := other.Close(); err != nil {
		t.Fatal(err)
	}
	if err := owner.Close(); err != nil || file.closes != 1 {
		t.Fatalf("owner close=(%v), candidate closes=%d", err, file.closes)
	}
}

func TestInstallRefusalLeavesCandidateForCallerAbort(t *testing.T) {
	data := tableBytes(t, "key", "value")
	file := &testFile{name: "000006.ldb", data: data}
	set, err := Open(nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	candidate, err := set.Prepare(&testFS{files: map[string]*testFile{file.name: file}}, binding(6, file.name, data))
	if err != nil {
		t.Fatal(err)
	}
	if err := set.Close(); err != nil {
		t.Fatal(err)
	}
	if err := set.Install(candidate); err != fs.ErrClosed {
		t.Fatalf("closed install=%v", err)
	}
	if file.closes != 0 {
		t.Fatalf("Install refusal closed caller-owned candidate: %d", file.closes)
	}
	if err := candidate.Abort(); err != nil || file.closes != 1 {
		t.Fatalf("Abort after refusal=(%v), closes=%d", err, file.closes)
	}
}

func TestConcurrentPreparedDuplicatesHaveOneCustodianAfterInstall(t *testing.T) {
	data := tableBytes(t, "key", "value")
	firstEntered, secondEntered := make(chan struct{}), make(chan struct{})
	release := make(chan struct{})
	files := []*testFile{
		{name: "000008.ldb", data: data, entered: firstEntered, release: release, blockNext: true},
		{name: "000008.ldb", data: data, entered: secondEntered, release: release, blockNext: true},
	}
	var opened atomic.Uint32
	directory := &testFS{openFn: func(string) (fs.File, error) {
		index := opened.Add(1) - 1
		return files[index], nil
	}}
	set, err := Open(nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	type result struct {
		candidate Candidate
		err       error
	}
	results := make(chan result, 2)
	for range files {
		go func() {
			candidate, err := set.Prepare(directory, binding(8, files[0].name, data))
			results <- result{candidate: candidate, err: err}
		}()
	}
	<-firstEntered
	<-secondEntered
	close(release)
	left, right := <-results, <-results
	if left.err != nil || right.err != nil {
		t.Fatalf("both Prepare calls should return candidates: (%v,%v)", left.err, right.err)
	}
	if err := set.Install(left.candidate); err != nil {
		t.Fatal(err)
	}
	if err := set.Install(right.candidate); err != ErrDuplicateFileNumber {
		t.Fatalf("duplicate candidate install=%v", err)
	}
	if err := right.candidate.Abort(); err != nil {
		t.Fatal(err)
	}
	if err := left.candidate.Abort(); err != nil {
		t.Fatalf("Abort installed candidate=%v", err)
	}
	closedBeforeSet := 0
	for _, file := range files {
		if file.closes == 1 {
			closedBeforeSet++
		} else if file.closes != 0 {
			t.Fatalf("candidate closed %d times", file.closes)
		}
	}
	if closedBeforeSet != 1 {
		t.Fatalf("aborted candidate close count=%d", closedBeforeSet)
	}
	if err := set.Close(); err != nil {
		t.Fatal(err)
	}
	for _, file := range files {
		if file.closes != 1 {
			t.Fatalf("final candidate close count=%d", file.closes)
		}
	}
}

func TestInstallAbortRaceHasExactlyOneOwner(t *testing.T) {
	for iteration := 0; iteration < 32; iteration++ {
		data := tableBytes(t, "key", "value")
		file := &testFile{name: "000011.ldb", data: data}
		set, err := Open(nil, nil)
		if err != nil {
			t.Fatal(err)
		}
		candidate, err := set.Prepare(&testFS{files: map[string]*testFile{file.name: file}}, binding(11, file.name, data))
		if err != nil {
			t.Fatal(err)
		}
		start := make(chan struct{})
		installed := make(chan error, 1)
		aborted := make(chan error, 1)
		var group sync.WaitGroup
		group.Add(2)
		go func() { defer group.Done(); <-start; installed <- set.Install(candidate) }()
		go func() { defer group.Done(); <-start; aborted <- candidate.Abort() }()
		close(start)
		installErr, abortErr := <-installed, <-aborted
		group.Wait()
		if abortErr != nil || (installErr != nil && installErr != ErrCandidateConsumed) {
			t.Fatalf("Install/Abort=(%v,%v)", installErr, abortErr)
		}
		if err := set.Close(); err != nil {
			t.Fatal(err)
		}
		if file.closes != 1 {
			t.Fatalf("Install/Abort race left close count=%d", file.closes)
		}
	}
}

func TestInstallCloseRaceLeavesEitherSetOrCallerWithCandidate(t *testing.T) {
	for iteration := 0; iteration < 32; iteration++ {
		data := tableBytes(t, "key", "value")
		file := &testFile{name: "000012.ldb", data: data}
		set, err := Open(nil, nil)
		if err != nil {
			t.Fatal(err)
		}
		candidate, err := set.Prepare(&testFS{files: map[string]*testFile{file.name: file}}, binding(12, file.name, data))
		if err != nil {
			t.Fatal(err)
		}
		start := make(chan struct{})
		installed := make(chan error, 1)
		closed := make(chan error, 1)
		go func() { <-start; installed <- set.Install(candidate) }()
		go func() { <-start; closed <- set.Close() }()
		close(start)
		installErr, closeErr := <-installed, <-closed
		if closeErr != nil || (installErr != nil && installErr != fs.ErrClosed) {
			t.Fatalf("Install/Close=(%v,%v)", installErr, closeErr)
		}
		if installErr != nil {
			if err := candidate.Abort(); err != nil {
				t.Fatal(err)
			}
		}
		if file.closes != 1 {
			t.Fatalf("Install/Close race left close count=%d", file.closes)
		}
	}
}
