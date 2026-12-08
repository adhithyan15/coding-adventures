package storageleveldbflushversionedit

import (
	"bytes"
	"errors"
	"math"
	"reflect"
	"testing"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbversionscalars "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars"
)

func key(t *testing.T, user string, sequence uint64, kind storageleveldbinternalkey.Kind) []byte {
	t.Helper()
	wire, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: []byte(user), Sequence: sequence, Kind: kind})
	if err != nil {
		t.Fatal(err)
	}
	return wire
}

func priorCounters() storageleveldbversionscalars.Counters {
	return storageleveldbversionscalars.Counters{NextFileNumber: 9, LogNumber: 7, PrevLogNumber: 6, LastSequence: 8}
}

func TestComposeEmitsExactCanonicalEmptyFlushScalars(t *testing.T) {
	input := Input{
		Prior: priorCounters(), ActiveWAL: 7, ActiveSequence: 11,
		FlushCutoff: 8, NextFileNumber: 9,
	}
	plan, err := Compose(input, 128, 64)
	if err != nil {
		t.Fatal(err)
	}
	decoded, err := storageleveldbversionedit.Decode(plan.Record, 8, 64)
	if err != nil {
		t.Fatal(err)
	}
	want := storageleveldbversionedit.Edit{
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: 7},
		PrevLogNumber:  storageleveldbversionedit.OptionalNumber{Present: true, Value: 0},
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 9},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: 11},
	}
	if !reflect.DeepEqual(plan.Edit, want) || !reflect.DeepEqual(decoded, want) {
		t.Fatalf("edit=%#v decoded=%#v want=%#v", plan.Edit, decoded, want)
	}
}

func TestComposeAcceptsFreshManifestZeroLogAndOlderReservedTableNumber(t *testing.T) {
	prior := storageleveldbversionscalars.Counters{NextFileNumber: 9, LogNumber: 0, PrevLogNumber: 0, LastSequence: 2}
	for _, number := range []uint64{8, 9} {
		input := Input{
			Prior: prior, ActiveWAL: 10, ActiveSequence: 5,
			FlushCutoff: 4, NextFileNumber: 12, HasTable: true,
			Table: TableInfo{
				Number: number, FileSize: 123,
				SmallestInternalKey: key(t, "a", 4, storageleveldbinternalkey.Value),
				LargestInternalKey:  key(t, "z", 1, storageleveldbinternalkey.Deletion),
			},
		}
		if _, err := Compose(input, 256, 64); err != nil {
			t.Fatalf("table number %d at/below previous persisted counter refused: %v", number, err)
		}
	}
}

func TestComposeAddsOneDetachedLevelZeroTable(t *testing.T) {
	smallest := key(t, "alpha", 10, storageleveldbinternalkey.Value)
	largest := key(t, "omega", 5, storageleveldbinternalkey.Deletion)
	input := Input{
		Prior: priorCounters(), ActiveWAL: 10, ActiveSequence: 12,
		FlushCutoff: 10, NextFileNumber: 13, HasTable: true,
		Table: TableInfo{Number: 11, FileSize: 1234, SmallestInternalKey: smallest, LargestInternalKey: largest},
	}
	plan, err := Compose(input, 256, 64)
	if err != nil {
		t.Fatal(err)
	}
	if len(plan.Edit.NewFiles) != 1 || plan.Edit.NewFiles[0].Level != 0 || plan.Edit.NewFiles[0].Number != 11 || plan.Edit.NewFiles[0].FileSize != 1234 {
		t.Fatalf("new files=%+v", plan.Edit.NewFiles)
	}
	decoded, err := storageleveldbversionedit.Decode(plan.Record, 8, 64)
	if err != nil || !reflect.DeepEqual(decoded, plan.Edit) {
		t.Fatalf("decoded=%#v err=%v want=%#v", decoded, err, plan.Edit)
	}
	input.Table.SmallestInternalKey[0] ^= 0xff
	input.Table.LargestInternalKey[0] ^= 0xff
	if !bytes.Equal(plan.Edit.NewFiles[0].Smallest, key(t, "alpha", 10, storageleveldbinternalkey.Value)) ||
		!bytes.Equal(plan.Edit.NewFiles[0].Largest, key(t, "omega", 5, storageleveldbinternalkey.Deletion)) {
		t.Fatal("plan retained caller key buffers")
	}
}

func TestComposeAdmitsMaximumSequenceAndSignedReaderSizeBoundary(t *testing.T) {
	input := Input{
		Prior:     storageleveldbversionscalars.Counters{NextFileNumber: 1, LogNumber: 1, LastSequence: storageleveldbinternalkey.MaxSequence},
		ActiveWAL: 1, ActiveSequence: storageleveldbinternalkey.MaxSequence,
		FlushCutoff: storageleveldbinternalkey.MaxSequence, NextFileNumber: 3,
		HasTable: true,
		Table: TableInfo{Number: 2, FileSize: math.MaxInt64,
			SmallestInternalKey: key(t, "a", storageleveldbinternalkey.MaxSequence, storageleveldbinternalkey.Value),
			LargestInternalKey:  key(t, "z", 0, storageleveldbinternalkey.Deletion)},
	}
	if _, err := Compose(input, 256, 64); err != nil {
		t.Fatalf("maximum supported fields refused: %v", err)
	}
	input.Table.FileSize = uint64(math.MaxInt64) + 1
	if plan, err := Compose(input, 256, 64); plan.Record != nil || err != ErrTableFileTooLarge {
		t.Fatalf("oversized table plan=%#v err=%v", plan, err)
	}
}

func TestComposeRefusalOrderAndZeroPlan(t *testing.T) {
	base := Input{Prior: priorCounters(), ActiveWAL: 10, ActiveSequence: 10, FlushCutoff: 9, NextFileNumber: 12}
	cases := []struct {
		name string
		edit func(*Input)
		want error
	}{
		{"zero prior next file", func(in *Input) { in.Prior.NextFileNumber = 0 }, ErrInvalidPriorCounters},
		{"active log below prior", func(in *Input) { in.ActiveWAL = 6 }, ErrInvalidWALState},
		{"active log at cursor", func(in *Input) { in.ActiveWAL = in.NextFileNumber }, ErrInvalidWALState},
		{"cursor below prior", func(in *Input) { in.NextFileNumber = 8 }, ErrInvalidFileCursor},
		{"active below cutoff", func(in *Input) { in.ActiveSequence = 8 }, ErrInvalidSequenceState},
		{"active below prior sequence", func(in *Input) { in.ActiveSequence = 7 }, ErrInvalidSequenceState},
		{"cutoff beyond maximum", func(in *Input) { in.FlushCutoff = storageleveldbinternalkey.MaxSequence + 1 }, ErrSequenceOutOfRange},
		{"stray absent table", func(in *Input) { in.Table.Number = 3 }, ErrUnexpectedTable},
		{"present empty table", func(in *Input) { in.HasTable = true }, ErrMissingTable},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			input := base
			test.edit(&input)
			plan, err := Compose(input, 256, 64)
			if !errors.Is(err, test.want) || !reflect.DeepEqual(plan, Plan{}) {
				t.Fatalf("Compose=(%#v,%v), want zero plan and %v", plan, err, test.want)
			}
		})
	}
}

func TestComposeRejectsTableNumberCursorBoundsAndKeyOrder(t *testing.T) {
	base := Input{
		Prior: priorCounters(), ActiveWAL: 10, ActiveSequence: 12,
		FlushCutoff: 10, NextFileNumber: 13, HasTable: true,
		Table: TableInfo{Number: 11, FileSize: 1,
			SmallestInternalKey: key(t, "a", 10, storageleveldbinternalkey.Value),
			LargestInternalKey:  key(t, "z", 0, storageleveldbinternalkey.Value)},
	}
	for _, test := range []struct {
		name string
		edit func(*Input)
		want error
	}{
		{"same number as WAL", func(in *Input) { in.Table.Number = in.ActiveWAL }, ErrInvalidFileCursor},
		{"table equals cursor", func(in *Input) { in.Table.Number = in.NextFileNumber }, ErrInvalidFileCursor},
		{"reverse bounds", func(in *Input) {
			in.Table.SmallestInternalKey, in.Table.LargestInternalKey = in.Table.LargestInternalKey, in.Table.SmallestInternalKey
		}, ErrInvalidTableBounds},
		{"bound above cutoff", func(in *Input) { in.Table.SmallestInternalKey = key(t, "a", 11, storageleveldbinternalkey.Value) }, ErrTableSequenceBeyond},
		{"truncated key", func(in *Input) { in.Table.SmallestInternalKey = []byte("bad") }, storageleveldbinternalkey.ErrTruncated},
		{"truncated largest key", func(in *Input) { in.Table.LargestInternalKey = []byte("bad") }, storageleveldbinternalkey.ErrTruncated},
	} {
		t.Run(test.name, func(t *testing.T) {
			input := base
			input.Table.SmallestInternalKey = bytes.Clone(base.Table.SmallestInternalKey)
			input.Table.LargestInternalKey = bytes.Clone(base.Table.LargestInternalKey)
			test.edit(&input)
			plan, err := Compose(input, 256, 64)
			if !errors.Is(err, test.want) || !reflect.DeepEqual(plan, Plan{}) {
				t.Fatalf("Compose=(%#v,%v), want zero plan and %v", plan, err, test.want)
			}
		})
	}
}

func TestComposeReturnsLowerEncoderLimitsWithoutPartialPlan(t *testing.T) {
	input := Input{Prior: priorCounters(), ActiveWAL: 10, ActiveSequence: 10, FlushCutoff: 9, NextFileNumber: 12}
	if plan, err := Compose(input, 1, 64); plan.Record != nil || err != storageleveldbversionedit.ErrRecordTooLarge {
		t.Fatalf("small record cap=(%#v,%v)", plan, err)
	}
}

func FuzzComposeAdmittedScalarHistories(f *testing.F) {
	f.Add(uint64(7), uint64(9), uint64(8), uint64(11), uint64(13), false)
	f.Add(uint64(1), uint64(1), uint64(0), uint64(0), uint64(1), false)
	f.Fuzz(func(t *testing.T, priorLog, priorNext, priorSequence, cutoff, activeSequence uint64, withTable bool) {
		priorLog = priorLog%100 + 1
		priorNext = priorNext%100 + priorLog + 1
		priorSequence %= storageleveldbinternalkey.MaxSequence + 1
		cutoff %= storageleveldbinternalkey.MaxSequence + 1
		minimum := priorSequence
		if cutoff > minimum {
			minimum = cutoff
		}
		activeSequence = minimum + activeSequence%(storageleveldbinternalkey.MaxSequence-minimum+1)
		activeWAL := priorLog + (priorNext - priorLog - 1) // valid and below current cursor
		if activeWAL < priorLog {
			activeWAL = priorLog
		}
		input := Input{
			Prior:     storageleveldbversionscalars.Counters{LogNumber: priorLog, NextFileNumber: priorNext, LastSequence: priorSequence},
			ActiveWAL: activeWAL, ActiveSequence: activeSequence, FlushCutoff: cutoff, NextFileNumber: priorNext,
		}
		if withTable && priorNext < math.MaxUint64-2 {
			input.HasTable = true
			input.NextFileNumber = priorNext + 2
			input.Table = TableInfo{
				Number: priorNext + 1, FileSize: 74,
				SmallestInternalKey: key(t, "a", cutoff, storageleveldbinternalkey.Value),
				LargestInternalKey:  key(t, "z", 0, storageleveldbinternalkey.Deletion),
			}
		}
		plan, err := Compose(input, 256, 64)
		if err != nil {
			t.Fatalf("admitted history refused: input=%+v err=%v", input, err)
		}
		decoded, err := storageleveldbversionedit.Decode(plan.Record, 8, 64)
		if err != nil || !reflect.DeepEqual(decoded, plan.Edit) {
			t.Fatalf("record roundtrip: decoded=%+v err=%v edit=%+v", decoded, err, plan.Edit)
		}
		if plan.Edit.LastSequence.Value != input.ActiveSequence || plan.Edit.LogNumber.Value != input.ActiveWAL || plan.Edit.NextFileNumber.Value != input.NextFileNumber {
			t.Fatalf("scalar projection mismatch: %#v from %+v", plan.Edit, input)
		}
	})
}
