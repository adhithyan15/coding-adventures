package storageleveldbwalcoldcleanupplan

import (
	"math"
	"reflect"
	"slices"
	"strconv"
	"testing"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
)

func TestComposeColdCleanupMatchesNativeWALRetentionPredicate(t *testing.T) {
	names := []string{
		"000007.log", "4.log", "000004.log", "000003.log", "000005.log",
		"000000.log", "MANIFEST-7", "CURRENT", "notes", "000006.ldb", "bad.log",
	}
	before := slices.Clone(names)
	got, err := Compose(Input{ObservedNames: names, LogNumber: 5, PrevLogNumber: 3})
	if err != nil {
		t.Fatal(err)
	}
	wantKeep := []storageleveldbwalcatalog.Log{{Number: 3, Name: "000003.log"}, {Number: 5, Name: "000005.log"}, {Number: 7, Name: "000007.log"}}
	wantObsolete := []storageleveldbwalcatalog.Log{{Number: 0, Name: "000000.log"}, {Number: 4, Name: "000004.log"}, {Number: 4, Name: "4.log"}}
	if !reflect.DeepEqual(got.Keep, wantKeep) || !reflect.DeepEqual(got.Obsolete, wantObsolete) {
		t.Fatalf("Compose=%+v, want keep=%+v obsolete=%+v", got, wantKeep, wantObsolete)
	}
	if !reflect.DeepEqual(names, before) {
		t.Fatalf("input names mutated: %q", names)
	}
	names[0] = "mutated-after-compose.log"
	if !reflect.DeepEqual(got.Keep, wantKeep) || !reflect.DeepEqual(got.Obsolete, wantObsolete) {
		t.Fatalf("plan was not detached from input: %+v", got)
	}
}

func TestComposeColdCleanupRetainsZeroByNativePreviousRule(t *testing.T) {
	got, err := Compose(Input{
		ObservedNames: []string{"0.log", "000000.log", "000004.log", "000005.log", "000006.log"},
		LogNumber:     5,
		PrevLogNumber: 0,
	})
	if err != nil {
		t.Fatal(err)
	}
	wantKeep := []storageleveldbwalcatalog.Log{{Number: 0, Name: "0.log"}, {Number: 0, Name: "000000.log"}, {Number: 5, Name: "000005.log"}, {Number: 6, Name: "000006.log"}}
	wantObsolete := []storageleveldbwalcatalog.Log{{Number: 4, Name: "000004.log"}}
	if !reflect.DeepEqual(got.Keep, wantKeep) || !reflect.DeepEqual(got.Obsolete, wantObsolete) {
		t.Fatalf("Compose=%+v", got)
	}
	allCurrent, err := Compose(Input{ObservedNames: []string{"0.log", "2.log", "1.log"}, LogNumber: 0, PrevLogNumber: 0})
	if err != nil || len(allCurrent.Keep) != 3 || len(allCurrent.Obsolete) != 0 {
		t.Fatalf("zero current counter=(%+v,%v)", allCurrent, err)
	}
}

func TestComposeColdCleanupRefusesSelectedAliasesButPreservesObsoleteAliases(t *testing.T) {
	for _, names := range [][]string{
		{"000005.log", "5.log"},
		{"000003.log", "3.log"},
	} {
		got, err := Compose(Input{ObservedNames: names, LogNumber: 5, PrevLogNumber: 3})
		if err != storageleveldbwalcatalog.ErrDuplicateLogNumber || !reflect.DeepEqual(got, Plan{}) {
			t.Fatalf("selected aliases %q => (%+v,%v)", names, got, err)
		}
	}
	got, err := Compose(Input{
		ObservedNames: []string{"4.log", "000004.log", "4.log", "000005.log"},
		LogNumber:     5,
		PrevLogNumber: 3,
	})
	if err != nil {
		t.Fatal(err)
	}
	want := []storageleveldbwalcatalog.Log{{Number: 4, Name: "000004.log"}, {Number: 4, Name: "4.log"}}
	if !reflect.DeepEqual(got.Obsolete, want) {
		t.Fatalf("obsolete alias missing: 000004.log: got=%+v want=%+v", got.Obsolete, want)
	}
}

func TestComposeColdCleanupHandlesMaxNumberAndEmptyInput(t *testing.T) {
	got, err := Compose(Input{ObservedNames: []string{"18446744073709551615.log", "18446744073709551614.log"}, LogNumber: math.MaxUint64})
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(got.Keep, []storageleveldbwalcatalog.Log{{Number: math.MaxUint64, Name: "18446744073709551615.log"}}) ||
		!reflect.DeepEqual(got.Obsolete, []storageleveldbwalcatalog.Log{{Number: math.MaxUint64 - 1, Name: "18446744073709551614.log"}}) {
		t.Fatalf("max boundary=%+v", got)
	}
	empty, err := Compose(Input{})
	if err != nil || len(empty.Keep) != 0 || len(empty.Obsolete) != 0 {
		t.Fatalf("empty=(%+v,%v)", empty, err)
	}
}

func FuzzComposeColdWALRetention(f *testing.F) {
	f.Add([]byte{5, 3, 2, 4, 10, 0})
	f.Add([]byte{0, 0, 0, 1, 255, 254})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 80 {
			data = data[:80]
		}
		logNumber, previous := uint64(0), uint64(0)
		if len(data) > 0 {
			logNumber = uint64(data[0])
		}
		if len(data) > 1 {
			previous = uint64(data[1])
		}
		names := make([]string, 0, len(data)*2)
		for _, value := range data[min(2, len(data)):] {
			number := uint64(value >> 1)
			text := strconv.FormatUint(number, 10)
			names = append(names, text+".log")
			if value&1 != 0 {
				names = append(names, "0"+text+".log")
			}
		}
		before := slices.Clone(names)
		want, wantDuplicate := expectedPartition(names, logNumber, previous)
		plan, err := Compose(Input{ObservedNames: names, LogNumber: logNumber, PrevLogNumber: previous})
		if err != nil {
			if !wantDuplicate || err != storageleveldbwalcatalog.ErrDuplicateLogNumber || !reflect.DeepEqual(plan, Plan{}) {
				t.Fatalf("refusal=(%+v,%v)", plan, err)
			}
			return
		}
		if wantDuplicate {
			t.Fatalf("Compose admitted selected aliases from %q: %+v", names, plan)
		}
		if !reflect.DeepEqual(names, before) {
			t.Fatal("input was mutated")
		}
		assertSortedUniqueClass(t, plan.Keep, true, logNumber, previous)
		assertSortedUniqueClass(t, plan.Obsolete, false, logNumber, previous)
		seen := make(map[string]struct{}, len(plan.Keep)+len(plan.Obsolete))
		for _, list := range [][]storageleveldbwalcatalog.Log{plan.Keep, plan.Obsolete} {
			for _, log := range list {
				if _, duplicate := seen[log.Name]; duplicate {
					t.Fatalf("exact name repeated: %q", log.Name)
				}
				seen[log.Name] = struct{}{}
			}
		}
		actual := make(map[string]bool, len(seen))
		for _, log := range plan.Keep {
			actual[log.Name] = true
		}
		for _, log := range plan.Obsolete {
			actual[log.Name] = false
		}
		if !reflect.DeepEqual(actual, want) {
			t.Fatalf("lost or mispartitioned exact spelling: got=%v want=%v names=%q", actual, want, names)
		}
	})
}

func expectedPartition(names []string, minimum, previous uint64) (map[string]bool, bool) {
	partition := make(map[string]bool)
	selected := make(map[uint64]string)
	duplicateSelected := false
	for _, name := range names {
		file, err := storageleveldbfilename.Parse(name)
		if err != nil || file.Kind != storageleveldbfilename.Log {
			continue
		}
		if file.Number != 0 && (file.Number >= minimum || file.Number == previous) {
			if first, exists := selected[file.Number]; exists && first != name {
				duplicateSelected = true
			} else {
				selected[file.Number] = name
			}
		}
		partition[name] = file.Number >= minimum || file.Number == previous
	}
	return partition, duplicateSelected
}

func assertSortedUniqueClass(t *testing.T, logs []storageleveldbwalcatalog.Log, keep bool, minimum, previous uint64) {
	t.Helper()
	for index, log := range logs {
		if index > 0 {
			prior := logs[index-1]
			if prior.Number > log.Number || (prior.Number == log.Number && prior.Name >= log.Name) {
				t.Fatalf("not strictly sorted: %+v", logs)
			}
		}
		file, err := storageleveldbfilename.Parse(log.Name)
		if err != nil || file.Kind != storageleveldbfilename.Log || file.Number != log.Number {
			t.Fatalf("invalid output log %+v: %v", log, err)
		}
		classifiedKeep := log.Number >= minimum || log.Number == previous
		if classifiedKeep != keep {
			t.Fatalf("misclassified log %+v keep=%v", log, keep)
		}
	}
}
