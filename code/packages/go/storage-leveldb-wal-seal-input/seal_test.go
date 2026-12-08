package storageleveldbwalsealinput

import (
	"errors"
	"fmt"
	"testing"

	storageleveldbheldwalwriter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-wal-writer"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalcatalogrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
	storagelsmmergefrozenruns "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-merge-frozen-runs"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

func logRun(number uint64, name, value string, sequence uint64) storageleveldbwalcatalogrecovery.Run {
	table := storagelsmversionedmemtable.New()
	if value != "" {
		if err := table.Put([]byte("same"), []byte(value), sequence); err != nil {
			panic(err)
		}
	}
	return storageleveldbwalcatalogrecovery.Run{
		Log:  storageleveldbwalcatalog.Log{Number: number, Name: name},
		File: storageleveldbwalfilerecovery.Recovered{Run: table.Freeze()},
	}
}

func TestComposePreservesActiveFirstAndNewestWALTiePrecedence(t *testing.T) {
	active := storagelsmversionedmemtable.New()
	recovered := storagelsmversionedmemtable.New()
	if err := active.Put([]byte("same"), []byte("active"), 5); err != nil {
		t.Fatal(err)
	}
	if err := recovered.Put([]byte("same"), []byte("recovered"), 5); err != nil {
		t.Fatal(err)
	}
	older := storageleveldbwalcatalogrecovery.Recovered{Runs: []storageleveldbwalcatalogrecovery.Run{
		logRun(3, "000003.log", "old", 5),
		logRun(7, "000007.log", "newer", 5),
	}}
	got, err := Compose(storageleveldbwalcatalog.Log{Number: 9, Name: "000009.log"}, storageleveldbheldwalwriter.FrozenRuns{
		Active: active.Freeze(), Recovered: recovered.Freeze(), LastSequence: 8,
	}, older)
	if err != nil {
		t.Fatal(err)
	}
	if got.LastSequence != 8 || len(got.Runs) != 4 || len(got.RetirementLogs) != 3 {
		t.Fatalf("input shape: cutoff=%d runs=%d retired=%d", got.LastSequence, len(got.Runs), len(got.RetirementLogs))
	}
	for index, want := range []string{"active", "recovered", "newer", "old"} {
		entry, ok := got.Runs[index].EntryAt(0)
		if !ok || string(entry.Value) != want {
			t.Fatalf("run[%d]=%q,%v want %q", index, entry.Value, ok, want)
		}
	}
	if got.RetirementLogs[0].Number != 3 || got.RetirementLogs[1].Number != 7 || got.RetirementLogs[2].Number != 9 {
		t.Fatalf("retirement identity order=%+v", got.RetirementLogs)
	}
	merged, err := storagelsmmergefrozenruns.NewCursor(got.Runs)
	if err != nil {
		t.Fatal(err)
	}
	entry, ok := merged.Next()
	if !ok || string(entry.Value) != "active" {
		t.Fatalf("exact-key merge winner=%q,%v; want active segment", entry.Value, ok)
	}
}

func TestComposeRetainsEmptyPhysicalLogsAndDetachedIdentitySlice(t *testing.T) {
	older := storageleveldbwalcatalogrecovery.Recovered{Runs: []storageleveldbwalcatalogrecovery.Run{
		logRun(2, "000002.log", "", 0),
		logRun(4, "000004.log", "", 0),
	}}
	got, err := Compose(storageleveldbwalcatalog.Log{Number: 8, Name: "000008.log"}, storageleveldbheldwalwriter.FrozenRuns{}, older)
	if err != nil {
		t.Fatal(err)
	}
	if len(got.RetirementLogs) != 3 || len(got.Runs) != 4 {
		t.Fatalf("empty identities lost: runs=%d logs=%+v", len(got.Runs), got.RetirementLogs)
	}
	older.Runs[0].Log.Name = "mutated.log"
	if got.RetirementLogs[0].Name != "000002.log" {
		t.Fatalf("retirement slice aliases caller: %+v", got.RetirementLogs)
	}
}

func TestComposeCountsEmptyRunsAtStandaloneCursorCap(t *testing.T) {
	makeOlder := func(count int) storageleveldbwalcatalogrecovery.Recovered {
		runs := make([]storageleveldbwalcatalogrecovery.Run, count)
		for index := range runs {
			number := uint64(index + 1)
			runs[index] = logRun(number, fmt.Sprintf("%06d.log", number), "", 0)
		}
		return storageleveldbwalcatalogrecovery.Recovered{Runs: runs}
	}
	pending := storageleveldbwalcatalog.Log{Number: 100, Name: "000100.log"}
	if got, err := Compose(pending, storageleveldbheldwalwriter.FrozenRuns{}, makeOlder(storagelsmmergefrozenruns.MaxRuns-2)); err != nil || len(got.Runs) != storagelsmmergefrozenruns.MaxRuns {
		t.Fatalf("exact cap: runs=%d err=%v", len(got.Runs), err)
	}
	tooMany := makeOlder(storagelsmmergefrozenruns.MaxRuns - 1)
	if got, err := Compose(pending, storageleveldbheldwalwriter.FrozenRuns{}, tooMany); !errors.Is(err, ErrTooManyRuns) || got.Runs != nil || got.RetirementLogs != nil {
		t.Fatalf("over cap: %+v err=%v", got, err)
	}
	if len(tooMany.Runs) != storagelsmmergefrozenruns.MaxRuns-1 || tooMany.Runs[0].Log.Name != "000001.log" {
		t.Fatalf("refusal mutated caller's retirement set: %+v", tooMany.Runs[0].Log)
	}
}

func TestComposeRejectsInvalidPhysicalOrderBeforeOutput(t *testing.T) {
	for name, older := range map[string]storageleveldbwalcatalogrecovery.Recovered{
		"duplicate":          {Runs: []storageleveldbwalcatalogrecovery.Run{logRun(2, "000002.log", "", 0), logRun(2, "000002.log", "", 0)}},
		"pending-not-newest": {Runs: []storageleveldbwalcatalogrecovery.Run{logRun(9, "000009.log", "", 0)}},
	} {
		t.Run(name, func(t *testing.T) {
			pending := storageleveldbwalcatalog.Log{Number: 8, Name: "000008.log"}
			if name == "duplicate" {
				pending.Number = 10
				pending.Name = "000010.log"
			}
			got, err := Compose(pending, storageleveldbheldwalwriter.FrozenRuns{}, older)
			want := ErrInvalidLogOrder
			if name == "pending-not-newest" {
				want = ErrPendingNotNewest
			}
			if !errors.Is(err, want) || got.Runs != nil || got.RetirementLogs != nil {
				t.Fatalf("Compose=%+v err=%v, want %v and zero result", got, err, want)
			}
		})
	}
}

func TestComposeValidatesPhysicalIdentityAndSequenceCeiling(t *testing.T) {
	snapshot := storageleveldbheldwalwriter.FrozenRuns{LastSequence: storageleveldbinternalkey.MaxSequence}
	if _, err := Compose(storageleveldbwalcatalog.Log{Number: 1, Name: "000001.log"}, snapshot, storageleveldbwalcatalogrecovery.Recovered{}); err != nil {
		t.Fatalf("maximum legal cutoff refused: %v", err)
	}
	snapshot.LastSequence = storageleveldbinternalkey.MaxSequence + 1
	if got, err := Compose(storageleveldbwalcatalog.Log{Number: 1, Name: "000001.log"}, snapshot, storageleveldbwalcatalogrecovery.Recovered{}); err == nil || got.Runs != nil {
		t.Fatalf("over-ceiling cutoff result=%+v err=%v", got, err)
	}
	for _, bad := range []storageleveldbwalcatalog.Log{
		{Number: 2, Name: "000002.sst"},
		{Number: 2, Name: "000003.log"},
		{Number: 2, Name: "../000002.log"},
	} {
		if got, err := Compose(bad, storageleveldbheldwalwriter.FrozenRuns{}, storageleveldbwalcatalogrecovery.Recovered{}); !errors.Is(err, ErrInvalidLogIdentity) || got.Runs != nil || got.RetirementLogs != nil {
			t.Fatalf("bad identity %+v => %+v, %v", bad, got, err)
		}
	}
}

func TestComposeRejectsRecoveredHighWaterAbovePairedPendingCutoff(t *testing.T) {
	for name, older := range map[string]storageleveldbwalcatalogrecovery.Recovered{
		"per-file": {
			Runs: []storageleveldbwalcatalogrecovery.Run{{
				Log:  storageleveldbwalcatalog.Log{Number: 1, Name: "000001.log"},
				File: storageleveldbwalfilerecovery.Recovered{LastSequence: 4, HasSequence: true},
			}},
		},
		"aggregate": {
			Runs: []storageleveldbwalcatalogrecovery.Run{{
				Log: storageleveldbwalcatalog.Log{Number: 1, Name: "000001.log"},
			}},
			LastSequence: 4,
			HasSequence:  true,
		},
	} {
		t.Run(name, func(t *testing.T) {
			got, err := Compose(storageleveldbwalcatalog.Log{Number: 2, Name: "000002.log"}, storageleveldbheldwalwriter.FrozenRuns{LastSequence: 3}, older)
			if !errors.Is(err, ErrOlderSequenceBeyondCutoff) || got.Runs != nil || got.RetirementLogs != nil {
				t.Fatalf("Compose=%+v err=%v, want paired-cutoff refusal", got, err)
			}
		})
	}
	zeroSequence := storageleveldbwalcatalogrecovery.Recovered{
		Runs: []storageleveldbwalcatalogrecovery.Run{{
			Log:  storageleveldbwalcatalog.Log{Number: 1, Name: "000001.log"},
			File: storageleveldbwalfilerecovery.Recovered{HasSequence: true},
		}},
		HasSequence: true,
	}
	if _, err := Compose(storageleveldbwalcatalog.Log{Number: 2, Name: "000002.log"}, storageleveldbheldwalwriter.FrozenRuns{}, zeroSequence); err != nil {
		t.Fatalf("valid sequence zero refused: %v", err)
	}
}

func FuzzComposeBoundsRunCountAndRetainsEveryEmptyLog(f *testing.F) {
	f.Add(uint8(0), uint64(0))
	f.Add(uint8(62), uint64(1))
	f.Add(uint8(63), uint64(2))
	f.Add(uint8(255), storageleveldbinternalkey.MaxSequence)
	f.Fuzz(func(t *testing.T, count uint8, rawCutoff uint64) {
		n := int(count % 66)
		older := storageleveldbwalcatalogrecovery.Recovered{Runs: make([]storageleveldbwalcatalogrecovery.Run, n)}
		for index := range older.Runs {
			number := uint64(index + 1)
			older.Runs[index] = logRun(number, fmt.Sprintf("%06d.log", number), "", 0)
		}
		cutoff := rawCutoff & storageleveldbinternalkey.MaxSequence
		got, err := Compose(
			storageleveldbwalcatalog.Log{Number: 1000, Name: "001000.log"},
			storageleveldbheldwalwriter.FrozenRuns{LastSequence: cutoff},
			older,
		)
		if n <= storagelsmmergefrozenruns.MaxRuns-2 {
			if err != nil || len(got.Runs) != n+2 || len(got.RetirementLogs) != n+1 || got.LastSequence != cutoff {
				t.Fatalf("admitted n=%d cutoff=%d result=(%d,%d,%d) err=%v", n, cutoff, len(got.Runs), len(got.RetirementLogs), got.LastSequence, err)
			}
			for index, run := range older.Runs {
				if got.RetirementLogs[index] != run.Log {
					t.Fatalf("retirement[%d]=%+v want %+v", index, got.RetirementLogs[index], run.Log)
				}
			}
		} else if !errors.Is(err, ErrTooManyRuns) || got.Runs != nil || got.RetirementLogs != nil {
			t.Fatalf("refused n=%d result=%+v err=%v", n, got, err)
		}
	})
}
