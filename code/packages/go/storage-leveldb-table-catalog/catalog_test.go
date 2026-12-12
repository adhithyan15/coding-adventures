package storageleveldbtablecatalog

import (
	"cmp"
	"encoding/binary"
	"fmt"
	"math"
	"slices"
	"testing"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldbfileversion "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-version"
	storageleveldblevelfiles "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-level-files"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

type fileSpec struct {
	level  uint32
	number uint64
	size   uint64
}

func makeVersion(t *testing.T, specs ...fileSpec) storageleveldbfileversion.Version {
	t.Helper()
	filesByLevel := make([][]storageleveldbfilerange.File, 7)
	for _, spec := range specs {
		var user [8]byte
		binary.BigEndian.PutUint64(user[:], spec.number)
		key := internalKey(user[:], 1, 1)
		file, err := storageleveldbfilerange.New(storageleveldbversionedit.NewFile{
			Level: spec.level, Number: spec.number, FileSize: spec.size,
			Smallest: key, Largest: key,
		})
		if err != nil {
			t.Fatalf("file %d: %v", spec.number, err)
		}
		filesByLevel[spec.level] = append(filesByLevel[spec.level], file)
	}
	levels := make([]storageleveldblevelfiles.List, 0, 7)
	for level := uint32(0); level < 7; level++ {
		list, err := storageleveldblevelfiles.New(level, filesByLevel[level])
		if err != nil {
			t.Fatalf("level %d: %v", level, err)
		}
		levels = append(levels, list)
	}
	version, err := storageleveldbfileversion.New(levels)
	if err != nil {
		t.Fatal(err)
	}
	return version
}

func internalKey(user []byte, sequence uint64, kind byte) []byte {
	key := make([]byte, len(user)+8)
	copy(key, user)
	binary.LittleEndian.PutUint64(key[len(user):], sequence<<8|uint64(kind))
	return key
}

func TestBindAllSevenLevelsInNumericOrderAndPreserveSizes(t *testing.T) {
	version := makeVersion(t,
		fileSpec{level: 6, number: 71, size: 1},
		fileSpec{level: 0, number: 4, size: math.MaxUint64},
		fileSpec{level: 3, number: 36, size: 0},
		fileSpec{level: 1, number: 12, size: 800},
		fileSpec{level: 4, number: 47, size: 4},
		fileSpec{level: 2, number: 25, size: 9},
		fileSpec{level: 5, number: 58, size: 2},
	)
	names := []string{
		"000058.sst", "000004.ldb", "58.log", "000071.ldb", "000036.sst",
		"000012.ldb", "000025.ldb", "000047.sst", "000099.dbtmp", "LOG", "CURRENT",
	}
	got, err := Bind(version, names)
	if err != nil {
		t.Fatal(err)
	}
	want := []Table{
		{Number: 4, Name: "000004.ldb", DeclaredSize: math.MaxUint64},
		{Number: 12, Name: "000012.ldb", DeclaredSize: 800},
		{Number: 25, Name: "000025.ldb", DeclaredSize: 9},
		{Number: 36, Name: "000036.sst", DeclaredSize: 0},
		{Number: 47, Name: "000047.sst", DeclaredSize: 4},
		{Number: 58, Name: "000058.sst", DeclaredSize: 2},
		{Number: 71, Name: "000071.ldb", DeclaredSize: 1},
	}
	if !slices.Equal(got, want) {
		t.Fatalf("Bind() = %#v, want %#v", got, want)
	}
}

func TestBindPreservesNoncanonicalExactBasenameAndExactRepeats(t *testing.T) {
	version := makeVersion(t, fileSpec{level: 0, number: 1001, size: 77})
	names := []string{"001001.sst", "001001.sst", "001001.log", "001001.dbtmp"}
	got, err := Bind(version, names)
	if err != nil {
		t.Fatal(err)
	}
	want := []Table{{Number: 1001, Name: "001001.sst", DeclaredSize: 77}}
	if !slices.Equal(got, want) {
		t.Fatalf("Bind() = %#v, want %#v", got, want)
	}
}

func TestBindRefusalPrecedenceUsesIncreasingExpectedNumbers(t *testing.T) {
	version := makeVersion(t,
		fileSpec{level: 3, number: 90, size: 5},
		fileSpec{level: 0, number: 7, size: 6},
	)
	got, err := Bind(version, []string{"90.ldb", "000090.sst"})
	if err != ErrMissingTable || got != nil {
		t.Fatalf("Bind() = %#v, %v; expected first missing number 7", got, err)
	}
	got, err = Bind(version, []string{"000007.ldb", "90.ldb", "000090.sst"})
	if err != ErrAmbiguousTable || got != nil {
		t.Fatalf("Bind() = %#v, %v; expected alias refusal at 90", got, err)
	}
}

func TestBindRejectsZeroAndUnconfiguredVersionsBeforeListing(t *testing.T) {
	got, err := Bind(storageleveldbfileversion.Version{}, []string{"bad"})
	if err != ErrUnconfiguredVersion || got != nil {
		t.Fatalf("zero Version Bind() = %#v, %v", got, err)
	}
	version := makeVersion(t,
		fileSpec{level: 0, number: 0, size: 1},
		fileSpec{level: 6, number: 8, size: 2},
	)
	got, err = Bind(version, nil)
	if err != ErrZeroFileNumber || got != nil {
		t.Fatalf("zero-number Bind() = %#v, %v", got, err)
	}
}

func TestDBTMPDoesNotMaskMissingLiveTable(t *testing.T) {
	version := makeVersion(t, fileSpec{level: 0, number: 22, size: 100})
	got, err := Bind(version, []string{"000022.dbtmp"})
	if err != ErrMissingTable || got != nil {
		t.Fatalf("temporary-file Bind() = %#v, %v; want nil, ErrMissingTable", got, err)
	}
}

func TestBindMissingAndAmbiguousAliasCases(t *testing.T) {
	version := makeVersion(t, fileSpec{level: 0, number: 1, size: 3})
	for _, test := range []struct {
		name  string
		names []string
		want  error
	}{
		{"missing", []string{"2.ldb", "LOG"}, ErrMissingTable},
		{"leading-zero alias", []string{"1.ldb", "000001.ldb"}, ErrAmbiguousTable},
		{"legacy-modern alias", []string{"1.ldb", "000001.sst"}, ErrAmbiguousTable},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Bind(version, test.names)
			if err != test.want || got != nil {
				t.Fatalf("Bind() = %#v, %v; want nil, %v", got, err, test.want)
			}
		})
	}
}

func TestBindEmptyConfiguredVersionAndInputOwnership(t *testing.T) {
	empty, err := storageleveldbfileversion.New(nil)
	if err != nil {
		t.Fatal(err)
	}
	if got, err := Bind(empty, []string{"1.ldb"}); err != nil || got != nil {
		t.Fatalf("empty version Bind() = %#v, %v", got, err)
	}
	version := makeVersion(t, fileSpec{level: 0, number: 5, size: 6})
	names := []string{"000005.ldb", "LOG", "5.dbtmp"}
	original := slices.Clone(names)
	got, err := Bind(version, names)
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Equal(names, original) {
		t.Fatalf("Bind mutated names: %#v", names)
	}
	got[0].Name = "changed"
	got[0].DeclaredSize = 0
	again, err := Bind(version, names)
	if err != nil || !slices.Equal(again, []Table{{Number: 5, Name: "000005.ldb", DeclaredSize: 6}}) {
		t.Fatalf("mutating result changed later result: %#v, %v", again, err)
	}
}

func TestBindMatchesSevenLevelDirectoryModel(t *testing.T) {
	state := uint64(0x243f6a8885a308d3)
	next := func() uint64 {
		state ^= state << 13
		state ^= state >> 7
		state ^= state << 17
		return state
	}
	for caseIndex := range 1024 {
		specs := make([]fileSpec, 7)
		names := make([]string, 0, 14)
		want := make([]Table, 7)
		used := make(map[uint64]struct{})
		for level := uint32(0); level < 7; level++ {
			number := next() % 1_000_000_000
			if number == 0 {
				number = 1
			}
			for {
				if _, collision := used[number]; !collision {
					break
				}
				number++
			}
			used[number] = struct{}{}
			size := next()
			specs[level] = fileSpec{level: level, number: number, size: size}
			name := fmt.Sprintf("%d.ldb", number)
			names = append(names, name, name, fmt.Sprintf("%d.log", number), fmt.Sprintf("%d.dbtmp", number))
			want[level] = Table{Number: number, Name: name, DeclaredSize: size}
		}
		slices.SortFunc(want, func(left, right Table) int { return cmp.Compare(left.Number, right.Number) })
		version := makeVersion(t, specs...)
		got, err := Bind(version, names)
		if err != nil || !slices.Equal(got, want) {
			t.Fatalf("case %d Bind() = %#v, %v; want %#v", caseIndex, got, err, want)
		}
	}
}

func FuzzBind(f *testing.F) {
	for _, seed := range [][]byte{
		[]byte("1.ldb\x001.sst\x00CURRENT"),
		[]byte("000001.sst\x001.log\x001.dbtmp"),
		[]byte("18446744073709551615.ldb"),
		[]byte("LOG\x00MANIFEST-1\x00LOCK"),
		{},
	} {
		f.Add(seed, uint64(12), uint64(math.MaxUint64))
	}
	f.Fuzz(func(t *testing.T, raw []byte, number, size uint64) {
		if len(raw) > 8192 {
			t.Skip()
		}
		version := makeVersion(t, fileSpec{level: 0, number: number, size: size})
		names := make([]string, 0)
		start := 0
		for index, value := range raw {
			if value == 0 {
				names = append(names, string(raw[start:index]))
				start = index + 1
			}
		}
		names = append(names, string(raw[start:]))
		original := slices.Clone(names)
		got, err := Bind(version, names)
		if !slices.Equal(names, original) {
			t.Fatal("Bind mutated the name listing")
		}
		if number == 0 {
			if err != ErrZeroFileNumber || got != nil {
				t.Fatalf("zero live number = %#v, %v", got, err)
			}
			return
		}
		selectedName := ""
		ambiguous := false
		for _, name := range names {
			file, parseErr := storageleveldbfilename.Parse(name)
			if parseErr != nil || file.Kind != storageleveldbfilename.Table || file.Number != number {
				continue
			}
			if selectedName == "" {
				selectedName = name
			} else if selectedName != name {
				ambiguous = true
			}
		}
		switch {
		case ambiguous:
			if err != ErrAmbiguousTable || got != nil {
				t.Fatalf("ambiguous listing = %#v, %v", got, err)
			}
		case selectedName == "":
			if err != ErrMissingTable || got != nil {
				t.Fatalf("missing listing = %#v, %v", got, err)
			}
		default:
			want := []Table{{Number: number, Name: selectedName, DeclaredSize: size}}
			if err != nil || !slices.Equal(got, want) {
				t.Fatalf("Bind() = %#v, %v; want %#v", got, err, want)
			}
		}
	})
}
