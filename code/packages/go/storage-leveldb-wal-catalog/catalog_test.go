package storageleveldbwalcatalog

import (
	"fmt"
	"math"
	"slices"
	"testing"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
)

func TestSelectThresholdAndPreviousLog(t *testing.T) {
	names := []string{
		"000009.log", "000000.log", "000004.log", "000008.log",
		"000002.ldb", "CURRENT", "not-a-file", "folder/000010.log",
	}
	got, err := Select(names, 8, 4)
	if err != nil {
		t.Fatal(err)
	}
	want := []Log{{Number: 4, Name: "000004.log"}, {Number: 8, Name: "000008.log"}, {Number: 9, Name: "000009.log"}}
	if !slices.Equal(got, want) {
		t.Fatalf("Select() = %#v, want %#v", got, want)
	}
}

func TestSelectPreservesExactSpellingAndDeduplicatesIdenticalNames(t *testing.T) {
	names := []string{"0001001.log", "9.log", "0001001.log", "1000.log"}
	got, err := Select(names, 1000, 9)
	if err != nil {
		t.Fatal(err)
	}
	want := []Log{{Number: 9, Name: "9.log"}, {Number: 1000, Name: "1000.log"}, {Number: 1001, Name: "0001001.log"}}
	if !slices.Equal(got, want) {
		t.Fatalf("Select() = %#v, want %#v", got, want)
	}
}

func TestSelectRefusesDistinctSelectedAliasesAtomically(t *testing.T) {
	for _, test := range []struct {
		name     string
		listing  []string
		minimum  uint64
		previous uint64
	}{
		{"threshold alias", []string{"1001.log", "001001.log", "1002.log"}, 1000, 0},
		{"previous alias below threshold", []string{"1001.log", "001001.log", "2000.log"}, 1500, 1001},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Select(test.listing, test.minimum, test.previous)
			if err != ErrDuplicateLogNumber || got != nil {
				t.Fatalf("Select() = %#v, %v; want nil, exact ErrDuplicateLogNumber", got, err)
			}
		})
	}
}

func TestSelectIgnoresUnselectedAliasesAndOtherFileKinds(t *testing.T) {
	names := []string{
		"001.log", "1.log", // aliases are below the selection floor
		"0001000.ldb", "MANIFEST-1000", "1000.dbtmp", "LOG", "CURRENT", "LOCK",
		"1000.log/child", "C:\\1000.log", "1000.LOG", "1000.log.old",
		"0001002.log",
	}
	got, err := Select(names, 1002, 0)
	if err != nil {
		t.Fatal(err)
	}
	want := []Log{{Number: 1002, Name: "0001002.log"}}
	if !slices.Equal(got, want) {
		t.Fatalf("Select() = %#v, want %#v", got, want)
	}
}

func TestSelectHandlesCounterExtremesAndZeroPrevious(t *testing.T) {
	names := []string{"18446744073709551615.log", "1.log", "0.log", "0002.log"}
	got, err := Select(names, math.MaxUint64, 1)
	if err != nil {
		t.Fatal(err)
	}
	want := []Log{{Number: 1, Name: "1.log"}, {Number: math.MaxUint64, Name: "18446744073709551615.log"}}
	if !slices.Equal(got, want) {
		t.Fatalf("Select() = %#v, want %#v", got, want)
	}
	got, err = Select(names, 0, 0)
	if err != nil {
		t.Fatal(err)
	}
	want = []Log{{Number: 1, Name: "1.log"}, {Number: 2, Name: "0002.log"}, {Number: math.MaxUint64, Name: "18446744073709551615.log"}}
	if !slices.Equal(got, want) {
		t.Fatalf("Select(all) = %#v, want %#v", got, want)
	}
}

func TestSelectEmptyAndOwnership(t *testing.T) {
	if got, err := Select(nil, 1, 0); err != nil || got != nil {
		t.Fatalf("Select(nil) = %#v, %v; want nil, nil", got, err)
	}
	input := []string{"3.log", "1.log", "2.log"}
	before := slices.Clone(input)
	got, err := Select(input, 1, 0)
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Equal(input, before) {
		t.Fatalf("Select changed input: %#v", input)
	}
	got[0] = Log{Number: 99, Name: "changed"}
	if !slices.Equal(input, before) {
		t.Fatalf("mutating result changed input: %#v", input)
	}
}

func TestSelectMatchesCanonicalDirectoryModel(t *testing.T) {
	state := uint64(0x6a09e667f3bcc909)
	next := func() uint64 {
		state ^= state << 13
		state ^= state >> 7
		state ^= state << 17
		return state
	}

	for caseIndex := range 2048 {
		minimum := next() % 80
		previous := next() % 80
		present := make(map[uint64]bool)
		names := make([]string, 0, 36)
		for range 32 {
			number := next() % 96
			present[number] = true
			names = append(names, fmt.Sprintf("%06d.log", number))
			if next()&1 == 0 {
				names = append(names, fmt.Sprintf("%06d.log", number))
			}
		}
		for _, ignored := range []string{"CURRENT", "LOG", "8.ldb", "not-a-log"} {
			names = append(names, ignored)
		}

		got, err := Select(names, minimum, previous)
		if err != nil {
			t.Fatalf("case %d Select() error = %v", caseIndex, err)
		}
		want := make([]Log, 0, len(present))
		for number := range present {
			if number > 0 && (number >= minimum || (previous > 0 && number == previous)) {
				want = append(want, Log{Number: number, Name: fmt.Sprintf("%06d.log", number)})
			}
		}
		slices.SortFunc(want, func(left, right Log) int {
			if left.Number < right.Number {
				return -1
			}
			if left.Number > right.Number {
				return 1
			}
			return 0
		})
		if !slices.Equal(got, want) {
			t.Fatalf("case %d Select() = %#v, want %#v", caseIndex, got, want)
		}
	}
}

func FuzzSelect(f *testing.F) {
	for _, seed := range [][]byte{
		[]byte("1.log\x001001.log\x00CURRENT"),
		[]byte("0001001.log\x001001.log"),
		[]byte("18446744073709551615.log"),
		[]byte("LOG.old\x000.log\x00MANIFEST-1"),
		{},
	} {
		f.Add(seed, uint64(1), uint64(0))
	}
	f.Fuzz(func(t *testing.T, bytes []byte, minimum, previous uint64) {
		parts := make([]string, 0)
		start := 0
		for index, value := range bytes {
			if value == 0 {
				parts = append(parts, string(bytes[start:index]))
				start = index + 1
			}
		}
		parts = append(parts, string(bytes[start:]))
		original := slices.Clone(parts)
		got, err := Select(parts, minimum, previous)
		if !slices.Equal(parts, original) {
			t.Fatal("Select mutated its input")
		}
		if err != nil {
			if err != ErrDuplicateLogNumber || got != nil {
				t.Fatalf("refusal = %#v, %v", got, err)
			}
			return
		}
		seen := make(map[uint64]string, len(got))
		for index, log := range got {
			if log.Number == 0 || (log.Number < minimum && log.Number != previous) {
				t.Fatalf("unselected number returned: %#v", log)
			}
			if index > 0 && got[index-1].Number >= log.Number {
				t.Fatalf("result is not strictly ordered: %#v", got)
			}
			file, parseErr := storageleveldbfilename.Parse(log.Name)
			if parseErr != nil || file.Kind != storageleveldbfilename.Log || file.Number != log.Number {
				t.Fatalf("invalid output identity: %#v (%v, %v)", log, file, parseErr)
			}
			if prior, found := seen[log.Number]; found && prior != log.Name {
				t.Fatalf("ambiguous aliases escaped: %#v and %#v", prior, log)
			}
			seen[log.Number] = log.Name
		}
	})
}
